//! Command-line argument parsing for `anathema-test`.

use crate::qemu::{BootConfig, BootMilestone, BootRunSpec};
use crate::snapshot::SnapshotMode;
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapshotCommand {
    CreateOverlay { base: PathBuf, out: PathBuf },
    List { image: PathBuf },
    Create { image: PathBuf, tag: String },
    Apply { image: PathBuf, tag: String },
    Delete { image: PathBuf, tag: String },
}

#[derive(Debug, PartialEq, Eq)]
pub struct Cli {
    pub cache_dir: Option<PathBuf>,
    pub out_dir: Option<PathBuf>,
    pub report_path: Option<PathBuf>,
    pub disk_img: Option<PathBuf>,
    pub qemu_path: Option<PathBuf>,
    pub qemu_img_path: Option<PathBuf>,
    pub ovmf_code: Option<PathBuf>,
    pub ovmf_vars: Option<PathBuf>,
    pub boot: BootConfig,
    pub cpus: Vec<String>,
    pub smps: Vec<u32>,
    pub machines: Vec<String>,
    pub repeat: u32,
    pub jobs: Option<usize>,
    pub skip_tests: bool,
    pub skip_kdk: bool,
    pub skip_boot: bool,
    pub hwinfo: bool,
    pub help: bool,
    pub snapshot_cmd: Option<SnapshotCommand>,
}

impl Default for Cli {
    fn default() -> Self {
        Self {
            cache_dir: None,
            out_dir: None,
            report_path: None,
            disk_img: None,
            qemu_path: None,
            qemu_img_path: None,
            ovmf_code: None,
            ovmf_vars: None,
            boot: BootConfig::default(),
            cpus: Vec::new(),
            smps: Vec::new(),
            machines: Vec::new(),
            repeat: 1,
            jobs: None,
            skip_tests: false,
            skip_kdk: false,
            skip_boot: false,
            hwinfo: false,
            help: false,
            snapshot_cmd: None,
        }
    }
}

pub const USAGE: &str = "\
usage: anathema-test [OPTIONS]
       anathema-test hwinfo
       anathema-test snapshot <SUBCOMMAND> [ARGS]

One-command runner that:
  1. builds the anathema-xboot UEFI loader
  2. downloads & unpacks pinned Apple KDKs, links xkc.bin, and builds esp.img
  3. runs all available Rust unit/integration test suites
  4. boots esp.img (or --disk IMAGE) in QEMU (single or parallel matrix) and reads serial + debug buffer
  5. writes a Markdown test report

options:
  --cache DIR            KDK cache directory (default: OS cache dir)
  --out DIR              artifact & log output directory (default: <target>/anathema-test)
  --report FILE          report Markdown output path (default: <out>/report.md)
  --disk FILE            boot a full GPT disk or qcow2 image instead of building/booting esp.img
  --root-disk FILE       attach a secondary root/payload disk alongside esp.img or --disk
  --qemu PATH            explicit path to qemu-system-x86_64(.exe)
  --qemu-img PATH        explicit path to qemu-img(.exe)
  --ovmf-code PATH       explicit OVMF/EDK2 code firmware image
  --ovmf-vars PATH       explicit OVMF/EDK2 vars firmware image
  --wait SECS            QEMU boot wait duration in seconds (default: 60)
  --cpu MODEL[,MODEL]    QEMU -cpu model(s), repeatable or comma-separated (default: Haswell)
  --smp N[,N]            QEMU -smp count(s), repeatable or comma-separated (default: 1)
  --machine TYPE[,TYPE]  QEMU -machine type(s), repeatable or comma-separated (default: q35)
  --accel ACCEL          QEMU -accel backend (default: tcg)
  --repeat N             repeat each matrix configuration N times in parallel (default: 1)
  -j, --jobs N           max concurrent QEMU instances (default: host CPU count)
  --snapshot-mode MODE   disk snapshot mode: transient (default), overlay, rw
  --overlay FILE         explicit qcow2 overlay path for primary disk (implies overlay mode)
  --root-overlay FILE    explicit qcow2 overlay path for --root-disk
  --save-snapshot NAME   save live VM+disk snapshot via QEMU savevm after boot/milestone
  --load-snapshot NAME   resume VM+disk snapshot via QEMU -loadvm
  --until MILESTONE      stop waiting early on milestone (xboot, kext-block, boot-services, kernel, waiting-root, userspace)
  --no-stop-on-panic     do not exit wait loop early when a kernel panic is printed
  --skip-tests           skip cargo test suites
  --skip-kdk             skip KDK download/link and ESP image build (implies --skip-boot unless --disk)
  --skip-boot            skip QEMU kernel boot attempt
  -h, --help             show this help

