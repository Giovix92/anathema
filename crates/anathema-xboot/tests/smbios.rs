use anathema_xboot::smbios::*;

fn structure(ty: u8, formatted: &[u8], strings: &[&str]) -> Vec<u8> {
    let mut s = vec![ty, (4 + formatted.len()) as u8, 0x00, 0x00];
    s.extend_from_slice(formatted);
    for t in strings {
        s.extend_from_slice(t.as_bytes());
        s.push(0);
    }
    if strings.is_empty() {
        s.push(0);
    }
    s.push(0);
    s
}

// strings of the structure starting at `off`: (strings, offset just past it)
fn strings_at(t: &[u8], off: usize) -> (Vec<String>, usize) {
    let mut p = off + t[off + 1] as usize;
    let mut v = Vec::new();
    loop {
        let n = t[p..].iter().position(|&b| b == 0).unwrap();
        if n == 0 {
            p += if v.is_empty() { 2 } else { 1 };
            return (v, p);
        }
        v.push(String::from_utf8(t[p..p + n].to_vec()).unwrap());
        p += n + 1;
    }
}

fn firmware_table() -> Vec<u8> {
    let mut t = Vec::new();
    t.extend(structure(0, &[1, 2, 0, 0xe0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0], &["AMI", "FA507NU.316", "01/01/2024"]));
    // type 1: manufacturer 1, product 2, version 3, serial 4, then uuid, wake, sku 5, family 6
    let mut f1 = vec![1, 2, 3, 4];
    f1.extend([0x11u8; 16]);
    f1.extend([6, 5, 6]);
    t.extend(structure(1, &f1, &["ASUSTeK COMPUTER INC.", "ASUS TUF Gaming A15 FA507NU_FA507NU", "1.0", "R4NRCX00W028146", "FA507NU", "TUF"]));
    t.extend(structure(2, &[1, 2, 3, 4, 5, 0, 6, 0, 0, 0, 0], &["ASUSTeK COMPUTER INC.", "FA507NU", "1.0", "R4NR", "ATN", "Board"]));
    t.extend(structure(32, &[0, 0, 0, 0, 0, 0, 0], &[]));
    t.extend(structure(127, &[], &[]));
    t
}

fn mac() -> Identity {
    parse_identity(b"Mac-E1008331FDC96864 MacBookPro16,1\r\n").unwrap()
}

#[test]
fn identity_file_takes_a_board_id_and_an_optional_model() {
    assert_eq!(
        mac(),
        Identity { board_id: b"Mac-E1008331FDC96864".to_vec(), model: Some(b"MacBookPro16,1".to_vec()) }
    );
    let only = parse_identity(b"  Mac-E1008331FDC96864\n").unwrap();
    assert_eq!(only.board_id, b"Mac-E1008331FDC96864");
    assert_eq!(only.model, None);
    assert!(parse_identity(b"").is_none());
    assert!(parse_identity(b"a b c").is_none());
    assert!(parse_identity(b"Mac-\x01").is_none());
}

#[test]
fn products_are_renamed_and_the_rest_is_kept() {
    let fw = firmware_table();
    let t = rewrite_table(&fw, &mac()).unwrap();
    assert_eq!(t.count, 5);
    assert_eq!(t.renamed, (true, true));

    let (s0, o1) = strings_at(&t.bytes, 0);
    assert_eq!(s0, ["AMI", "FA507NU.316", "01/01/2024"]);
    assert_eq!(&t.bytes[..o1], &fw[..o1]);

    let (s1, o2) = strings_at(&t.bytes, o1);
    assert_eq!(t.bytes[o1], 1);
    assert_eq!(t.bytes[o1 + 5] as usize, s1.len());
    assert_eq!(s1.last().unwrap(), "MacBookPro16,1");
    assert_eq!(t.bytes[o1 + 4], 1, "manufacturer index unchanged");
    assert_eq!(s1[t.bytes[o1 + 7] as usize - 1], "R4NRCX00W028146", "serial index unchanged");

    let (s2, o3) = strings_at(&t.bytes, o2);
    assert_eq!(t.bytes[o2], 2);
    assert_eq!(s2[t.bytes[o2 + 5] as usize - 1], "Mac-E1008331FDC96864");

    let (s3, o4) = strings_at(&t.bytes, o3);
    assert!(s3.is_empty());
    assert_eq!(t.bytes[o4], 127);
    assert_eq!(t.bytes.len(), o4 + 6);
    assert_eq!(t.max_struct as usize, o2 - o1);
}

