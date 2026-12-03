//! Cross-platform QEMU boot runner using a TCP QEMU monitor (works on Windows, Linux, and macOS).
//! Supports parallel runs, QCOW2 copy-on-write overlays, live VM snapshots (`savevm`/`loadvm`),
//! separate root disk attachment, and milestone/panic early-exit polling.

use crate::env::FirmwarePair;
use crate::snapshot::{
    convert_to_qcow2, detect_image_format, prepare_drive, ImageFormat, SnapshotMode,
};
use anyhow::{bail, Context, Result};
use std::collections::{HashSet, VecDeque};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootMilestone {
    XbootStarted,
    KextBlockInstalled,
    ExitingBootServices,
    KernelJumped,
    WaitingForRoot,
    UserspaceReached,
}

impl BootMilestone {
    pub fn as_str(self) -> &'static str {
        match self {
            BootMilestone::XbootStarted => "xboot",
            BootMilestone::KextBlockInstalled => "kext-block",
            BootMilestone::ExitingBootServices => "boot-services",
            BootMilestone::KernelJumped => "kernel",
            BootMilestone::WaitingForRoot => "waiting-root",
            BootMilestone::UserspaceReached => "userspace",
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "xboot" | "xboot-started" => Ok(BootMilestone::XbootStarted),
            "kext-block" | "kext" | "xkc" => Ok(BootMilestone::KextBlockInstalled),
            "boot-services" | "ebs" => Ok(BootMilestone::ExitingBootServices),
            "kernel" | "kernel-jumped" => Ok(BootMilestone::KernelJumped),
            "waiting-root" | "root" => Ok(BootMilestone::WaitingForRoot),
            "userspace" | "launchd" => Ok(BootMilestone::UserspaceReached),
            other => bail!(
                "unknown milestone `{other}` (expected: xboot, kext-block, boot-services, kernel, waiting-root, userspace)"
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootConfig {
    pub machine: String,
    pub cpu: String,
    pub smp: u32,
    pub accel: String,
    pub wait_secs: u64,
    pub snapshot_mode: SnapshotMode,
    pub overlay_path: Option<PathBuf>,
    pub root_disk: Option<PathBuf>,
    pub root_overlay_path: Option<PathBuf>,
    pub save_snapshot: Option<String>,
    pub load_snapshot: Option<String>,
    pub until_milestone: Option<BootMilestone>,
    pub stop_on_panic: bool,
}

impl Default for BootConfig {
    fn default() -> Self {
        Self {
            machine: "q35".to_string(),
            cpu: "Haswell".to_string(),
            smp: 1,
            accel: "tcg".to_string(),
            wait_secs: 60,
            snapshot_mode: SnapshotMode::Transient,
            overlay_path: None,
            root_disk: None,
            root_overlay_path: None,
            save_snapshot: None,
            load_snapshot: None,
            until_milestone: None,
            stop_on_panic: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootMilestones {
    pub xboot_started: bool,
    pub kext_block_installed: bool,
    pub exiting_boot_services: bool,
    pub kernel_jumped: bool,
    pub waiting_for_root: bool,
    pub userspace_reached: bool,
    pub kernel_panic: bool,
    pub panic_line: Option<String>,
}

impl BootMilestones {
    pub fn reached(&self, milestone: BootMilestone) -> bool {
        match milestone {
            BootMilestone::XbootStarted => self.xboot_started,
            BootMilestone::KextBlockInstalled => self.kext_block_installed,
            BootMilestone::ExitingBootServices => self.exiting_boot_services,
            BootMilestone::KernelJumped => self.kernel_jumped,
            BootMilestone::WaitingForRoot => self.waiting_for_root,
            BootMilestone::UserspaceReached => self.userspace_reached,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BootResult {
    pub duration: Duration,
    pub registers: String,
    pub debug_buf: String,
    pub serial_log: String,
    pub milestones: BootMilestones,
    pub early_exit_reason: Option<String>,
    pub overlay_used: Option<PathBuf>,
    pub snapshot_saved: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BootRunSpec {
    pub tag: String,
    pub boot_image: PathBuf,
    pub boot: BootConfig,
}

#[derive(Debug)]
pub struct BootRunOutcome {
    pub tag: String,
    pub boot: BootConfig,
    pub boot_image: PathBuf,
    pub run_dir: PathBuf,
    pub result: Result<BootResult>,
}

fn free_tcp_port() -> Result<u16> {
    let listener =
        TcpListener::bind("127.0.0.1:0").context("binding ephemeral port for QEMU monitor")?;
    Ok(listener.local_addr()?.port())
}

fn connect_monitor(port: u16, mut child: Option<&mut Child>) -> Option<TcpStream> {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Ok(stream) = TcpStream::connect(("127.0.0.1", port)) {
            return Some(stream);
        }
        if Instant::now() >= deadline {
            return None;
        }
        if let Some(c) = child.as_deref_mut() {
            if matches!(c.try_wait(), Ok(Some(_))) {
                return TcpStream::connect(("127.0.0.1", port)).ok();
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

struct ChildGuard(Option<Child>);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Strip ANSI CSI sequences and carriage returns from QEMU monitor text, and drop any echoed prompt/command prefix.
pub fn clean_monitor_output(raw: &str, cmd: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
        } else if c != '\r' {
            cleaned.push(c);
        }
    }
    let mut lines: Vec<&str> = cleaned.lines().collect();
    if let Some(first) = lines.first() {
        if first.contains("(qemu)") || (!cmd.is_empty() && first.contains(cmd)) {
            lines.remove(0);
        }
    }
    if let Some(last) = lines.last() {
        if last.trim() == "(qemu)" {
            lines.pop();
        }
    }
    lines.join("\n")
}

fn read_until_prompt(stream: &mut TcpStream, timeout: Duration) -> String {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    let deadline = Instant::now() + timeout;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
    while Instant::now() < deadline {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                out.extend_from_slice(&buf[..n]);
                if out.ends_with(b"(qemu) ") || out.len() >= 1 << 20 {
                    break;
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                if out.ends_with(b"(qemu) ") {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn monitor_cmd_timeout(stream: &mut TcpStream, cmd: &str, timeout: Duration) -> String {
    let _ = stream.write_all(format!("{cmd}\n").as_bytes());
    let _ = stream.flush();
    let raw = read_until_prompt(stream, timeout);
    clean_monitor_output(&raw, cmd)
}

fn monitor_cmd(stream: &mut TcpStream, cmd: &str) -> String {
    monitor_cmd_timeout(stream, cmd, Duration::from_secs(3))
}

/// Parse the last `0x...` pointer printed by QEMU monitor `x/gx 0xffffff...`.
pub fn parse_monitor_hex64(output: &str) -> Option<u64> {
    let mut last = None;
    for line in output.lines() {
        if let Some((_, rhs)) = line.split_once(':') {
            for tok in rhs.split_whitespace() {
                if let Some(hex) = tok.strip_prefix("0x") {
                    if let Ok(v) = u64::from_str_radix(hex.trim_end_matches(','), 16) {
                        last = Some(v);
                    }
                }
            }
        }
    }
    last
}

/// Parse character literals emitted by QEMU monitor `x/<N>bc <addr>`.
pub fn parse_monitor_chars(output: &str) -> String {
    let mut out = String::new();
    let bytes = output.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\'' {
            if let Some(end_rel) = find_closing_quote(&bytes[i + 1..]) {
                let inner = &output[i + 1..i + 1 + end_rel];
                decode_char_token(inner, &mut out);
                i += 1 + end_rel + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn find_closing_quote(slice: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < slice.len() {
        if slice[i] == b'\\' && i + 1 < slice.len() {
            i += 2;
            continue;
        }
        if slice[i] == b'\'' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn decode_char_token(tok: &str, out: &mut String) {
    match tok {
        "\\n" => out.push('\n'),
        "\\r" => {}
        "\\t" => out.push('\t'),
        "\\'" => out.push('\''),
        "\\\\" => out.push('\\'),
        s if s.starts_with("\\x") && s.len() == 4 => {
            if let Ok(b) = u8::from_str_radix(&s[2..], 16) {
                if b.is_ascii_graphic() || b == b' ' {
                    out.push(b as char);
                }
            }
        }
        s => out.push_str(s),
    }
}

/// Analyze serial output and kernel debug buffer for Anathema boot milestones.
pub fn analyze_boot_output(serial: &str, debug_buf: &str) -> BootMilestones {
    let combined = format!("{serial}\n{debug_buf}");
    let panic_line = combined
        .lines()
        .find(|l| l.contains("panic(cpu") || l.contains("Debugger called:"))
        .map(|l| l.trim().to_string());
    BootMilestones {
        xboot_started: serial.contains("anathema-xboot: start")
            || serial.contains("anathema-xboot: native"),
        kext_block_installed: serial.contains("anathema-xboot: kext block installed"),
        exiting_boot_services: serial.contains("anathema-xboot: exiting boot services"),
        kernel_jumped: serial.contains("anathema-xboot: kernel copied, jumping"),
        waiting_for_root: serial.contains("Waiting on <dict")
            || serial.contains("Still waiting for root device"),
        userspace_reached: serial.contains("anx loadkext")
            || serial.contains("anx sandbox")
            || serial.contains("hello, launchd")
            || serial.contains("BaseSystem environment"),
        kernel_panic: panic_line.is_some(),
        panic_line,
    }
}

fn vars_sidecar_path(disk: &Path) -> PathBuf {
    let mut os = disk.as_os_str().to_os_string();
    os.push(".vars.qcow2");
    PathBuf::from(os)
}

fn prepare_ovmf_vars(
    fw_vars: &Path,
    run_dir: &Path,
    primary_drive_path: &Path,
    primary_source: &Path,
    save_snapshot: Option<&str>,
    load_snapshot: Option<&str>,
    qemu_img: Option<&Path>,
) -> Result<(PathBuf, ImageFormat)> {
    let needs_qcow2 = save_snapshot.is_some() || load_snapshot.is_some();
    if !needs_qcow2 {
        let vars_copy = run_dir.join("ovmf_vars.fd");
        std::fs::copy(fw_vars, &vars_copy).with_context(|| {
            format!("copying {} to {}", fw_vars.display(), vars_copy.display())
        })?;
        return Ok((vars_copy, detect_image_format(fw_vars)));
    }

    let sidecar_for_source = vars_sidecar_path(primary_source);
    let sidecar_for_drive = vars_sidecar_path(primary_drive_path);
    let run_vars = run_dir.join("ovmf_vars.qcow2");

    if load_snapshot.is_some() {
        let fallback_run_vars = primary_source.parent().map(|p| p.join("ovmf_vars.qcow2"));
        let src = if sidecar_for_source.is_file() {
            &sidecar_for_source
        } else if sidecar_for_drive.is_file() {
            &sidecar_for_drive
        } else if let Some(ref rv) = fallback_run_vars.as_ref().filter(|p| p.is_file()) {
            rv.as_path()
        } else if detect_image_format(fw_vars) == ImageFormat::Qcow2 {
            fw_vars
        } else {
            bail!(
                "--load-snapshot requires a saved OVMF vars qcow2 sidecar (expected {})",
                sidecar_for_source.display()
            );
        };
        std::fs::copy(src, &run_vars)
            .with_context(|| format!("cloning {} to {}", src.display(), run_vars.display()))?;
        return Ok((run_vars, ImageFormat::Qcow2));
    }

    // Saving a snapshot: keep a `.vars.qcow2` sidecar right next to the writable qcow2 disk.
    let target = sidecar_for_drive;
    if !target.exists() {
        if detect_image_format(fw_vars) == ImageFormat::Qcow2 {
            std::fs::copy(fw_vars, &target).with_context(|| {
                format!("copying {} to {}", fw_vars.display(), target.display())
            })?;
        } else {
            let qi = qemu_img.context(
                "--save-snapshot requires `qemu-img` to store UEFI NVRAM in qcow2 format",
            )?;
            convert_to_qcow2(qi, fw_vars, &target)?;
        }
    }
    Ok((target, ImageFormat::Qcow2))
}

fn format_drive_arg(path: &Path, fmt: ImageFormat, id: &str, snapshot_flag: bool) -> String {
    let snap = if snapshot_flag { ",snapshot=on" } else { "" };
    format!(
        "file={},format={},if=none,id={}{}",
        path.display(),
        fmt.as_str(),
        id,
        snap
    )
}

/// Build the QEMU CLI arguments for a boot run (separated for deterministic unit testing).
#[allow(clippy::too_many_arguments)]
pub fn build_qemu_args(
    cfg: &BootConfig,
    fw_code: &Path,
    vars_path: &Path,
    vars_fmt: ImageFormat,
    boot_drive_path: &Path,
    boot_drive_fmt: ImageFormat,
    boot_snapshot_flag: bool,
    root_drive: Option<(&Path, ImageFormat, bool)>,
    serial_path: &Path,
    monitor_port: u16,
) -> Vec<String> {
    let mut args = vec![
        "-machine".to_string(),
        cfg.machine.clone(),
        "-cpu".to_string(),
        cfg.cpu.clone(),
        "-m".to_string(),
        "2G".to_string(),
        "-smp".to_string(),
        cfg.smp.to_string(),
        "-accel".to_string(),
        cfg.accel.clone(),
        "-display".to_string(),
        "none".to_string(),
        "-no-reboot".to_string(),
        "-drive".to_string(),
        format!("if=pflash,format=raw,readonly=on,file={}", fw_code.display()),
        "-drive".to_string(),
        format!(
            "if=pflash,format={},file={}",
            vars_fmt.as_str(),
            vars_path.display()
        ),
        "-device".to_string(),
        "qemu-xhci,id=xhci".to_string(),
        "-drive".to_string(),
        format_drive_arg(boot_drive_path, boot_drive_fmt, "usbstick", boot_snapshot_flag),
        "-device".to_string(),
        "usb-storage,bus=xhci.0,drive=usbstick,bootindex=0".to_string(),
    ];
    if let Some((root_path, root_fmt, root_snap)) = root_drive {
        args.push("-drive".to_string());
        args.push(format_drive_arg(root_path, root_fmt, "rootdisk", root_snap));
        args.push("-device".to_string());
        args.push("usb-storage,bus=xhci.0,drive=rootdisk".to_string());
    }
    if let Some(snap_name) = &cfg.load_snapshot {
        args.push("-loadvm".to_string());
        args.push(snap_name.clone());
    }
    args.extend([
        "-serial".to_string(),
        format!("file:{}", serial_path.display()),
        "-monitor".to_string(),
        format!("tcp:127.0.0.1:{monitor_port},server,nowait"),
    ]);
    args
}

/// Launch QEMU with the ESP/GPT image (and optional root disk), capture serial + debug buffer,
/// optionally exit early on panic or target milestone, and optionally save a VM+disk snapshot.
pub fn run_qemu_boot(
    qemu_bin: &Path,
    qemu_img: Option<&Path>,
    fw: &FirmwarePair,
    esp_img: &Path,
    run_dir: &Path,
    cfg: &BootConfig,
) -> Result<BootResult> {
    std::fs::create_dir_all(run_dir).with_context(|| format!("creating {}", run_dir.display()))?;

    let effective_mode = if cfg.save_snapshot.is_some() && cfg.snapshot_mode == SnapshotMode::Transient {
        SnapshotMode::Overlay
    } else {
        cfg.snapshot_mode
    };
    let clone_for_loadvm =
        cfg.load_snapshot.is_some() && effective_mode != SnapshotMode::ReadWrite;

    let boot_drive = prepare_drive(
        esp_img,
        "usbstick",
        run_dir,
        effective_mode,
        cfg.overlay_path.as_deref(),
        qemu_img,
        clone_for_loadvm,
    )?;

    let root_drive = match cfg.root_disk.as_deref() {
        Some(root) => {
            if !root.is_file() {
                bail!("--root-disk image does not exist: {}", root.display());
            }
            Some(prepare_drive(
                root,
                "rootdisk",
                run_dir,
                effective_mode,
                cfg.root_overlay_path.as_deref(),
                qemu_img,
                clone_for_loadvm,
            )?)
        }
        None => None,
    };

    let (vars_path, vars_fmt) = prepare_ovmf_vars(
        &fw.vars,
        run_dir,
        &boot_drive.path,
        esp_img,
        cfg.save_snapshot.as_deref(),
        cfg.load_snapshot.as_deref(),
        qemu_img,
    )?;

    let serial_path = run_dir.join("serial.log");
    let _ = std::fs::remove_file(&serial_path);
    let port = free_tcp_port()?;

    let root_tuple = root_drive
        .as_ref()
        .map(|d| (d.path.as_path(), d.format, d.qemu_snapshot_flag));
    let qemu_args = build_qemu_args(
        cfg,
        &fw.code,
        &vars_path,
        vars_fmt,
        &boot_drive.path,
        boot_drive.format,
        boot_drive.qemu_snapshot_flag,
        root_tuple,
        &serial_path,
        port,
    );

    let start = Instant::now();
    let child = Command::new(qemu_bin)
        .args(&qemu_args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("spawning {}", qemu_bin.display()))?;
    let mut guard = ChildGuard(Some(child));

    let early_exit_reason = wait_for_boot(guard.0.as_mut(), &serial_path, cfg)?;

    let mut registers = String::new();
    let mut debug_buf = String::new();
    let mut snapshot_saved = None;
    if let Some(mut mon) = connect_monitor(port, guard.0.as_mut()) {
        let _ = read_until_prompt(&mut mon, Duration::from_secs(2));
        registers = monitor_cmd(&mut mon, "info registers")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let base_raw = monitor_cmd(&mut mon, "x/gx 0xffffff8000e99b08");
        let ptr_raw = monitor_cmd(&mut mon, "x/gx 0xffffff8000e99b10");
        if let (Some(base), Some(ptr)) =
            (parse_monitor_hex64(&base_raw), parse_monitor_hex64(&ptr_raw))
        {
            let n = ptr.saturating_sub(base).min(1500);
            if base != 0 && n > 0 {
                let raw_buf = monitor_cmd(&mut mon, &format!("x/{n}bc {base:#x}"));
                debug_buf = parse_monitor_chars(&raw_buf);
            }
        }
        if let Some(snap_name) = &cfg.save_snapshot {
            let resp = monitor_cmd_timeout(
                &mut mon,
                &format!("savevm {snap_name}"),
                Duration::from_secs(60),
            );
            let lower = resp.to_ascii_lowercase();
            if lower.contains("error") || lower.contains("does not support") {
                bail!("QEMU savevm `{snap_name}` failed: {}", resp.trim());
            }
            snapshot_saved = Some(snap_name.clone());
        }
        let _ = monitor_cmd(&mut mon, "quit");
    } else if let Some(snap_name) = &cfg.save_snapshot {
        bail!("could not connect to QEMU monitor to save snapshot `{snap_name}`");
    }

    drop(guard);
    let duration = start.elapsed();
    let serial_log = std::fs::read_to_string(&serial_path).unwrap_or_default();
    if !debug_buf.is_empty() {
        let _ = std::fs::write(run_dir.join("debug_buf.txt"), &debug_buf);
    }
    let milestones = analyze_boot_output(&serial_log, &debug_buf);
    let overlay_used = if boot_drive.format == ImageFormat::Qcow2 && !boot_drive.qemu_snapshot_flag
    {
        Some(boot_drive.path)
    } else {
        None
    };

    Ok(BootResult {
        duration,
        registers,
        debug_buf,
        serial_log,
        milestones,
        early_exit_reason,
        overlay_used,
        snapshot_saved,
    })
}

fn wait_for_boot(
    mut child: Option<&mut Child>,
    serial_path: &Path,
    cfg: &BootConfig,
) -> Result<Option<String>> {
    let deadline = Instant::now() + Duration::from_secs(cfg.wait_secs);
    let mut panic_seen_at: Option<Instant> = None;
    let panic_grace = Duration::from_millis(1500);

    while Instant::now() < deadline {
        if let Some(c) = child.as_deref_mut() {
            if c.try_wait()?.is_some() {
                return Ok(Some("qemu exited".to_string()));
            }
        }
        if let Ok(serial) = std::fs::read_to_string(serial_path) {
            let m = analyze_boot_output(&serial, "");
            if let Some(target) = cfg.until_milestone {
                if m.reached(target) {
                    return Ok(Some(format!("reached {}", target.as_str())));
                }
            }
            if cfg.stop_on_panic && m.kernel_panic {
                let first = panic_seen_at.get_or_insert_with(Instant::now);
                if first.elapsed() >= panic_grace {
                    return Ok(Some("kernel panic detected".to_string()));
                }
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(None)
}

/// Validate that parallel runs will not concurrently mutate the same image file.
pub fn validate_parallel_specs(specs: &[BootRunSpec]) -> Result<()> {
    if specs.len() <= 1 {
        return Ok(());
    }
    let mut rw_images: HashSet<PathBuf> = HashSet::new();
    let mut explicit_overlays: HashSet<PathBuf> = HashSet::new();
    for s in specs {
        let mut check_rw = |p: &Path| -> Result<()> {
            if s.boot.snapshot_mode == SnapshotMode::ReadWrite {
                let key = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
                if !rw_images.insert(key) {
                    bail!(
                        "parallel runs cannot share {} in read-write mode (use --snapshot-mode transient or overlay)",
                        p.display()
                    );
                }
            }
            Ok(())
        };
        check_rw(&s.boot_image)?;
        if let Some(root) = &s.boot.root_disk {
            check_rw(root)?;
        }
        if let Some(ov) = &s.boot.overlay_path {
            if !explicit_overlays.insert(ov.clone()) {
                bail!(
                    "parallel runs cannot share explicit overlay {}",
                    ov.display()
                );
            }
        }
        if let Some(ov) = &s.boot.root_overlay_path {
            if !explicit_overlays.insert(ov.clone()) {
                bail!(
                    "parallel runs cannot share explicit root overlay {}",
                    ov.display()
                );
            }
        }
    }
    Ok(())
}

/// Run a list of QEMU boot specifications concurrently using a bounded worker pool.
pub fn run_qemu_parallel(
    qemu_bin: &Path,
    qemu_img: Option<&Path>,
    fw: &FirmwarePair,
    out_qemu_dir: &Path,
    specs: &[BootRunSpec],
    jobs: usize,
) -> Result<Vec<BootRunOutcome>> {
    validate_parallel_specs(specs)?;
    if specs.is_empty() {
        return Ok(Vec::new());
    }
    if specs.len() == 1 {
        let s = &specs[0];
        let run_dir = out_qemu_dir.join(&s.tag);
        let res = run_qemu_boot(qemu_bin, qemu_img, fw, &s.boot_image, &run_dir, &s.boot);
        return Ok(vec![BootRunOutcome {
            tag: s.tag.clone(),
            boot: s.boot.clone(),
            boot_image: s.boot_image.clone(),
            run_dir,
            result: res,
        }]);
    }

    let worker_count = jobs.max(1).min(specs.len());
    let queue: Mutex<VecDeque<(usize, &BootRunSpec)>> =
        Mutex::new(specs.iter().enumerate().collect());
    let outcomes: Mutex<Vec<Option<BootRunOutcome>>> =
        Mutex::new((0..specs.len()).map(|_| None).collect());

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| loop {
                let next = {
                    let mut q = queue.lock().expect("job queue lock poisoned");
                    q.pop_front()
                };
                let Some((idx, spec)) = next else {
                    break;
                };
                let run_dir = out_qemu_dir.join(&spec.tag);
                let result = run_qemu_boot(
                    qemu_bin,
                    qemu_img,
                    fw,
                    &spec.boot_image,
                    &run_dir,
                    &spec.boot,
                );
                let outcome = BootRunOutcome {
                    tag: spec.tag.clone(),
                    boot: spec.boot.clone(),
                    boot_image: spec.boot_image.clone(),
                    run_dir,
                    result,
                };
                let mut out = outcomes.lock().expect("outcomes lock poisoned");
                out[idx] = Some(outcome);
            });
        }
    });

    Ok(outcomes
        .into_inner()
        .expect("outcomes lock poisoned")
        .into_iter()
        .map(|o| o.expect("worker missed a boot job"))
        .collect())
}