snapshot subcommands:
  snapshot create-overlay --base IMG --out OVERLAY.qcow2 [--qemu-img PATH]
  snapshot list IMG.qcow2 [--qemu-img PATH]
  snapshot create IMG.qcow2 NAME [--qemu-img PATH]
  snapshot apply IMG.qcow2 NAME [--qemu-img PATH]
  snapshot delete IMG.qcow2 NAME [--qemu-img PATH]";

fn parse_snapshot_subcommand(args: &[String]) -> Result<Cli> {
    let mut cli = Cli::default();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help") {
        cli.help = true;
        return Ok(cli);
    }
    let sub = args[0].as_str();
    let mut pos: Vec<String> = Vec::new();
    let mut base: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        let mut next = || -> Result<String> {
            i += 1;
            args.get(i).cloned().with_context(|| format!("{a} needs a value"))
        };
        match a {
            "-h" | "--help" => {
                cli.help = true;
                return Ok(cli);
            }
            "--qemu-img" => cli.qemu_img_path = Some(PathBuf::from(next()?)),
            "--base" => base = Some(PathBuf::from(next()?)),
            "--out" => out = Some(PathBuf::from(next()?)),
            other if other.starts_with('-') => {
                bail!("unknown snapshot option `{other}` (pass --help for usage)")
            }
            other => pos.push(other.to_string()),
        }
        i += 1;
    }

    cli.snapshot_cmd = Some(match sub {
        "create-overlay" => SnapshotCommand::CreateOverlay {
            base: base.context("snapshot create-overlay requires --base IMG")?,
            out: out.context("snapshot create-overlay requires --out OVERLAY.qcow2")?,
        },
        "list" => {
            if pos.len() != 1 {
                bail!("usage: anathema-test snapshot list IMG.qcow2");
            }
            SnapshotCommand::List {
                image: PathBuf::from(&pos[0]),
            }
        }
        "create" => {
            if pos.len() != 2 {
                bail!("usage: anathema-test snapshot create IMG.qcow2 NAME");
            }
            SnapshotCommand::Create {
                image: PathBuf::from(&pos[0]),
                tag: pos[1].clone(),
            }
        }
        "apply" => {
            if pos.len() != 2 {
                bail!("usage: anathema-test snapshot apply IMG.qcow2 NAME");
            }
            SnapshotCommand::Apply {
                image: PathBuf::from(&pos[0]),
                tag: pos[1].clone(),
            }
        }
        "delete" => {
            if pos.len() != 2 {
                bail!("usage: anathema-test snapshot delete IMG.qcow2 NAME");
            }
            SnapshotCommand::Delete {
                image: PathBuf::from(&pos[0]),
                tag: pos[1].clone(),
            }
        }
        other => bail!("unknown snapshot subcommand `{other}` (pass --help for usage)"),
    });
    Ok(cli)
}

fn push_split(dst: &mut Vec<String>, val: &str) {
    for part in val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        dst.push(part.to_string());
    }
}

