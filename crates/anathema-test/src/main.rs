//! `anathema-test`: one-command cross-platform test, KDK/ESP setup, QEMU boot, and report tool.

use anathema_test::cli::{expand_boot_specs, parse_args, SnapshotCommand, USAGE};
use anathema_test::env::{default_cache_dir, find_qemu, find_qemu_img, find_repo_root, probe_host};
use anathema_test::hwinfo;
use anathema_test::qemu::{run_qemu_parallel, BootRunOutcome};
use anathema_test::report::{render_markdown, ReportInput};
use anathema_test::runner::{
    build_xboot, prepare_esp_image, run_test_suites, target_dir, StepResult, StepStatus,
};
use anathema_test::snapshot::{
    apply_snapshot, create_overlay, create_snapshot, delete_snapshot, list_snapshots,
};
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    match run() {
        Ok(ok) => {
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("anathema-test: error: {e:#}");
            ExitCode::from(1)
        }
    }
}

fn run_snapshot_subcommand(cmd: SnapshotCommand, explicit_qemu_img: Option<&Path>) -> Result<bool> {
    let qemu_bin = find_qemu(None);
    let qemu_img = find_qemu_img(explicit_qemu_img, qemu_bin.as_deref())
        .context("`qemu-img` not found (install QEMU or pass --qemu-img)")?;
    match cmd {
        SnapshotCommand::CreateOverlay { base, out } => {
            create_overlay(&qemu_img, &base, &out)?;
            println!("Created qcow2 overlay {} -> {}", out.display(), base.display());
        }
        SnapshotCommand::List { image } => {
            let list = list_snapshots(&qemu_img, &image)?;
            if list.is_empty() {
                println!("No snapshots in {}", image.display());
            } else {
                println!("{:<6} {:<20} {:<12} {:<20} {}", "ID", "TAG", "VM SIZE", "DATE", "VM CLOCK");
                for s in list {
                    println!("{:<6} {:<20} {:<12} {:<20} {}", s.id, s.tag, s.vm_size, s.date, s.vm_clock);
                }
            }
        }
        SnapshotCommand::Create { image, tag } => {
            create_snapshot(&qemu_img, &image, &tag)?;
            println!("Created snapshot `{tag}` in {}", image.display());
        }
        SnapshotCommand::Apply { image, tag } => {
            apply_snapshot(&qemu_img, &image, &tag)?;
            println!("Applied snapshot `{tag}` in {}", image.display());
        }
        SnapshotCommand::Delete { image, tag } => {
            delete_snapshot(&qemu_img, &image, &tag)?;
            println!("Deleted snapshot `{tag}` from {}", image.display());
        }
    }
    Ok(true)
}

