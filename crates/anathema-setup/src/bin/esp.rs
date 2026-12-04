//! anathema-esp: writes the stick's EFI partition (and optionally a full GPT disk image)
//! for QEMU and for testing on macOS, Linux, or Windows.
//!
//! usage: anathema-esp --efi LOADER.efi --kernel xkernel --xkc xkc.bin --out esp.img [--size-mib 200]
//!        anathema-esp --efi LOADER.efi --cache DIR --out esp.img
//!        anathema-esp --efi LOADER.efi --kernel xkernel --xkc xkc.bin --gpt-out disk.img [--apfs apfs.raw] [--payload payload.img] [--helper helper.img]

use anathema_setup::fat32::{self, FileSpec};
use anathema_setup::gpt::{self, PartitionData, PartitionSpec};
use anathema_setup::kernel_files::{self, KernelFiles};
use std::fs::File;
use std::path::PathBuf;

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (mut efi, mut kernel, mut xkc, mut out, mut gpt_out, mut size_mib, mut cache) =
        (None, None, None, None, None, 200u64, None);
    let (mut helper, mut payload, mut apfs) = (None, None, None);
    let mut puts: Vec<(String, PathBuf)> = Vec::new();
    while let Some(a) = args.next() {
        let mut val = || args.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--efi" => efi = Some(PathBuf::from(val()?)),
            "--kernel" => kernel = Some(PathBuf::from(val()?)),
            "--xkc" => xkc = Some(PathBuf::from(val()?)),
            "--out" => out = Some(PathBuf::from(val()?)),
            "--gpt-out" => gpt_out = Some(PathBuf::from(val()?)),
            "--helper" => helper = Some(PathBuf::from(val()?)),
            "--payload" => payload = Some(PathBuf::from(val()?)),
            "--apfs" => apfs = Some(PathBuf::from(val()?)),
            "--cache" => cache = Some(PathBuf::from(val()?)),
            "--put" => {
                let v = val()?;
                let (name, file) = v.split_once('=').ok_or("--put takes NAME=FILE (NAME goes in anathema/)")?;
                puts.push((format!("anathema/{name}"), PathBuf::from(file)));
            }
            "--size-mib" => size_mib = val()?.parse().map_err(|e| format!("--size-mib: {e}"))?,
            _ => return Err(format!("unknown argument {a}; usage: anathema-esp --efi F (--kernel F --xkc F | --cache DIR) [--out esp.img] [--gpt-out disk.img] [--apfs F] [--payload F] [--helper F] [--put NAME=FILE]... [--size-mib 200]")),
        }
    }
    if out.is_none() && gpt_out.is_none() {
        return Err("at least one of --out or --gpt-out is required".into());
    }
    let read = |p: Option<PathBuf>, what: &str| -> Result<Vec<u8>, String> {
        let p = p.ok_or(format!("--{what} is required"))?;
        std::fs::read(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))
    };
    let efi = read(efi, "efi")?;
    let k = match cache {
        Some(cache) => {
            let mut last = std::time::Instant::now();
            kernel_files::prepare(
                &cache,
                u64::MAX,
                &mut |p, stage| {
                    if last.elapsed().as_secs() >= 2 {
                        eprintln!("{:5.1}% {stage}", p * 100.0);
                        last = std::time::Instant::now();
                    }
                },
                &mut |line| eprintln!("{line}"),
            )?
        }
        None => KernelFiles { xkernel: read(kernel, "kernel")?, xkc: read(xkc, "xkc")? },
    };
    let extra: Vec<(String, Vec<u8>)> = puts
        .into_iter()
        .map(|(name, p)| std::fs::read(&p).map(|d| (name, d)).map_err(|e| format!("cannot read {}: {e}", p.display())))
        .collect::<Result<_, _>>()?;
    let mut files: Vec<FileSpec> = kernel_files::esp_files(&efi, &k);
    files.extend(extra.iter().map(|(path, data)| FileSpec { path, data }));
    let sectors = (size_mib << 20) / fat32::SECTOR;
    let esp_img = fat32::image(&fat32::build(sectors, 0, "ANATHEMA", &files)?, sectors);

    if let Some(out) = out {
        std::fs::write(&out, &esp_img)
            .map_err(|e| format!("cannot write {}: {e}", out.display()))?;
        println!("{} ({size_mib} MiB)", out.display());
    }

    if let Some(gpt_out) = gpt_out {
        let mut parts = vec![PartitionSpec {
            name: "ESP",
            type_guid: gpt::ESP_GUID,
            data: PartitionData::Bytes(&esp_img),
        }];
        if let Some(ref p) = helper {
            parts.push(PartitionSpec {
                name: "anathema-helper",
                type_guid: gpt::APPLE_HFS_GUID,
                data: PartitionData::File(p),
            });
        }
        if let Some(ref p) = payload {
            parts.push(PartitionSpec {
                name: "anathema-payload",
                type_guid: gpt::APPLE_HFS_GUID,
                data: PartitionData::File(p),
            });
        }
        if let Some(ref p) = apfs {
            parts.push(PartitionSpec {
                name: "anathema-apfs",
                type_guid: gpt::APPLE_APFS_GUID,
                data: PartitionData::File(p),
            });
        }
        let mut f = File::create(&gpt_out)
            .map_err(|e| format!("cannot create {}: {e}", gpt_out.display()))?;
        gpt::write_gpt_image(&mut f, &parts)?;
        println!("{} (GPT, {} partitions)", gpt_out.display(), parts.len());
    }
    Ok(())
}