pub fn parse_args(args: &[String]) -> Result<Cli> {
    if args.first().map(String::as_str) == Some("hwinfo") {
        if args.get(1).is_some_and(|a| matches!(a.as_str(), "-h" | "--help")) {
            return Ok(Cli { help: true, ..Cli::default() });
        }
        if args.len() > 1 {
            bail!("`anathema-test hwinfo` takes no extra arguments");
        }
        return Ok(Cli { hwinfo: true, ..Cli::default() });
    }
    if args.first().map(String::as_str) == Some("snapshot") {
        return parse_snapshot_subcommand(&args[1..]);
    }
    let mut cli = Cli::default();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let mut next = || -> Result<String> {
            i += 1;
            args.get(i).cloned().with_context(|| format!("{a} needs a value"))
        };
        match a {
            "-h" | "--help" => cli.help = true,
            "--cache" => cli.cache_dir = Some(PathBuf::from(next()?)),
            "--out" => cli.out_dir = Some(PathBuf::from(next()?)),
            "--report" => cli.report_path = Some(PathBuf::from(next()?)),
            "--disk" => cli.disk_img = Some(PathBuf::from(next()?)),
            "--root-disk" => cli.boot.root_disk = Some(PathBuf::from(next()?)),
            "--qemu" => cli.qemu_path = Some(PathBuf::from(next()?)),
            "--qemu-img" => cli.qemu_img_path = Some(PathBuf::from(next()?)),
            "--ovmf-code" => cli.ovmf_code = Some(PathBuf::from(next()?)),
            "--ovmf-vars" => cli.ovmf_vars = Some(PathBuf::from(next()?)),
            "--wait" => cli.boot.wait_secs = next()?.parse().context("--wait must be seconds")?,
            "--cpu" => push_split(&mut cli.cpus, &next()?),
            "--smp" => {
                let raw = next()?;
                for part in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    let n: u32 = part.parse().context("--smp must be an integer")?;
                    if n == 0 {
                        bail!("--smp must be >= 1");
                    }
                    cli.smps.push(n);
                }
            }
            "--machine" => push_split(&mut cli.machines, &next()?),
            "--accel" => cli.boot.accel = next()?,
            "--repeat" => {
                let n: u32 = next()?.parse().context("--repeat must be an integer")?;
                if n == 0 {
                    bail!("--repeat must be >= 1");
                }
                cli.repeat = n;
            }
            "-j" | "--jobs" => {
                let n: usize = next()?.parse().context("--jobs must be an integer")?;
                if n == 0 {
                    bail!("--jobs must be >= 1");
                }
                cli.jobs = Some(n);
            }
            "--snapshot-mode" => {
                cli.boot.snapshot_mode = SnapshotMode::parse(&next()?)?;
            }
            "--overlay" => {
                cli.boot.overlay_path = Some(PathBuf::from(next()?));
                if cli.boot.snapshot_mode == SnapshotMode::Transient {
                    cli.boot.snapshot_mode = SnapshotMode::Overlay;
                }
            }
            "--root-overlay" => {
                cli.boot.root_overlay_path = Some(PathBuf::from(next()?));
                if cli.boot.snapshot_mode == SnapshotMode::Transient {
                    cli.boot.snapshot_mode = SnapshotMode::Overlay;
                }
            }
            "--save-snapshot" => cli.boot.save_snapshot = Some(next()?),
            "--load-snapshot" => cli.boot.load_snapshot = Some(next()?),
            "--until" => cli.boot.until_milestone = Some(BootMilestone::parse(&next()?)?),
            "--no-stop-on-panic" => cli.boot.stop_on_panic = false,
            "--skip-tests" => cli.skip_tests = true,
            "--skip-kdk" => cli.skip_kdk = true,
            "--skip-boot" => cli.skip_boot = true,
            other => bail!("unknown argument `{other}` (pass --help for usage)"),
        }
        i += 1;
    }
    if let Some(first) = cli.cpus.first() {
        cli.boot.cpu = first.clone();
    }
    if let Some(&first) = cli.smps.first() {
        cli.boot.smp = first;
    }
    if let Some(first) = cli.machines.first() {
        cli.boot.machine = first.clone();
    }
    Ok(cli)
}

fn sanitize_tag(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

/// Expand matrix options (`--cpu`, `--smp`, `--machine`, `--repeat`) into concrete `BootRunSpec` entries.
pub fn expand_boot_specs(cli: &Cli, boot_image: &Path) -> Vec<BootRunSpec> {
    let cpus = if cli.cpus.is_empty() {
        vec![cli.boot.cpu.clone()]
    } else {
        cli.cpus.clone()
    };
    let smps = if cli.smps.is_empty() {
        vec![cli.boot.smp]
    } else {
        cli.smps.clone()
    };
    let machines = if cli.machines.is_empty() {
        vec![cli.boot.machine.clone()]
    } else {
        cli.machines.clone()
    };
    let repeat = cli.repeat.max(1);
    let total = cpus.len() * smps.len() * machines.len() * repeat as usize;

    let mut specs = Vec::with_capacity(total);
    for machine in &machines {
        for cpu in &cpus {
            for &smp in &smps {
                for rep in 1..=repeat {
                    let mut cfg = cli.boot.clone();
                    cfg.machine = machine.clone();
                    cfg.cpu = cpu.clone();
                    cfg.smp = smp;
                    let tag = if total == 1 {
                        "run".to_string()
                    } else if repeat > 1 {
                        format!(
                            "{}-{}-smp{}-r{}",
                            sanitize_tag(machine),
                            sanitize_tag(cpu),
                            smp,
                            rep
                        )
                    } else {
                        format!(
                            "{}-{}-smp{}",
                            sanitize_tag(machine),
                            sanitize_tag(cpu),
                            smp
                        )
                    };
                    specs.push(BootRunSpec {
                        tag,
                        boot_image: boot_image.to_path_buf(),
                        boot: cfg,
                    });
                }
            }
        }
    }
    specs
}
