//! Disk image format detection, QCOW2 copy-on-write overlays, and `qemu-img` snapshot helpers.

use anyhow::{bail, Context, Result};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

const QCOW2_MAGIC: [u8; 4] = [0x51, 0x46, 0x49, 0xfb];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Raw,
    Qcow2,
}

impl ImageFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            ImageFormat::Raw => "raw",
            ImageFormat::Qcow2 => "qcow2",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SnapshotMode {
    /// QEMU `-drive ...,snapshot=on`: writes stay in an ephemeral QEMU temp overlay and are discarded on exit.
    #[default]
    Transient,
    /// Persistent `qcow2` copy-on-write overlay backed by the base image (created via `qemu-img`).
    Overlay,
    /// Direct read-write access (`snapshot=off`) to the provided image.
    ReadWrite,
}

impl SnapshotMode {
    pub fn as_str(self) -> &'static str {
        match self {
            SnapshotMode::Transient => "transient",
            SnapshotMode::Overlay => "overlay",
            SnapshotMode::ReadWrite => "rw",
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "transient" | "snap" | "ephemeral" => Ok(SnapshotMode::Transient),
            "overlay" | "cow" | "qcow2" => Ok(SnapshotMode::Overlay),
            "rw" | "read-write" | "readwrite" | "none" => Ok(SnapshotMode::ReadWrite),
            other => bail!("unknown snapshot mode `{other}` (expected: transient, overlay, rw)"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskSnapshotInfo {
    pub id: String,
    pub tag: String,
    pub vm_size: String,
    pub date: String,
    pub vm_clock: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedDrive {
    pub path: PathBuf,
    pub format: ImageFormat,
    pub qemu_snapshot_flag: bool,
}

/// Detect whether `path` is a `qcow2` or `raw` disk image by checking magic bytes, falling back to extension.
pub fn detect_image_format(path: &Path) -> ImageFormat {
    if let Ok(mut f) = std::fs::File::open(path) {
        let mut magic = [0u8; 4];
        if f.read_exact(&mut magic).is_ok() {
            return if magic == QCOW2_MAGIC {
                ImageFormat::Qcow2
            } else {
                ImageFormat::Raw
            };
        }
    }
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("qcow2"))
    {
        ImageFormat::Qcow2
    } else {
        ImageFormat::Raw
    }
}

fn clean_backing_path(path: &Path) -> PathBuf {
    let abs = std::fs::canonicalize(path)
        .or_else(|_| std::path::absolute(path))
        .unwrap_or_else(|_| path.to_path_buf());
    #[cfg(windows)]
    {
        let s = abs.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(stripped);
        }
    }
    abs
}

fn run_qemu_img(qemu_img: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new(qemu_img)
        .args(args)
        .output()
        .with_context(|| format!("spawning {} {}", qemu_img.display(), args.join(" ")))?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.status.success() {
        let detail = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        bail!(
            "qemu-img {} failed ({}): {}",
            args.join(" "),
            out.status,
            detail
        );
    }
    Ok(stdout)
}

/// Create a `qcow2` copy-on-write overlay at `overlay` backed by `backing`.
pub fn create_overlay(qemu_img: &Path, backing: &Path, overlay: &Path) -> Result<()> {
    if !backing.is_file() {
        bail!("backing image does not exist: {}", backing.display());
    }
    if let Some(parent) = overlay.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    if overlay.exists() {
        std::fs::remove_file(overlay).with_context(|| format!("removing stale overlay {}", overlay.display()))?;
    }
    let backing_abs = clean_backing_path(backing);
    let backing_fmt = detect_image_format(&backing_abs).as_str();
    let backing_str = backing_abs.to_string_lossy().into_owned();
    let overlay_str = overlay.to_string_lossy().into_owned();
    run_qemu_img(
        qemu_img,
        &["create", "-f", "qcow2", "-F", backing_fmt, "-b", &backing_str, &overlay_str],
    )?;
    Ok(())
}

/// Convert `src` (`raw` or `qcow2`) into a standalone `qcow2` file at `dst`.
pub fn convert_to_qcow2(qemu_img: &Path, src: &Path, dst: &Path) -> Result<()> {
    if !src.is_file() {
        bail!("source image does not exist: {}", src.display());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    let src_fmt = detect_image_format(src).as_str();
    let src_str = src.to_string_lossy().into_owned();
    let dst_str = dst.to_string_lossy().into_owned();
    run_qemu_img(qemu_img, &["convert", "-f", src_fmt, "-O", "qcow2", &src_str, &dst_str])?;
    Ok(())
}

/// Parse `qemu-img snapshot -l` output into structured snapshot records.
pub fn parse_snapshot_list(output: &str) -> Vec<DiskSnapshotInfo> {
    let mut out = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("Snapshot list:")
            || (trimmed.starts_with("ID") && trimmed.contains("TAG"))
        {
            continue;
        }
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        if tokens.len() < 6 {
            continue;
        }
        let Some(date_idx) = tokens.iter().position(|t| is_iso_date(t)) else {
            continue;
        };
        if date_idx < 3 || date_idx + 2 >= tokens.len() {
            continue;
        }
        out.push(DiskSnapshotInfo {
            id: tokens[0].to_string(),
            tag: tokens[1].to_string(),
            vm_size: tokens[2..date_idx].join(" "),
            date: format!("{} {}", tokens[date_idx], tokens[date_idx + 1]),
            vm_clock: tokens[date_idx + 2].to_string(),
        });
    }
    out
}

fn is_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit)
}

