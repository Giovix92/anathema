use anathema_xboot::macho::find_symbols;
use anathema_xboot::report::{checkpoint_site, checkpoint_tramp, reset_tramp, prologue_len, sanitize, tail_lines, HDR_COUNTS, HDR_RING, HDR_SEQ};

fn rel(b: &[u8], at: usize, base: u64) -> u64 {
    (base + at as u64 + 4).wrapping_add(i32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as i64 as u64)
}

#[test]
fn prologues_that_can_move_and_those_that_cannot() {
    // push rbp; mov rbp,rsp; push r15
    assert_eq!(prologue_len(&[0x55, 0x48, 0x89, 0xe5, 0x41, 0x57, 0x41, 0x56]), Some(6));
    // push rbp; mov rbp,rsp; sub rsp,0x10
    assert_eq!(prologue_len(&[0x55, 0x48, 0x89, 0xe5, 0x48, 0x83, 0xec, 0x10]), Some(8));
    // push rbp; mov rbp,rsp; call rel32
    assert_eq!(prologue_len(&[0x55, 0x48, 0x89, 0xe5, 0xe8, 1, 2, 3, 4]), Some(9));
    // push rbp; mov rbp,rsp; cmp byte [rip+x],0 (rip-relative: refused)
    assert_eq!(prologue_len(&[0x55, 0x48, 0x89, 0xe5, 0x80, 0x3d, 0, 0, 0, 0, 0]), None);
    // mov rax,[rip+x] first
    assert_eq!(prologue_len(&[0x48, 0x8b, 0x05, 0, 0, 0, 0]), None);
    // too short to read
    assert_eq!(prologue_len(&[0x55, 0x48, 0x89]), None);
}

#[test]
fn checkpoint_trampoline_targets() {
    let (area, tramp, f) = (0x300_0000u64, 0x300_0200u64, 0x40_6250u64);
    // prologue with a call: push rbp; mov rbp,rsp; call f+0x100 (rel from f+9)
    let pro = [0x55, 0x48, 0x89, 0xe5, 0xe8, 0xf7, 0x00, 0x00, 0x00];
    let t = checkpoint_tramp(tramp, f, &pro, 3, area);
    assert_eq!(rel(&t, 4, tramp), area + HDR_SEQ);
    assert_eq!(rel(&t, 10, tramp), area + HDR_SEQ);
    assert_eq!(rel(&t, 20, tramp), area + HDR_RING);
    assert_eq!(&t[24..28], &[0xc6, 0x04, 0x01, 3]);
    assert_eq!(rel(&t, 32, tramp), area + HDR_COUNTS + 8);
    assert_eq!(&t[36..40], &[0x55, 0x48, 0x89, 0xe5]);
    assert_eq!(t[40], 0xe8);
    assert_eq!(rel(&t, 41, tramp), f + 0x100); // call still reaches its target
    assert_eq!(t[45], 0xe9);
    assert_eq!(rel(&t, 46, tramp), f + 9); // back behind the moved bytes
    let s = checkpoint_site(f, 9, tramp);
    assert_eq!((s[0], s.len(), s[8]), (0xe9, 9, 0xcc));
    assert_eq!(rel(&s, 1, f), tramp);
}

#[test]
fn sanitizes_identifiers() {
    let s = sanitize("en0: mac 0a:1b:2c:3d:4e:5f up\nboot 12345678-9abc-def0-1234-56789abcdef0 x\nSerial mode specified: 3\nSystem serial number: C02XYZ\nplain line\n");
    assert_eq!(s, "en0: mac <mac> up\nboot <uuid> x\nSerial mode specified: 3\n[line removed: serial number or uuid]\nplain line\n");
    // uuid without the word uuid in the line
    assert_eq!(sanitize("id 12345678-9ABC-DEF0-1234-56789ABCDEF0.\n"), "id <uuid>.\n");
    assert_eq!(tail_lines("a\nb\nc\n", 2), "b\nc\n");
    assert_eq!(tail_lines("a\nb\n", 5), "a\nb\n");
}

