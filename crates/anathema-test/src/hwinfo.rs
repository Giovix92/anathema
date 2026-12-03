//! Host hardware summary collector for `#hardware-support` reports.

use std::fmt::Write as _;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HardwareSummary {
    pub os: String,
    pub arch: String,
    pub cpu: Option<String>,
    pub logical_cpus: Option<usize>,
    pub memory_mib: Option<u64>,
    pub board: Option<String>,
    pub gpus: Vec<String>,
    pub storage: Vec<String>,
    pub usb: Vec<String>,
}

/// Collect a best-effort hardware summary from the current host.
pub fn collect() -> HardwareSummary {
    let mut info = HardwareSummary {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        logical_cpus: std::thread::available_parallelism().ok().map(|n| n.get()),
        ..Default::default()
    };

    #[cfg(target_os = "windows")]
    collect_windows(&mut info);

    #[cfg(target_os = "linux")]
    collect_linux(&mut info);

    #[cfg(target_os = "macos")]
    collect_macos(&mut info);

    info
}

/// Render a copy-pasteable Markdown summary for `#hardware-support`.
pub fn render_hardware_report(info: &HardwareSummary) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "### Hardware Report");
    let _ = writeln!(out, "- **Host:** `{}` (`{}`)", info.os, info.arch);
    let _ = writeln!(
        out,
        "- **CPU:** {}",
        info.cpu.as_deref().unwrap_or("unknown")
    );
    if let Some(cpus) = info.logical_cpus {
        let _ = writeln!(out, "- **Logical CPUs:** {cpus}");
    }
    if let Some(mib) = info.memory_mib {
        let gib = mib as f64 / 1024.0;
        let _ = writeln!(out, "- **Memory:** {gib:.1} GiB ({mib} MiB)");
    }
    let _ = writeln!(
        out,
        "- **Board:** {}",
        info.board.as_deref().unwrap_or("unknown")
    );
    write_list(&mut out, "GPU(s)", &info.gpus);
    write_list(&mut out, "Storage", &info.storage);
    write_list(&mut out, "USB controllers", &info.usb);
    out
}

fn write_list(out: &mut String, label: &str, items: &[String]) {
    if items.is_empty() {
        let _ = writeln!(out, "- **{label}:** unknown");
    } else if items.len() == 1 {
        let _ = writeln!(out, "- **{label}:** {}", items[0]);
    } else {
        let _ = writeln!(out, "- **{label}:**");
        for item in items {
            let _ = writeln!(out, "  - {item}");
        }
    }
}

/// Parse `KEY=VALUE` lines (used by platform probes).
pub fn parse_kv_lines(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let (k, v) = line.split_once('=')?;
            let k = k.trim();
            let v = v.trim();
            if k.is_empty() || v.is_empty() {
                None
            } else {
                Some((k.to_string(), v.to_string()))
            }
        })
        .collect()
}

fn run_stdout(bin: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(bin).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(target_os = "windows")]
fn collect_windows(info: &mut HardwareSummary) {
    let script = r#"
$cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1 -ExpandProperty Name)
if ($cpu) { "CPU=$cpu" }
$mem = (Get-CimInstance Win32_ComputerSystem | Select-Object -First 1 -ExpandProperty TotalPhysicalMemory)
if ($mem) { "MEM_BYTES=$mem" }
$bb = Get-CimInstance Win32_BaseBoard | Select-Object -First 1
if ($bb) { "BOARD=$($bb.Manufacturer) $($bb.Product)" }
Get-CimInstance Win32_VideoController | ForEach-Object { if ($_.Name) { "GPU=$($_.Name)" } }
Get-CimInstance Win32_DiskDrive | ForEach-Object { if ($_.Model) { "DISK=$($_.Model) ($($_.InterfaceType))" } }
Get-CimInstance Win32_USBController | ForEach-Object { if ($_.Name) { "USB=$($_.Name)" } }
"#;
    let Some(stdout) = run_stdout("powershell", &["-NoProfile", "-Command", script]) else {
        return;
    };
    for (k, v) in parse_kv_lines(&stdout) {
        match k.as_str() {
            "CPU" => info.cpu = Some(v),
            "MEM_BYTES" => {
                if let Ok(bytes) = v.parse::<u64>() {
                    info.memory_mib = Some(bytes / (1024 * 1024));
                }
            }
            "BOARD" => info.board = Some(v),
            "GPU" => info.gpus.push(v),
            "DISK" => info.storage.push(v),
            "USB" => info.usb.push(v),
            _ => {}
        }
    }
}