/// List internal snapshots stored inside a `qcow2` image.
pub fn list_snapshots(qemu_img: &Path, image: &Path) -> Result<Vec<DiskSnapshotInfo>> {
    let img_str = image.to_string_lossy().into_owned();
    let out = run_qemu_img(qemu_img, &["snapshot", "-l", &img_str])?;
    Ok(parse_snapshot_list(&out))
}

/// Create an internal disk snapshot `tag` inside `image`.
pub fn create_snapshot(qemu_img: &Path, image: &Path, tag: &str) -> Result<()> {
    let img_str = image.to_string_lossy().into_owned();
    run_qemu_img(qemu_img, &["snapshot", "-c", tag, &img_str])?;
    Ok(())
}

/// Apply (revert to) an internal disk snapshot `tag` inside `image`.
pub fn apply_snapshot(qemu_img: &Path, image: &Path, tag: &str) -> Result<()> {
    let img_str = image.to_string_lossy().into_owned();
    run_qemu_img(qemu_img, &["snapshot", "-a", tag, &img_str])?;
    Ok(())
}

/// Delete an internal disk snapshot `tag` from `image`.
pub fn delete_snapshot(qemu_img: &Path, image: &Path, tag: &str) -> Result<()> {
    let img_str = image.to_string_lossy().into_owned();
    run_qemu_img(qemu_img, &["snapshot", "-d", tag, &img_str])?;
    Ok(())
}

/// Prepare a drive for a QEMU run according to `mode`.
///
/// If `clone_for_loadvm` is true and `source` is `qcow2`, the file is copied into `run_dir` so
/// parallel runs can `-loadvm` independently without locking or mutating the shared image.
pub fn prepare_drive(
    source: &Path,
    role: &str,
    run_dir: &Path,
    mode: SnapshotMode,
    explicit_overlay: Option<&Path>,
    qemu_img: Option<&Path>,
    clone_for_loadvm: bool,
) -> Result<PreparedDrive> {
    let src_fmt = detect_image_format(source);
    if clone_for_loadvm {
        if src_fmt != ImageFormat::Qcow2 {
            bail!(
                "--load-snapshot requires a qcow2 image with saved VM state, but {} is raw",
                source.display()
            );
        }
        let copy_path = run_dir.join(format!("{role}.qcow2"));
        std::fs::copy(source, &copy_path)
            .with_context(|| format!("cloning {} to {}", source.display(), copy_path.display()))?;
        return Ok(PreparedDrive {
            path: copy_path,
            format: ImageFormat::Qcow2,
            qemu_snapshot_flag: false,
        });
    }

    match mode {
        SnapshotMode::Transient => Ok(PreparedDrive {
            path: source.to_path_buf(),
            format: src_fmt,
            qemu_snapshot_flag: true,
        }),
        SnapshotMode::ReadWrite => Ok(PreparedDrive {
            path: source.to_path_buf(),
            format: src_fmt,
            qemu_snapshot_flag: false,
        }),
        SnapshotMode::Overlay => {
            let qi = qemu_img.context(
                "snapshot mode `overlay` requires `qemu-img` (install QEMU or pass --qemu-img)",
            )?;
            let overlay_path = match explicit_overlay {
                Some(p) => {
                    if !p.exists() {
                        create_overlay(qi, source, p)?;
                    } else if detect_image_format(p) != ImageFormat::Qcow2 {
                        bail!("explicit overlay {} exists but is not qcow2", p.display());
                    }
                    p.to_path_buf()
                }
                None => {
                    let p = run_dir.join(format!("{role}_overlay.qcow2"));
                    create_overlay(qi, source, &p)?;
                    p
                }
            };
            Ok(PreparedDrive {
                path: overlay_path,
                format: ImageFormat::Qcow2,
                qemu_snapshot_flag: false,
            })
        }
    }
}
