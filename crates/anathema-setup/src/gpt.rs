//! Pure-Rust GPT disk image builder (ports `tools/images/mkdisk*.sh` without `sgdisk`/`dd`).

use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::Path;

pub const SECTOR: u64 = 512;
pub const ALIGN_SECTORS: u64 = 2048; // 1 MiB alignment
const ENTRY_SIZE: usize = 128;
const ENTRY_COUNT: usize = 128;
const TABLE_SECTORS: u64 = (ENTRY_SIZE * ENTRY_COUNT) as u64 / SECTOR; // 32

pub const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> [u8; 16] {
    let a = a.to_le_bytes();
    let b = b.to_le_bytes();
    let c = c.to_le_bytes();
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]
}

pub const ESP_GUID: [u8; 16] =
    guid(0xC12A7328, 0xF81F, 0x11D2, [0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9, 0x3B]);
pub const APPLE_HFS_GUID: [u8; 16] =
    guid(0x48465300, 0x0000, 0x11AA, [0xAA, 0x11, 0x00, 0x30, 0x65, 0x43, 0xEC, 0xAC]);
pub const APPLE_APFS_GUID: [u8; 16] =
    guid(0x7C3457EF, 0x0000, 0x11AA, [0xAA, 0x11, 0x00, 0x30, 0x65, 0x43, 0xEC, 0xAC]);

pub enum PartitionData<'a> {
    Bytes(&'a [u8]),
    File(&'a Path),
}

pub struct PartitionSpec<'a> {
    pub name: &'a str,
    pub type_guid: [u8; 16],
    pub data: PartitionData<'a>,
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn deterministic_guid(seed: u64) -> [u8; 16] {
    let mut g = [0u8; 16];
    let mut x = seed ^ 0x9E37_79B9_7F4A_7C15;
    for chunk in g.chunks_exact_mut(8) {
        x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9).wrapping_add(0x94D0_49BB_1331_11EB);
        x ^= x >> 30;
        chunk.copy_from_slice(&x.to_le_bytes());
    }
    // RFC 4122 version 4 / variant 1 bits
    g[6] = (g[6] & 0x0F) | 0x40;
    g[8] = (g[8] & 0x3F) | 0x80;
    g
}

fn align_up(val: u64, align: u64) -> u64 {
    val.div_ceil(align) * align
}

fn partition_byte_len(data: &PartitionData<'_>) -> Result<u64, String> {
    match data {
        PartitionData::Bytes(b) => Ok(b.len() as u64),
        PartitionData::File(p) => std::fs::metadata(p)
            .map(|m| m.len())
            .map_err(|e| format!("cannot stat {}: {e}", p.display())),
    }
}