#[cfg(target_os = "linux")]
fn collect_linux(info: &mut HardwareSummary) {
    if let Ok(cpuinfo) = std::fs::read_to_string("/proc/cpuinfo") {
        for line in cpuinfo.lines() {
            if let Some(rest) = line.strip_prefix("model name") {
                if let Some((_, val)) = rest.split_once(':') {
                    info.cpu = Some(val.trim().to_string());
                    break;
                }
            }
        }
    }
    if let Ok(meminfo) = std::fs::read_to_string("/proc/meminfo") {
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                if let Some(kb) = rest.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                    info.memory_mib = Some(kb / 1024);
                    break;
                }
            }
        }
    }
    let vendor = std::fs::read_to_string("/sys/devices/virtual/dmi/id/board_vendor")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let name = std::fs::read_to_string("/sys/devices/virtual/dmi/id/board_name")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    info.board = match (vendor, name) {
        (Some(v), Some(n)) => Some(format!("{v} {n}")),
        (Some(v), None) => Some(v),
        (None, Some(n)) => Some(n),
        (None, None) => None,
    };

    if let Some(lspci) = run_stdout("lspci", &[]) {
        for line in lspci.lines() {
            if line.contains("VGA compatible controller") || line.contains("3D controller") {
                info.gpus.push(line.to_string());
            } else if line.contains("Non-Volatile memory controller") || line.contains("SATA controller") {
                info.storage.push(line.to_string());
            } else if line.contains("USB controller") {
                info.usb.push(line.to_string());
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn collect_macos(info: &mut HardwareSummary) {
    if let Some(cpu) = run_stdout("sysctl", &["-n", "machdep.cpu.brand_string"]) {
        let cpu = cpu.trim();
        if !cpu.is_empty() {
            info.cpu = Some(cpu.to_string());
        }
    }
    if let Some(mem) = run_stdout("sysctl", &["-n", "hw.memsize"]) {
        if let Ok(bytes) = mem.trim().parse::<u64>() {
            info.memory_mib = Some(bytes / (1024 * 1024));
        }
    }
    if let Some(model) = run_stdout("sysctl", &["-n", "hw.model"]) {
        let model = model.trim();
        if !model.is_empty() {
            info.board = Some(model.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_kv_lines_ignores_blank_and_malformed() {
        let input = "\nCPU=AMD Ryzen 5 5500\nbadline\nEMPTY=\n=noval\nGPU=NVIDIA RTX 3060\n";
        let pairs = parse_kv_lines(input);
        assert_eq!(
            pairs,
            vec![
                ("CPU".into(), "AMD Ryzen 5 5500".into()),
                ("GPU".into(), "NVIDIA RTX 3060".into()),
            ]
        );
    }

    #[test]
    fn render_hardware_report_formats_fields() {
        let summary = HardwareSummary {
            os: "windows".into(),
            arch: "x86_64".into(),
            cpu: Some("AMD Ryzen 5 5500".into()),
            logical_cpus: Some(12),
            memory_mib: Some(16384),
            board: Some("ASUSTeK B550M".into()),
            gpus: vec!["NVIDIA GeForce RTX 3060".into()],
            storage: vec!["WD Black SN770 (SCSI)".into()],
            usb: vec!["AMD USB 3.10 eXtensible Host Controller".into()],
        };
        let md = render_hardware_report(&summary);
        assert!(md.contains("### Hardware Report"));
        assert!(md.contains("- **Host:** `windows` (`x86_64`)"));
        assert!(md.contains("- **CPU:** AMD Ryzen 5 5500"));
        assert!(md.contains("- **Logical CPUs:** 12"));
        assert!(md.contains("- **Memory:** 16.0 GiB (16384 MiB)"));
        assert!(md.contains("- **Board:** ASUSTeK B550M"));
        assert!(md.contains("- **GPU(s):** NVIDIA GeForce RTX 3060"));
        assert!(md.contains("- **Storage:** WD Black SN770 (SCSI)"));
        assert!(md.contains("- **USB controllers:** AMD USB 3.10 eXtensible Host Controller"));
    }

    #[test]
    fn render_hardware_report_handles_missing_and_multiple() {
        let summary = HardwareSummary {
            os: "linux".into(),
            arch: "x86_64".into(),
            gpus: vec!["GPU A".into(), "GPU B".into()],
            ..Default::default()
        };
        let md = render_hardware_report(&summary);
        assert!(md.contains("- **CPU:** unknown"));
        assert!(md.contains("- **Board:** unknown"));
        assert!(md.contains("- **GPU(s):**\n  - GPU A\n  - GPU B\n"));
        assert!(md.contains("- **Storage:** unknown"));
    }
}
