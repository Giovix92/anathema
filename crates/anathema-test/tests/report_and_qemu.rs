use anathema_test::cli::{expand_boot_specs, parse_args, SnapshotCommand};
use anathema_test::env::{pick_first_existing_pair, HostInfo};
use anathema_test::qemu::{
    analyze_boot_output, build_qemu_args, clean_monitor_output, parse_monitor_chars,
    parse_monitor_hex64, run_qemu_parallel, validate_parallel_specs, BootConfig, BootMilestone,
    BootMilestones, BootResult, BootRunOutcome, BootRunSpec,
};
use anathema_test::report::{render_markdown, ReportInput};
use anathema_test::runner::{summarize_test_output, StepResult, StepStatus};
use anathema_test::snapshot::{
    detect_image_format, parse_snapshot_list, prepare_drive, ImageFormat, SnapshotMode,
};
use std::path::PathBuf;
use std::time::Duration;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("anathema-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn parses_cli_flags() {
    let args: Vec<String> = [
        "--disk",
        "full.img",
        "--wait",
        "90",
        "--cpu",
        "Skylake-Client",
        "--smp",
        "2",
        "--accel",
        "whpx",
        "--skip-boot",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let cli = parse_args(&args).unwrap();
    assert_eq!(cli.disk_img, Some(PathBuf::from("full.img")));
    assert_eq!(cli.boot.wait_secs, 90);
    assert_eq!(cli.boot.cpu, "Skylake-Client");
    assert_eq!(cli.boot.smp, 2);
    assert_eq!(cli.boot.accel, "whpx");
    assert!(cli.skip_boot);
    assert!(!cli.skip_tests);
    assert!(parse_args(&["--unknown".to_string()]).is_err());
}

#[test]
fn parses_parallel_and_snapshot_cli_flags() {
    let args: Vec<String> = [
        "--disk",
        "base.img",
        "--root-disk",
        "apfs.img",
        "--cpu",
        "Haswell,EPYC",
        "--smp",
        "1,2",
        "--machine",
        "q35",
        "--repeat",
        "2",
        "-j",
        "3",
        "--snapshot-mode",
        "overlay",
        "--save-snapshot",
        "booted",
        "--until",
        "userspace",
        "--no-stop-on-panic",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let cli = parse_args(&args).unwrap();
    assert_eq!(cli.cpus, vec!["Haswell", "EPYC"]);
    assert_eq!(cli.smps, vec![1, 2]);
    assert_eq!(cli.machines, vec!["q35"]);
    assert_eq!(cli.repeat, 2);
    assert_eq!(cli.jobs, Some(3));
    assert_eq!(cli.boot.snapshot_mode, SnapshotMode::Overlay);
    assert_eq!(cli.boot.root_disk, Some(PathBuf::from("apfs.img")));
    assert_eq!(cli.boot.save_snapshot.as_deref(), Some("booted"));
    assert_eq!(cli.boot.until_milestone, Some(BootMilestone::UserspaceReached));
    assert!(!cli.boot.stop_on_panic);

    let specs = expand_boot_specs(&cli, &PathBuf::from("base.img"));
    assert_eq!(specs.len(), 8);
    assert_eq!(specs[0].tag, "q35-haswell-smp1-r1");
    assert_eq!(specs[7].tag, "q35-epyc-smp2-r2");
}

#[test]
fn parses_snapshot_subcommands() {
    let s1 = parse_args(&[
        "snapshot".into(),
        "create-overlay".into(),
        "--base".into(),
        "base.img".into(),
        "--out".into(),
        "ov.qcow2".into(),
    ])
    .unwrap();
    assert_eq!(
        s1.snapshot_cmd,
        Some(SnapshotCommand::CreateOverlay {
            base: PathBuf::from("base.img"),
            out: PathBuf::from("ov.qcow2"),
        })
    );

    let s2 = parse_args(&["snapshot".into(), "list".into(), "ov.qcow2".into()]).unwrap();
    assert_eq!(
        s2.snapshot_cmd,
        Some(SnapshotCommand::List {
            image: PathBuf::from("ov.qcow2"),
        })
    );

    let s3 = parse_args(&[
        "snapshot".into(),
        "apply".into(),
        "ov.qcow2".into(),
        "booted".into(),
    ])
    .unwrap();
    assert_eq!(
        s3.snapshot_cmd,
        Some(SnapshotCommand::Apply {
            image: PathBuf::from("ov.qcow2"),
            tag: "booted".into(),
        })
    );
    assert!(parse_args(&["snapshot".into(), "bogus".into()]).is_err());
}

#[test]
fn detects_raw_and_qcow2_formats() {
    let dir = temp_dir("fmt");
    let raw = dir.join("disk.img");
    let qcow = dir.join("disk.bin");
    std::fs::write(&raw, b"\x00\x01\x02\x03").unwrap();
    std::fs::write(&qcow, b"QFI\xfb\x00\x00\x00\x03").unwrap();
    assert_eq!(detect_image_format(&raw), ImageFormat::Raw);
    assert_eq!(detect_image_format(&qcow), ImageFormat::Qcow2);
    assert_eq!(
        detect_image_format(&dir.join("missing.qcow2")),
        ImageFormat::Qcow2
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parses_qemu_img_snapshot_list() {
    let out = "\
Snapshot list:
ID        TAG               VM SIZE                DATE     VM CLOCK     ICOUNT
1         clean                 0 B 2026-11-29 12:00:00  00:00:00.000
2         userspace       1.4 GiB 2026-11-29 12:05:33  00:02:14.812
";
    let list = parse_snapshot_list(out);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, "1");
    assert_eq!(list[0].tag, "clean");
    assert_eq!(list[0].vm_size, "0 B");
    assert_eq!(list[1].tag, "userspace");
    assert_eq!(list[1].vm_size, "1.4 GiB");
    assert_eq!(list[1].date, "2026-11-29 12:05:33");
    assert_eq!(list[1].vm_clock, "00:02:14.812");
}

#[test]
fn validates_parallel_rw_safety() {
    let mut rw_cfg = BootConfig::default();
    rw_cfg.snapshot_mode = SnapshotMode::ReadWrite;
    let specs = vec![
        BootRunSpec {
            tag: "a".into(),
            boot_image: PathBuf::from("shared.img"),
            boot: rw_cfg.clone(),
        },
        BootRunSpec {
            tag: "b".into(),
            boot_image: PathBuf::from("shared.img"),
            boot: rw_cfg,
        },
    ];
    assert!(validate_parallel_specs(&specs).is_err());

    let mut snap_cfg = BootConfig::default();
    snap_cfg.snapshot_mode = SnapshotMode::Transient;
    let safe = vec![
        BootRunSpec {
            tag: "a".into(),
            boot_image: PathBuf::from("shared.img"),
            boot: snap_cfg.clone(),
        },
        BootRunSpec {
            tag: "b".into(),
            boot_image: PathBuf::from("shared.img"),
            boot: snap_cfg,
        },
    ];
    assert!(validate_parallel_specs(&safe).is_ok());
}

#[test]
fn builds_qemu_args_with_root_disk_and_loadvm() {
    let mut cfg = BootConfig::default();
    cfg.load_snapshot = Some("booted".into());
    let args = build_qemu_args(
        &cfg,
        &PathBuf::from("OVMF_CODE.fd"),
        &PathBuf::from("ovmf_vars.qcow2"),
        ImageFormat::Qcow2,
        &PathBuf::from("esp.qcow2"),
        ImageFormat::Qcow2,
        false,
        Some((&PathBuf::from("root.qcow2"), ImageFormat::Qcow2, false)),
        &PathBuf::from("serial.log"),
        4444,
    );
    let joined = args.join(" ");
    assert!(joined.contains("if=pflash,format=qcow2,file=ovmf_vars.qcow2"));
    assert!(joined.contains("file=esp.qcow2,format=qcow2,if=none,id=usbstick"));
    assert!(joined.contains("file=root.qcow2,format=qcow2,if=none,id=rootdisk"));
    assert!(joined.contains("-loadvm booted"));
}

#[test]
fn parses_qemu_monitor_hex64() {
    let raw = "(qemu) x/gx 0xffffff8000e99b08\r\nffffff8000e99b08: 0xffffff8000f12340\r\n(qemu) ";
    assert_eq!(parse_monitor_hex64(raw), Some(0xffffff8000f12340));
    assert_eq!(parse_monitor_hex64("no address here"), None);
}

#[test]
fn parses_qemu_monitor_char_dump() {
    let raw = "(qemu) x/8bc 0xffffff8000f12340\r\n\
               ffffff8000f12340: 'h' 'i' '\\n' '\\'' '\\\\' '\\x41' '\\x00' '!'";
    assert_eq!(parse_monitor_chars(raw), "hi\n'\\A!");
}

#[test]
fn detects_boot_milestones_and_panic() {
    let serial = "\
anathema-xboot: start
anathema-xboot: kext block installed
anathema-xboot: exiting boot services
anathema-xboot: kernel copied, jumping
Waiting on <dict ID=\"0\"><key>IOProviderClass</key></dict>
";
    let dbg = "Darwin Kernel Version 27.2.0\npanic(cpu 0 caller 0xffffff8000123456): test panic\n";
    let m = analyze_boot_output(serial, dbg);
    assert!(m.xboot_started);
    assert!(m.kext_block_installed);
    assert!(m.exiting_boot_services);
    assert!(m.kernel_jumped);
    assert!(m.waiting_for_root);
    assert!(!m.userspace_reached);
    assert!(m.kernel_panic);
    assert_eq!(
        m.panic_line.as_deref(),
        Some("panic(cpu 0 caller 0xffffff8000123456): test panic")
    );

    let full = analyze_boot_output("anathema-xboot: start\nanx loadkext tmpfs: 0\nhello, launchd", "");
    assert!(full.userspace_reached);
    assert!(full.reached(BootMilestone::UserspaceReached));
}

#[test]
fn strips_ansi_and_prompt_from_monitor_output() {
    let raw = "(qemu) \x1b[Ki\x1b[Dinfo registers\r\nRAX=0000000000000001 RBX=0000000000000002\r\n(qemu) ";
    assert_eq!(
        clean_monitor_output(raw, "info registers"),
        "RAX=0000000000000001 RBX=0000000000000002"
    );
}

#[test]
fn summarizes_cargo_test_output() {
    let out = "running 3 tests\ntest result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n";
    assert_eq!(
        summarize_test_output(out, Some(0)),
        "test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out"
    );
    assert_eq!(summarize_test_output("", Some(101)), "exit code 101");
}

#[test]
fn picks_first_existing_firmware_pair() {
    let base = temp_dir("fw");
    let c = base.join("code.fd");
    let v = base.join("vars.fd");
    std::fs::write(&c, b"code").unwrap();
    std::fs::write(&v, b"vars").unwrap();

    let picked = pick_first_existing_pair(&[
        (base.join("missing.fd"), base.join("missing_v.fd")),
        (c.clone(), v.clone()),
    ])
    .unwrap();
    assert_eq!(picked.code, c);
    assert_eq!(picked.vars, v);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn renders_markdown_report_and_parallel_matrix() {
    let host = HostInfo {
        os: "windows".into(),
        arch: "x86_64".into(),
        repo_root: PathBuf::from(r"C:\repo\anathema"),
        cache_dir: PathBuf::from(r"C:\cache\kdk"),
        cargo_version: Some("cargo 1.99.1".into()),
        rustc_version: Some("rustc 1.99.1".into()),
        uefi_target_installed: true,
        qemu_path: None,
        qemu_version: None,
        qemu_img_path: None,
        qemu_img_version: None,
        firmware: None,
    };
    let steps = vec![StepResult {
        name: "anathema-media tests".into(),
        command: "cargo test -p anathema-media".into(),
        status: StepStatus::Passed,
        duration: Duration::from_secs(2),
        summary: "test result: ok. 12 passed; 0 failed".into(),
        output: String::new(),
    }];
    let md = render_markdown(&ReportInput {
        host: &host,
        steps: &steps,
        boot: None,
        runs: &[],
        boot_skip_reason: Some("qemu-system-x86_64 not found"),
        boot_image: None,
    });
    assert!(md.contains("# Anathema Automated Test Report"));
    assert!(md.contains("| anathema-media tests | PASSED | 2.0s |"));
    assert!(md.contains("SKIPPED (qemu-system-x86_64 not found)"));

    let outcomes = vec![
        BootRunOutcome {
            tag: "q35-haswell-smp1".into(),
            boot: BootConfig::default(),
            boot_image: PathBuf::from("esp.img"),
            run_dir: PathBuf::from("out/qemu/q35-haswell-smp1"),
            result: Ok(BootResult {
                duration: Duration::from_secs(3),
                registers: "RAX=0".into(),
                debug_buf: String::new(),
                serial_log: "anathema-xboot: start\nhello, launchd".into(),
                milestones: BootMilestones {
                    xboot_started: true,
                    kext_block_installed: false,
                    exiting_boot_services: false,
                    kernel_jumped: false,
                    waiting_for_root: false,
                    userspace_reached: true,
                    kernel_panic: false,
                    panic_line: None,
                },
                early_exit_reason: Some("reached userspace".into()),
                overlay_used: Some(PathBuf::from("out/qemu/q35-haswell-smp1/usbstick_overlay.qcow2")),
                snapshot_saved: Some("booted".into()),
            }),
        },
        BootRunOutcome {
            tag: "q35-epyc-smp1".into(),
            boot: BootConfig {
                cpu: "EPYC".into(),
                ..BootConfig::default()
            },
            boot_image: PathBuf::from("esp.img"),
            run_dir: PathBuf::from("out/qemu/q35-epyc-smp1"),
            result: Ok(BootResult {
                duration: Duration::from_secs(2),
                registers: String::new(),
                debug_buf: String::new(),
                serial_log: "anathema-xboot: start\npanic(cpu 0): div0".into(),
                milestones: BootMilestones {
                    xboot_started: true,
                    kext_block_installed: false,
                    exiting_boot_services: false,
                    kernel_jumped: false,
                    waiting_for_root: false,
                    userspace_reached: false,
                    kernel_panic: true,
                    panic_line: Some("panic(cpu 0): div0".into()),
                },
                early_exit_reason: Some("kernel panic detected".into()),
                overlay_used: None,
                snapshot_saved: None,
            }),
        },
    ];
    let parallel_md = render_markdown(&ReportInput {
        host: &host,
        steps: &steps,
        boot: None,
        runs: &outcomes,
        boot_skip_reason: None,
        boot_image: Some(&PathBuf::from("esp.img")),
    });
    assert!(parallel_md.contains("## Parallel QEMU Boot Matrix"));
    assert!(parallel_md.contains("| q35-haswell-smp1 |"));
    assert!(parallel_md.contains("| q35-epyc-smp1 |"));
    assert!(parallel_md.contains("Saved VM snapshot"));
}

#[cfg(unix)]
#[test]
fn runs_parallel_mock_qemu_with_early_exit_and_overlays() {
    use std::os::unix::fs::PermissionsExt;

    if std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_err()
    {
        return;
    }
    let loopback_probe = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| std::net::TcpStream::connect(l.local_addr()?));
    if matches!(loopback_probe, Err(ref e) if e.kind() == std::io::ErrorKind::PermissionDenied) {
        return;
    }

    let base = temp_dir("mock-qemu");
    let code_fd = base.join("OVMF_CODE.fd");
    let vars_fd = base.join("OVMF_VARS.fd");
    let disk = base.join("esp.img");
    std::fs::write(&code_fd, b"code").unwrap();
    std::fs::write(&vars_fd, b"vars").unwrap();
    std::fs::write(&disk, b"rawdisk").unwrap();

    // Mock qemu-img that creates valid qcow2-magic files for overlays and conversions.
    let mock_qemu_img = base.join("qemu-img");
    std::fs::write(
        &mock_qemu_img,
        "#!/bin/sh\nout=\"\"\nfor a in \"$@\"; do out=\"$a\"; done\nprintf 'QFI\\xfb\\x00\\x00\\x00\\x03' > \"$out\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&mock_qemu_img, std::fs::Permissions::from_mode(0o755)).unwrap();

    // Verify prepare_drive creates a qcow2 overlay using mock qemu-img.
    let ov_dir = base.join("ov-check");
    std::fs::create_dir_all(&ov_dir).unwrap();
    let prepared = prepare_drive(
        &disk,
        "usbstick",
        &ov_dir,
        SnapshotMode::Overlay,
        None,
        Some(&mock_qemu_img),
        false,
    )
    .unwrap();
    assert_eq!(prepared.format, ImageFormat::Qcow2);
    assert!(!prepared.qemu_snapshot_flag);
    assert_eq!(detect_image_format(&prepared.path), ImageFormat::Qcow2);

    // Mock qemu-system-x86_64: writes serial milestones (EPYC panics, Haswell reaches userspace)
    // and serves the TCP QEMU monitor including `savevm`.
    let mock_qemu = base.join("qemu-system-x86_64");
    std::fs::write(
        &mock_qemu,
        r#"#!/usr/bin/env python3
import socket, sys, time

args = sys.argv[1:]
def opt(flag):
    i = args.index(flag)
    return args[i + 1]

cpu = opt("-cpu")
serial_path = opt("-serial").split("file:", 1)[1]
mon_port = int(opt("-monitor").split(":")[2].split(",")[0])

srv = socket.socket()
srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
srv.bind(("127.0.0.1", mon_port))
srv.listen(1)
srv.settimeout(10)

with open(serial_path, "w") as f:
    f.write("anathema-xboot: start\n")
    if "EPYC" in cpu:
        f.write("panic(cpu 0 caller 0xffffff8000123456): mock div0\n")
    else:
        f.write("hello, launchd\n")
    f.flush()

conn, _ = srv.accept()
conn.sendall(b"(qemu) ")
buf = b""
while True:
    chunk = conn.recv(4096)
    if not chunk:
        break
    buf += chunk
    while b"\n" in buf:
        line, buf = buf.split(b"\n", 1)
        cmd = line.decode().strip()
        if cmd == "info registers":
            conn.sendall(b"RAX=0000000000000001\r\n(qemu) ")
        elif cmd.startswith("savevm "):
            conn.sendall(b"\r\n(qemu) ")
        elif cmd == "quit":
            conn.close()
            srv.close()
            sys.exit(0)
        else:
            conn.sendall(b"\r\n(qemu) ")
"#,
    )
    .unwrap();
    std::fs::set_permissions(&mock_qemu, std::fs::Permissions::from_mode(0o755)).unwrap();

    let mut cfg_ok = BootConfig::default();
    cfg_ok.wait_secs = 20;
    cfg_ok.snapshot_mode = SnapshotMode::Overlay;
    cfg_ok.until_milestone = Some(BootMilestone::UserspaceReached);
    cfg_ok.save_snapshot = Some("booted".into());

    let mut cfg_panic = BootConfig::default();
    cfg_panic.cpu = "EPYC".into();
    cfg_panic.wait_secs = 20;
    cfg_panic.snapshot_mode = SnapshotMode::Transient;

    let specs = vec![
        BootRunSpec {
            tag: "haswell".into(),
            boot_image: disk.clone(),
            boot: cfg_ok,
        },
        BootRunSpec {
            tag: "epyc".into(),
            boot_image: disk.clone(),
            boot: cfg_panic,
        },
    ];

    let fw = anathema_test::env::FirmwarePair {
        code: code_fd,
        vars: vars_fd,
    };
    let outcomes = run_qemu_parallel(
        &mock_qemu,
        Some(&mock_qemu_img),
        &fw,
        &base.join("runs"),
        &specs,
        2,
    )
    .unwrap();

    assert_eq!(outcomes.len(), 2);
    let r0 = outcomes[0].result.as_ref().unwrap();
    assert!(r0.milestones.userspace_reached);
    assert_eq!(r0.early_exit_reason.as_deref(), Some("reached userspace"));
    assert_eq!(r0.snapshot_saved.as_deref(), Some("booted"));
    assert!(r0.duration.as_secs() < 10);

    let r1 = outcomes[1].result.as_ref().unwrap();
    assert!(r1.milestones.kernel_panic);
    assert_eq!(r1.early_exit_reason.as_deref(), Some("kernel panic detected"));
    assert!(r1.duration.as_secs() < 10);

    let _ = std::fs::remove_dir_all(&base);
}