#[test]
fn finds_symbols_in_a_symtab() {
    // mach-o header (ncmds=1) + LC_SYMTAB + 2 nlist_64 + strings
    let mut k = vec![0u8; 32 + 24];
    k[0..4].copy_from_slice(&0xfeed_facfu32.to_le_bytes());
    k[16..20].copy_from_slice(&1u32.to_le_bytes());
    let (symoff, stroff) = (56u32, 56u32 + 32);
    let strs = b"\0_a\0_bb\0";
    for (o, v) in [(32, 2u32), (36, 24), (40, symoff), (44, 2), (48, stroff), (52, strs.len() as u32)] {
        k[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    for (strx, va) in [(1u32, 0x1000u64), (4, 0x2000)] {
        let mut e = [0u8; 16];
        e[0..4].copy_from_slice(&strx.to_le_bytes());
        e[4] = 0x0f; // N_SECT | N_EXT
        e[8..16].copy_from_slice(&va.to_le_bytes());
        k.extend(e);
    }
    k.extend(strs);
    assert_eq!(find_symbols(&k, &["_bb", "_a", "_c"]), vec![Some(0x2000), Some(0x1000), None]);
    assert_eq!(find_symbols(&k[..40], &["_a"]), vec![None]);
}

#[test]
fn reset_trampoline_marks_then_resets() {
    let t = reset_tramp(0x300_0400, 4, 0x300_0000);
    assert_eq!(&t[..2], &[0xc6, 0x05]);
    assert_eq!(rel(&t, 2, 0x300_0400) + 1, 0x300_0010); // rip-relative from the end of the whole instruction (imm8 too)
    assert_eq!(&t[7..10], &[0xfa, 0x0f, 0x09]); // cli; wbinvd before the reset, or cached logs are lost
    assert_eq!((t[6], t[15]), (4, 4)); // marker byte and CMOS byte
    assert_eq!(&t[t.len() - 2..], &[0xeb, 0xfe]);
}

#[test]
fn checkpoint_list_fits_one_byte_ids_and_has_no_duplicates() {
    use anathema_xboot::report::{CHECKPOINTS, MAX_CHECKPOINTS, RESET_HOOKS};
    assert!(CHECKPOINTS.len() <= MAX_CHECKPOINTS);
    let mut names: Vec<&str> = CHECKPOINTS.iter().chain(RESET_HOOKS).copied().collect();
    names.sort();
    let before = names.len();
    names.dedup();
    assert_eq!(before, names.len(), "a name is listed twice (or as both checkpoint and reset hook)");
}

#[test]
fn after_call_trampoline_calls_records_and_returns() {
    use anathema_xboot::report::after_call_tramp;
    let (tramp, site) = (0x300_0900u64, 0x40_c64bu64);
    // call 0x3f2190 from 0x40c64b
    let disp = (0x3f_2190i64 - (site as i64 + 5)) as i32;
    let mut call = [0xe8, 0, 0, 0, 0];
    call[1..].copy_from_slice(&disp.to_le_bytes());
    let t = after_call_tramp(tramp, site, &call, 120, 0x300_0000).unwrap();
    assert_eq!(t[0], 0xe8);
    assert_eq!(rel(&t, 1, tramp), 0x3f_2190); // same callee
    assert_eq!(&t[5..7], &[0x50, 0x51]); // then the record block
    assert_eq!(t[t.len() - 5], 0xe9);
    assert_eq!(rel(&t, t.len() - 4, tramp), site + 5); // back behind the call
    assert!(after_call_tramp(tramp, site, &[0x90; 5], 1, 0x300_0000).is_none());
}

#[test]
fn timed_reset_prefix_checks_the_deadline_then_resets() {
    use anathema_xboot::report::{timed_reset_prefix, CHECKPOINTS, HDR_DEADLINE, TIMED_RESET_CHECKPOINT};
    assert!(CHECKPOINTS.contains(&TIMED_RESET_CHECKPOINT));
    let (area, tramp, id) = (0x300_0000u64, 0x300_0900u64, 7u8);
    let c = timed_reset_prefix(tramp, id, area, &[]);
    // push rax; push rdx; rdtsc; shl rdx, 32; or rax, rdx; cmp rax, [rip+d]
    assert_eq!(&c[..14], &[0x50, 0x52, 0x0f, 0x31, 0x48, 0xc1, 0xe2, 0x20, 0x48, 0x09, 0xd0, 0x48, 0x3b, 0x05]);
    let d = i32::from_le_bytes(c[14..18].try_into().unwrap()) as i64;
    assert_eq!((tramp as i64 + 18 + d) as u64, area + HDR_DEADLINE);
    assert_eq!(&c[18..20], &[0x5a, 0x58]); // pop rdx; pop rax
    assert_eq!(&c[20..22], &[0x0f, 0x82]); // jb rel32 over the reset, to the end of the prefix
    assert_eq!(26 + u32::from_le_bytes(c[22..26].try_into().unwrap()) as usize, c.len());
    // no dump targets: the reset itself, mov byte [rip+marker], id with the marker at area + 16
    let r = &c[26..];
    assert_eq!(&r[..2], &[0xc6, 0x05]);
    let m = i32::from_le_bytes(r[2..6].try_into().unwrap()) as i64;
    assert_eq!((tramp as i64 + 26 + 7 + m) as u64, area + 16);
    assert_eq!(r[6], id);
    assert_eq!(&r[r.len() - 2..], &[0xeb, 0xfe]);
}

#[test]
fn timed_reset_dumps_config_space_before_resetting() {
    use anathema_xboot::report::*;
    let (area, tramp) = (0x300_0000u64, 0x300_0900u64);
    let targets = [cfg_addr(0x36, 0, 4), cfg_addr(0, 8, 1)];
    assert_eq!(targets, [0x8036_0400, 0x8000_4100]);
    let c = timed_reset_prefix(tramp, 3, area, &targets);
    let body = 26;
    let dump = cfg_dump_code(tramp + body as u64, area, &targets);
    assert_eq!(&c[body..body + dump.len()], &dump[..]);
    // cli; lock bts dword [rip+lock], 0; the lock at area + HDR_CFG_LOCK
    assert_eq!(&dump[..5], &[0xfa, 0xf0, 0x0f, 0xba, 0x2d]);
    let l = i32::from_le_bytes(dump[5..9].try_into().unwrap()) as i64;
    assert_eq!((tramp as i64 + body as i64 + 10 + l) as u64, area + HDR_CFG_LOCK);
    assert_eq!(&dump[9..16], &[0x00, 0x73, 0x04, 0xfa, 0xf4, 0xeb, 0xfd]);
    // per target: a 38-byte loop over the 64 dwords, then the slot's address word
    assert_eq!(dump.len(), 16 + 2 * 50);
    for (k, &a) in targets.iter().enumerate() {
        let o = 16 + k * 50;
        let at = tramp + (body + o) as u64;
        let slot = area + HDR_CFG_DUMP + k as u64 * CFG_SLOT_LEN;
        assert_eq!(&dump[o..o + 3], &[0x31, 0xc9, 0xb8]);
        assert_eq!(u32::from_le_bytes(dump[o + 3..o + 7].try_into().unwrap()), a);
        assert_eq!(&dump[o + 7..o + 19], &[0x09, 0xc8, 0x66, 0xba, 0xf8, 0x0c, 0xef, 0x66, 0xba, 0xfc, 0x0c, 0xed]);
        assert_eq!(&dump[o + 19..o + 22], &[0x48, 0x8d, 0x15]);
        let lea = i32::from_le_bytes(dump[o + 22..o + 26].try_into().unwrap()) as i64;
        assert_eq!((at as i64 + 26 + lea) as u64, slot + 4);
        assert_eq!(&dump[o + 26..o + 40], &[0x89, 0x04, 0x0a, 0x83, 0xc1, 0x04, 0x81, 0xf9, 0x00, 0x01, 0x00, 0x00, 0x72, 0xda]);
        assert_eq!(&dump[o + 40..o + 42], &[0xc7, 0x05]);
        let st = i32::from_le_bytes(dump[o + 42..o + 46].try_into().unwrap()) as i64;
        assert_eq!((at as i64 + 50 + st) as u64, slot);
        assert_eq!(u32::from_le_bytes(dump[o + 46..o + 50].try_into().unwrap()), a);
    }
    // the reset follows the dump; the slots stay clear of the header's other users
    assert_eq!(&c[body + dump.len()..body + dump.len() + 2], &[0xc6, 0x05]);
    assert!(HDR_CFG_DUMP + CFG_SLOTS as u64 * CFG_SLOT_LEN <= anathema_xboot::patches::LOG_HDR_LEN);
}

#[test]
fn config_dump_reads_back_msi_and_msix_state() {
    use anathema_xboot::report::*;
    let mut slots = vec![0u8; CFG_SLOTS * CFG_SLOT_LEN as usize];
    let mut put = |k: usize, a: u32, cfg: &[(usize, u32)]| {
        let s = k * CFG_SLOT_LEN as usize;
        slots[s..s + 4].copy_from_slice(&a.to_le_bytes());
        for &(o, v) in cfg {
            slots[s + 4 + o..s + 8 + o].copy_from_slice(&v.to_le_bytes());
        }
    };
    // an xhci with pm at 0x50, msi (64-bit) at 0xa0 left off, msi-x at 0xc0 on with one vector
    put(0, cfg_addr(0x36, 0, 4), &[
        (0x00, 0x161e_1022), (0x04, 0x0010_0406), (0x08, 0x0c03_3000), (0x34, 0x50), (0x3c, 0x0000_01ff),
        (0x50, 0x0003_a001), (0x54, 0x0000_0000),
        (0xa0, 0x0086_c005), (0xa4, 0xfee0_0000), (0xa8, 0), (0xac, 0x0041),
        (0xc0, 0xc007_0011), (0xc4, 0x000f_e000), (0xc8, 0x000f_f000),
    ]);
    // slot 2 holds a bridge; slot 1 was never written
    put(2, cfg_addr(0, 8, 1), &[(0x00, 0x14b9_1022), (0x04, 0x0010_0007), (0x08, 0x0604_0000)]);
    let t = describe_cfg_dump(&slots);
    let first = t.lines().next().unwrap();
    assert!(first.starts_with("36:00.4 1022:161e class 0c0330: command 0x0406 status 0x0010, pin 1 line 255 (intx disabled)"), "{}", first);
    assert!(first.contains("; pm@0x50 D0"), "{}", first);
    assert!(first.contains("; msi@0xa0 off ctl 0x0086 addr 0xfee00000 data 0x0041"), "{}", first);
    assert!(first.contains("; msi-x@0xc0 on function-masked ctl 0xc007 (8 vectors, table bar 0 +0xfe000, pba bar 0 +0xff000)"), "{}", first);
    assert!(t.contains("
  00: 161e1022 00100406 0c033000 00000000
"), "{}", t);
    assert!(t.contains("00:08.1 1022:14b9 class 060400: command 0x0007 status 0x0010, pin 0 line 0
"), "{}", t);
    assert_eq!(t.lines().count(), 2 * 17);
}
