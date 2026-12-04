use alloc::format;
use alloc::vec::Vec;

/// Serializes one Apple DeviceTree node (properties + child nodes).
pub fn node(props: &[(&str, &[u8])], children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(props.len() as u32).to_le_bytes());
    out.extend_from_slice(&(children.len() as u32).to_le_bytes());
    for (name, value) in props {
        let mut n = [0u8; 32];
        let nb = name.as_bytes();
        let copy = nb.len().min(32);
        n[..copy].copy_from_slice(&nb[..copy]);
        out.extend_from_slice(&n);
        out.extend_from_slice(&(value.len() as u32).to_le_bytes());
        out.extend_from_slice(value);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    for c in children {
        out.extend_from_slice(c);
    }
    out
}

/// Formats a 16-byte UEFI GUID into its canonical null-terminated ASCII string.
pub fn format_guid(g: &[u8; 16]) -> Vec<u8> {
    let d1 = u32::from_le_bytes([g[0], g[1], g[2], g[3]]);
    let d2 = u16::from_le_bytes([g[4], g[5]]);
    let d3 = u16::from_le_bytes([g[6], g[7]]);
    let mut name = format!(
        "{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        d1, d2, d3, g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15]
    )
    .into_bytes();
    name.push(0);
    name
}

/// EFI device-properties blob (the format Apple firmware and OpenCore pass in /efi/device-properties) that marks
/// the PCI display at PciRoot(0x0)/Pci(0x1,0x0), QEMU's -vga std slot, as the boot display. Without
/// AAPL,boot-display IONDRVFramebuffer does not treat the device as the console and no framebuffer comes up.
pub fn boot_display_device_properties() -> Vec<u8> {
    let mut dp = Vec::new();
    dp.extend_from_slice(&[0x02, 0x01, 12, 0]);
    dp.extend_from_slice(&0x0a03_41d0u32.to_le_bytes());
    dp.extend_from_slice(&0u32.to_le_bytes());
    dp.extend_from_slice(&[0x01, 0x01, 6, 0, 0x00, 0x01]);
    dp.extend_from_slice(&[0x7f, 0xff, 4, 0]);
    let mut prop = Vec::new();
    let name: Vec<u8> = "AAPL,boot-display\0".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    prop.extend_from_slice(&((name.len() + 4) as u32).to_le_bytes());
    prop.extend_from_slice(&name);
    prop.extend_from_slice(&8u32.to_le_bytes());
    prop.extend_from_slice(&1u32.to_le_bytes());
    let mut nodeb = Vec::new();
    nodeb.extend_from_slice(&((8 + dp.len() + prop.len()) as u32).to_le_bytes());
    nodeb.extend_from_slice(&1u32.to_le_bytes());
    nodeb.extend_from_slice(&dp);
    nodeb.extend_from_slice(&prop);
    let mut out = Vec::new();
    out.extend_from_slice(&((12 + nodeb.len()) as u32).to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&nodeb);
    out
}

/// The `board-id` value for a board ID string: printable ASCII, at most 64 bytes, NUL-terminated as Apple's
/// boot.efi publishes it. Surrounding whitespace is dropped; anything else gives None.
pub fn board_id_value(s: &[u8]) -> Option<Vec<u8>> {
    let start = s.iter().position(|b| !b.is_ascii_whitespace())?;
    let end = s.iter().rposition(|b| !b.is_ascii_whitespace())? + 1;
    let id = &s[start..end];
    if id.len() > 64 || !id.iter().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let mut v = id.to_vec();
    v.push(0);
    Some(v)
}

/// Returns the `boot-uuid=` boot argument if it holds a well formed UUID.
pub fn boot_uuid_arg(args: &str) -> Option<&str> {
    args.split_whitespace()
        .find_map(|a| a.strip_prefix("boot-uuid="))
        .filter(|u| {
            u.len() == 36
                && u.bytes().enumerate().all(|(i, c)| match i {
                    8 | 13 | 18 | 23 => c == b'-',
                    _ => c.is_ascii_hexdigit(),
                })
        })
}

/// Builds the minimal x86-64 macOS DeviceTree from seed, system ID, and EFI configuration tables.
/// `board_id` (from `board_id_value`) goes on the root node, where the macOS installer looks for a supported
/// board ID ("cannot be installed on this computer" without one, outside a VM).
/// `boot_uuid` becomes `/chosen/boot-uuid`, which the kernel serves as `kern.bootuuid`.
pub fn build_device_tree(
    random_seed: &[u8; 64],
    sysid: &[u8; 16],
    cfg_tables: &[([u8; 16], u64)],
    board_id: Option<&[u8]>,
    boot_uuid: Option<&str>,
) -> Vec<u8> {
    let memory_map = node(&[("name", b"memory-map\0")], &[]);
    let uuid_z = boot_uuid.map(|u| format!("{u}\0"));
    let mut chosen_props: Vec<(&str, &[u8])> =
        alloc::vec![("name", b"chosen\0"), ("random-seed", random_seed)];
    if let Some(u) = &uuid_z {
        chosen_props.push(("boot-uuid", u.as_bytes()));
    }
    let chosen = node(&chosen_props, &[memory_map]);
    let fsb = 100_000_000u64.to_le_bytes();
    let platform = node(
        &[
            ("name", b"platform\0"),
            ("FSBFrequency", &fsb),
            ("system-id", sysid),
        ],
        &[],
    );
    let mut cfg_nodes: Vec<Vec<u8>> = Vec::with_capacity(cfg_tables.len());
    for (g, addr) in cfg_tables {
        let name = format_guid(g);
        let tb = addr.to_le_bytes();
        cfg_nodes.push(node(&[("name", &name), ("guid", g), ("table", &tb)], &[]));
    }
    let cfg_table = node(&[("name", b"configuration-table\0")], &cfg_nodes);
    let devprops = boot_display_device_properties();
    let efi = node(&[("name", b"efi\0"), ("device-properties", &devprops)], &[platform, cfg_table]);
    let options = node(&[("name", b"options\0"), ("platform-uuid", sysid)], &[]);
    let mut root: Vec<(&str, &[u8])> = Vec::with_capacity(4);
    root.push(("name", b"device-tree\0"));
    root.push(("compatible", b"ACPI\0"));
    root.push(("model", b"Anathema1,1\0"));
    if let Some(b) = board_id {
        root.push(("board-id", b));
    }
    node(&root, &[chosen, efi, options])
}