#[test]
fn without_a_model_type_1_is_untouched() {
    let fw = firmware_table();
    let id = parse_identity(b"Mac-E1008331FDC96864").unwrap();
    let t = rewrite_table(&fw, &id).unwrap();
    assert_eq!(t.renamed, (false, true));
    let (_, o1) = strings_at(&fw, 0);
    let (_, o2) = strings_at(&fw, o1);
    assert_eq!(&t.bytes[o1..o2], &fw[o1..o2]);
}

#[test]
fn stops_at_the_end_structure_and_rejects_garbage() {
    let mut fw = firmware_table();
    fw.extend_from_slice(&[0xaa; 64]);
    let t = rewrite_table(&fw, &mac()).unwrap();
    assert_eq!(t.count, 5);
    assert!(rewrite_table(&[1, 2, 0, 0], &mac()).is_none());
    assert!(rewrite_table(&[1, 0x40, 0, 0, 0, 0], &mac()).is_none());
}

fn sum(b: &[u8]) -> u8 {
    b.iter().fold(0u8, |a, &x| a.wrapping_add(x))
}

#[test]
fn entry_points_describe_the_copy() {
    let fw = firmware_table();
    let t = rewrite_table(&fw, &mac()).unwrap();

    let mut e2 = vec![0u8; 0x1f];
    e2[..4].copy_from_slice(b"_SM_");
    e2[5] = 0x1f;
    e2[6] = 3;
    e2[7] = 3;
    e2[0x10..0x15].copy_from_slice(b"_DMI_");
    e2[0x16..0x18].copy_from_slice(&(fw.len() as u16).to_le_bytes());
    e2[0x18..0x1c].copy_from_slice(&0x7654_3000u32.to_le_bytes());
    assert_eq!(eps2_table(&e2), Some((0x7654_3000, fw.len())));
    let n2 = eps2_for(&e2, &t, 0x1234_5000).unwrap();
    assert_eq!(eps2_table(&n2), Some((0x1234_5000, t.bytes.len())));
    assert_eq!(u16::from_le_bytes([n2[0x1c], n2[0x1d]]), t.count);
    assert_eq!(u16::from_le_bytes([n2[8], n2[9]]), t.max_struct);
    assert_eq!(sum(&n2), 0);
    assert_eq!(sum(&n2[0x10..0x1f]), 0);
    assert!(eps2_for(&e2, &t, 0x1_0000_0000).is_none(), "2.x tables must sit below 4 GB");

    let mut e3 = vec![0u8; 0x18];
    e3[..5].copy_from_slice(b"_SM3_");
    e3[6] = 0x18;
    e3[7] = 3;
    e3[0x0c..0x10].copy_from_slice(&(fw.len() as u32).to_le_bytes());
    e3[0x10..0x18].copy_from_slice(&0x7654_3000u64.to_le_bytes());
    assert_eq!(eps3_table(&e3), Some((0x7654_3000, fw.len())));
    let n3 = eps3_for(&e3, &t, 0x1234_5000).unwrap();
    assert_eq!(eps3_table(&n3), Some((0x1234_5000, t.bytes.len())));
    assert_eq!(sum(&n3), 0);

    assert!(eps2_table(&e3).is_none());
    assert!(eps3_table(&e2).is_none());
}