/// Write a full GPT disk image (protective MBR, primary/backup GPT, and 1 MiB-aligned partitions).
pub fn write_gpt_image<W: Write + Seek>(
    out: &mut W,
    partitions: &[PartitionSpec<'_>],
) -> Result<(), String> {
    if partitions.is_empty() {
        return Err("at least one partition is required".into());
    }
    if partitions.len() > ENTRY_COUNT {
        return Err(format!("too many partitions (max {ENTRY_COUNT})"));
    }

    let mut cur_lba = ALIGN_SECTORS;
    let mut layout = Vec::with_capacity(partitions.len());
    for (idx, p) in partitions.iter().enumerate() {
        let byte_len = partition_byte_len(&p.data)?;
        if byte_len == 0 {
            return Err(format!("partition `{}` cannot be empty", p.name));
        }
        let sectors = byte_len.div_ceil(SECTOR);
        let start_lba = cur_lba;
        let end_lba = start_lba + sectors - 1;
        cur_lba = align_up(end_lba + 1, ALIGN_SECTORS);
        layout.push((start_lba, end_lba, byte_len, deterministic_guid((idx as u64) + 1)));
    }

    let last_usable_lba = cur_lba - 1;
    let backup_table_lba = last_usable_lba + 1;
    let last_lba = backup_table_lba + TABLE_SECTORS;
    let total_sectors = last_lba + 1;

    // Pre-size output
    out.seek(SeekFrom::Start(total_sectors * SECTOR - 1))
        .and_then(|_| out.write_all(&[0]))
        .map_err(|e| format!("failed to size GPT image: {e}"))?;

    // LBA 0: Protective MBR
    let mut mbr = [0u8; 512];
    mbr[446 + 4] = 0xEE; // GPT protective partition type
    mbr[446 + 8..446 + 12].copy_from_slice(&1u32.to_le_bytes());
    let mbr_sectors = (total_sectors - 1).min(u32::MAX as u64) as u32;
    mbr[446 + 12..446 + 16].copy_from_slice(&mbr_sectors.to_le_bytes());
    mbr[510] = 0x55;
    mbr[511] = 0xAA;
    out.seek(SeekFrom::Start(0))
        .and_then(|_| out.write_all(&mbr))
        .map_err(|e| format!("writing protective MBR: {e}"))?;

    // Partition entries table
    let mut entries = vec![0u8; ENTRY_SIZE * ENTRY_COUNT];
    for (i, p) in partitions.iter().enumerate() {
        let (start_lba, end_lba, _, part_guid) = layout[i];
        let e = &mut entries[i * ENTRY_SIZE..(i + 1) * ENTRY_SIZE];
        e[0..16].copy_from_slice(&p.type_guid);
        e[16..32].copy_from_slice(&part_guid);
        e[32..40].copy_from_slice(&start_lba.to_le_bytes());
        e[40..48].copy_from_slice(&end_lba.to_le_bytes());
        for (j, code_unit) in p.name.encode_utf16().take(36).enumerate() {
            e[56 + j * 2..56 + j * 2 + 2].copy_from_slice(&code_unit.to_le_bytes());
        }
    }
    let entries_crc = crc32(&entries);
    let disk_guid = deterministic_guid(0xA4A7_3EA0);

    let make_header = |my_lba: u64, alt_lba: u64, part_lba: u64| -> [u8; 512] {
        let mut h = [0u8; 512];
        h[0..8].copy_from_slice(b"EFI PART");
        h[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes());
        h[12..16].copy_from_slice(&92u32.to_le_bytes());
        h[24..32].copy_from_slice(&my_lba.to_le_bytes());
        h[32..40].copy_from_slice(&alt_lba.to_le_bytes());
        h[40..48].copy_from_slice(&(2 + TABLE_SECTORS).to_le_bytes()); // first_usable_lba = 34
        h[48..56].copy_from_slice(&last_usable_lba.to_le_bytes());
        h[56..72].copy_from_slice(&disk_guid);
        h[72..80].copy_from_slice(&part_lba.to_le_bytes());
        h[80..84].copy_from_slice(&(ENTRY_COUNT as u32).to_le_bytes());
        h[84..88].copy_from_slice(&(ENTRY_SIZE as u32).to_le_bytes());
        h[88..92].copy_from_slice(&entries_crc.to_le_bytes());
        let h_crc = crc32(&h[0..92]);
        h[16..20].copy_from_slice(&h_crc.to_le_bytes());
        h
    };

    // Primary header (LBA 1) + primary table (LBA 2..34)
    let primary_hdr = make_header(1, last_lba, 2);
    out.seek(SeekFrom::Start(SECTOR))
        .and_then(|_| out.write_all(&primary_hdr))
        .and_then(|_| out.write_all(&entries))
        .map_err(|e| format!("writing primary GPT: {e}"))?;

    // Partition payloads
    for (i, p) in partitions.iter().enumerate() {
        let (start_lba, _, _, _) = layout[i];
        out.seek(SeekFrom::Start(start_lba * SECTOR))
            .map_err(|e| format!("seeking partition `{}`: {e}", p.name))?;
        match p.data {
            PartitionData::Bytes(b) => out
                .write_all(b)
                .map_err(|e| format!("writing partition `{}`: {e}", p.name))?,
            PartitionData::File(path) => {
                let mut f = File::open(path)
                    .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
                io::copy(&mut f, out)
                    .map_err(|e| format!("copying {}: {e}", path.display()))?;
            }
        }
    }

    // Backup table + backup header (last_lba)
    let backup_hdr = make_header(last_lba, 1, backup_table_lba);
    out.seek(SeekFrom::Start(backup_table_lba * SECTOR))
        .and_then(|_| out.write_all(&entries))
        .and_then(|_| out.write_all(&backup_hdr))
        .map_err(|e| format!("writing backup GPT: {e}"))?;

    Ok(())
}

/// Convenience wrapper for building an in-memory GPT disk image.
pub fn build_gpt_image(partitions: &[PartitionSpec<'_>]) -> Result<Vec<u8>, String> {
    let mut cur = io::Cursor::new(Vec::new());
    write_gpt_image(&mut cur, partitions)?;
    Ok(cur.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_u32(buf: &[u8], off: usize) -> u32 {
        u32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
    }

    fn read_u64(buf: &[u8], off: usize) -> u64 {
        u64::from_le_bytes(buf[off..off + 8].try_into().unwrap())
    }

    #[test]
    fn gpt_image_has_valid_mbr_headers_and_aligned_partitions() {
        let esp = vec![0xAAu8; 4096];
        let payload = vec![0xBBu8; 1024];
        let apfs = vec![0xCCu8; 2048];
        let img = build_gpt_image(&[
            PartitionSpec { name: "ESP", type_guid: ESP_GUID, data: PartitionData::Bytes(&esp) },
            PartitionSpec {
                name: "anathema-payload",
                type_guid: APPLE_HFS_GUID,
                data: PartitionData::Bytes(&payload),
            },
            PartitionSpec {
                name: "anathema-apfs",
                type_guid: APPLE_APFS_GUID,
                data: PartitionData::Bytes(&apfs),
            },
        ])
        .unwrap();

        // Protective MBR at LBA 0
        assert_eq!(img[446 + 4], 0xEE);
        assert_eq!(img[510], 0x55);
        assert_eq!(img[511], 0xAA);

        // Primary GPT header at LBA 1
        let hdr = &img[512..1024];
        assert_eq!(&hdr[0..8], b"EFI PART");
        assert_eq!(read_u64(hdr, 24), 1);
        let alt_lba = read_u64(hdr, 32);
        assert_eq!((alt_lba + 1) * SECTOR, img.len() as u64);

        // Header CRC32 check
        let mut hdr_copy = hdr[0..92].to_vec();
        let stored_hdr_crc = read_u32(&hdr_copy, 16);
        hdr_copy[16..20].fill(0);
        assert_eq!(crc32(&hdr_copy), stored_hdr_crc);

        // Partition entries CRC32 check
        let entries = &img[1024..1024 + ENTRY_SIZE * ENTRY_COUNT];
        assert_eq!(crc32(entries), read_u32(hdr, 88));

        // First partition starts at LBA 2048 and contains ESP bytes
        let p0_start = read_u64(entries, 32);
        assert_eq!(p0_start, 2048);
        assert_eq!(&img[2048 * 512..2048 * 512 + 4096], &esp[..]);

        // Second partition is 2048-sector aligned (LBA 4096)
        let p1_start = read_u64(&entries[ENTRY_SIZE..], 32);
        assert_eq!(p1_start, 4096);
        assert_eq!(&img[4096 * 512..4096 * 512 + 1024], &payload[..]);

        // Backup header at alt_lba
        let b_off = (alt_lba * SECTOR) as usize;
        let bhdr = &img[b_off..b_off + 512];
        assert_eq!(&bhdr[0..8], b"EFI PART");
        assert_eq!(read_u64(bhdr, 24), alt_lba);
        assert_eq!(read_u64(bhdr, 32), 1);
    }

    #[test]
    fn gpt_image_rejects_empty_list_or_empty_partition() {
        assert!(build_gpt_image(&[]).is_err());
        assert!(build_gpt_image(&[PartitionSpec {
            name: "ESP",
            type_guid: ESP_GUID,
            data: PartitionData::Bytes(&[]),
        }])
        .is_err());
    }
}