fn run() -> Result<bool> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = parse_args(&args)?;
    if cli.help {
        println!("{USAGE}");
        return Ok(true);
    }
    if cli.hwinfo {
        let info = hwinfo::collect();
        print!("{}", hwinfo::render_hardware_report(&info));
        return Ok(true);
    }
    if let Some(sub) = cli.snapshot_cmd {
        return run_snapshot_subcommand(sub, cli.qemu_img_path.as_deref());
    }

    let cwd = std::env::current_dir()?;
    let repo_root = find_repo_root(&cwd)
        .or_else(|| find_repo_root(Path::new(env!("CARGO_MANIFEST_DIR"))))
        .context("could not locate the anathema workspace root")?;
    let cache_dir = cli.cache_dir.clone().unwrap_or_else(default_cache_dir);
    let out_dir = cli
        .out_dir
        .clone()
        .unwrap_or_else(|| target_dir(&repo_root).join("anathema-test"));
    std::fs::create_dir_all(&out_dir).with_context(|| format!("creating {}", out_dir.display()))?;
    let report_path = cli
        .report_path
        .clone()
        .unwrap_or_else(|| out_dir.join("report.md"));
    let esp_img = out_dir.join("esp.img");

    let host = probe_host(
        &repo_root,
        &cache_dir,
        cli.qemu_path.as_deref(),
        cli.qemu_img_path.as_deref(),
        cli.ovmf_code.as_deref(),
        cli.ovmf_vars.as_deref(),
    );
    if host.cargo_version.is_none() {
        bail!("`cargo` was not found on PATH; install Rust (https://rustup.rs) first");
    }

    let mut steps: Vec<StepResult> = Vec::new();
    let mut efi_path: Option<PathBuf> = None;

    if host.uefi_target_installed {
        println!("[1/4] Building anathema-xboot (x86_64-unknown-uefi)...");
        let (step, efi) = build_xboot(&repo_root)?;
        println!("      {} ({:.1}s)", step.status.as_str(), step.duration.as_secs_f64());
        if step.status == StepStatus::Passed {
            efi_path = Some(efi);
        }
        steps.push(step);
    } else {
        println!("[1/4] Skipping anathema-xboot (run `rustup target add x86_64-unknown-uefi` to enable)");
        steps.push(StepResult {
            name: "build anathema-xboot".to_string(),
            command: "cargo build --release -p anathema-xboot --target x86_64-unknown-uefi".to_string(),
            status: StepStatus::Skipped,
            duration: Default::default(),
            summary: "skipped: rustup target x86_64-unknown-uefi is not installed".to_string(),
            output: String::new(),
        });
    }

    let mut boot_image: Option<PathBuf> = None;
    if let Some(disk) = cli.disk_img.as_ref() {
        if !disk.is_file() {
            bail!("--disk image does not exist: {}", disk.display());
        }
        println!("[2/4] Using provided disk image {} (skipping KDK/ESP build)", disk.display());
        boot_image = Some(disk.clone());
    } else if cli.skip_kdk {
        println!("[2/4] Skipping KDK download & ESP image (--skip-kdk)");
    } else if let Some(efi) = efi_path.as_deref() {
        println!("[2/4] Preparing KDKs, linking xkc.bin, and building {}...", esp_img.display());
        let step = prepare_esp_image(&repo_root, efi, &cache_dir, &esp_img)?;
        println!("      {} ({:.1}s)", step.status.as_str(), step.duration.as_secs_f64());
        if step.status == StepStatus::Passed && esp_img.is_file() {
            boot_image = Some(esp_img.clone());
        }
        steps.push(step);
    } else {
        println!("[2/4] Skipping KDK & ESP image (anathema-xboot.efi unavailable)");
        steps.push(StepResult {
            name: "prepare KDKs & build ESP image".to_string(),
            command: "cargo run --release -p anathema-setup --bin anathema-esp".to_string(),
            status: StepStatus::Skipped,
            duration: Default::default(),
            summary: "skipped: anathema-xboot.efi not built".to_string(),
            output: String::new(),
        });
    }

    if cli.skip_tests {
        println!("[3/4] Skipping workspace unit tests (--skip-tests)");
    } else {
        println!("[3/4] Running workspace test suites...");
        for s in run_test_suites(&repo_root, efi_path.as_deref()) {
            println!("      {:<30} {} ({})", s.name, s.status.as_str(), s.summary);
            steps.push(s);
        }
    }

    let mut boot_outcomes: Vec<BootRunOutcome> = Vec::new();
    let mut boot_skip: Option<String> = None;
    if cli.skip_boot || (cli.skip_kdk && boot_image.is_none()) {
        boot_skip = Some("disabled by CLI flag".to_string());
        println!("[4/4] Skipping QEMU kernel boot");
    } else if let Some(img) = boot_image.as_deref() {
        if let (Some(q), Some(fw)) = (host.qemu_path.as_deref(), host.firmware.as_ref()) {
            let specs = expand_boot_specs(&cli, img);
            let default_jobs = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(2);
            let jobs = cli.jobs.unwrap_or(default_jobs).min(specs.len().max(1));
            println!(
                "[4/4] Running {} QEMU boot(s) (jobs={}, wait={}s, snapshot={})...",
                specs.len(),
                jobs,
                cli.boot.wait_secs,
                cli.boot.snapshot_mode.as_str()
            );
            boot_outcomes = run_qemu_parallel(
                q,
                host.qemu_img_path.as_deref(),
                fw,
                &out_dir.join("qemu"),
                &specs,
                jobs,
            )?;
            for o in &boot_outcomes {
                match &o.result {
                    Ok(b) => {
                        let extra = b
                            .early_exit_reason
                            .as_deref()
                            .map(|r| format!(", exit={r}"))
                            .unwrap_or_default();
                        println!(
                            "      [{}] {:.1}s: xboot={}, kext_block={}, jumped={}, waiting_root={}, userspace={}, panic={}{}",
                            o.tag,
                            b.duration.as_secs_f64(),
                            b.milestones.xboot_started,
                            b.milestones.kext_block_installed,
                            b.milestones.kernel_jumped,
                            b.milestones.waiting_for_root,
                            b.milestones.userspace_reached,
                            b.milestones.kernel_panic,
                            extra
                        );
                        if let Some(ov) = &b.overlay_used {
                            println!("      [{}] overlay: {}", o.tag, ov.display());
                        }
                        if let Some(snap) = &b.snapshot_saved {
                            println!("      [{}] saved snapshot: {}", o.tag, snap);
                        }
                    }
                    Err(e) => {
                        eprintln!("      [{}] QEMU error: {e:#}", o.tag);
                    }
                }
            }
        } else {
            let missing = if host.qemu_path.is_none() {
                "qemu-system-x86_64 not found (install QEMU or pass --qemu)"
            } else {
                "OVMF/EDK2 firmware not found (pass --ovmf-code/--ovmf-vars or set OVMF_CODE/OVMF_VARS)"
            };
            boot_skip = Some(missing.to_string());
            println!("[4/4] Skipping QEMU kernel boot ({missing})");
        }
    } else {
        boot_skip = Some("ESP image was not built".to_string());
        println!("[4/4] Skipping QEMU kernel boot (ESP image not built)");
    }

    let single_boot = if boot_outcomes.len() == 1 {
        boot_outcomes[0].result.as_ref().ok()
    } else {
        None
    };
    let md = render_markdown(&ReportInput {
        host: &host,
        steps: &steps,
        boot: single_boot,
        runs: &boot_outcomes,
        boot_skip_reason: boot_skip.as_deref(),
        boot_image: boot_image.as_deref(),
    });
    if let Some(parent) = report_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&report_path, &md)
        .with_context(|| format!("writing {}", report_path.display()))?;
    println!("Report written to {}", report_path.display());

    let any_step_failed = steps.iter().any(|s| s.status == StepStatus::Failed);
    let any_boot_failed = boot_outcomes.iter().any(|o| o.result.is_err());
    Ok(!any_step_failed && !any_boot_failed)
}
