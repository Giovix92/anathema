//! Host-side tests for the AES engine model in `aesdev.rs`.
//!
//! Commands go in as FIFO words exactly as the guest driver would write them, guest RAM is a
//! plain `Vec<u8>`, and results are read back from RAM and the two status registers. The cipher
//! results are checked against the published FIPS-197 and NIST SP 800-38A test vectors; the
//! built-in key values were recorded from the previous implementation of the device, which this
//! one replaced without changing behaviour.
//!
//! Runs on any host: `cargo test -p anathema-rt --lib --tests`.

use anathema_rt::aesdev::AesState;
use anathema_rt::mem::Ram;

const BASE: u64 = 0x7000_0000;
const SRC: u64 = BASE;
const DST: u64 = BASE + 0x100;

const OP_KEY: u32 = 1;
const OP_IV: u32 = 2;
const OP_DATA: u32 = 5;
const OP_READ_IV: u32 = 6;
const OP_FLAG: u32 = 8;

const IRQ_ERROR: u32 = 1 << 2;
const IRQ_DONE: u32 = 1 << 5;

const ECB: u32 = 0;
const CBC: u32 = 1;

struct Dev {
    mem: Vec<u8>,
    aes: AesState,
    fifo: Vec<u32>,
    irq: u32,
    flag: u32,
}

impl Dev {
    fn new() -> Dev {
        // The runtime's log helper recurses without a sink when built with `std`.
        anathema_rt::sys::set_sink(|_| {});
        Dev { mem: vec![0; 0x1000], aes: AesState::new(), fifo: vec![], irq: 0, flag: 0 }
    }

    fn ram(&mut self) -> Ram {
        unsafe { Ram::from_raw(BASE, self.mem.len() as u64, self.mem.as_mut_ptr()) }
    }

    /// Append words to the FIFO and kick the device once.
    fn send(&mut self, words: &[u32]) {
        self.fifo.extend_from_slice(words);
        let ram = self.ram();
        self.aes.process(&mut self.fifo, &ram, &mut self.irq, &mut self.flag);
    }

    fn put(&mut self, addr: u64, bytes: &[u8]) {
        let o = (addr - BASE) as usize;
        self.mem[o..o + bytes.len()].copy_from_slice(bytes);
    }

    fn get(&self, addr: u64, n: usize) -> Vec<u8> {
        let o = (addr - BASE) as usize;
        self.mem[o..o + n].to_vec()
    }

    fn key(&mut self, slot: u32, mode: u32, encrypt: bool, key: &[u8]) {
        let code = match key.len() {
            16 => 0,
            24 => 1,
            32 => 2,
            n => panic!("bad key length {n}"),
        };
        let mut w = vec![(OP_KEY << 28) | slot << 27 | code << 22 | (encrypt as u32) << 20 | mode << 16];
        w.extend(words(key));
        self.send(&w);
    }

    fn builtin_key(&mut self, slot: u32, select: u32, mode: u32, encrypt: bool) {
        self.send(&[(OP_KEY << 28) | slot << 27 | select << 24 | (encrypt as u32) << 20 | mode << 16]);
    }

    fn iv(&mut self, iv: &[u8]) {
        let mut w = vec![OP_IV << 28];
        w.extend(words(iv));
        self.send(&w);
    }

    fn data_cmd(slot: u32, len: u32, src: u64, dst: u64) -> [u32; 4] {
        let hi = (((src >> 32) & 0xffff) << 16 | ((dst >> 32) & 0xffff)) as u32;
        [(OP_DATA << 28) | slot << 27 | len, hi, src as u32, dst as u32]
    }

    /// Run the selected key over `input`, returning the same number of bytes from the destination.
    fn run(&mut self, slot: u32, input: &[u8]) -> Vec<u8> {
        self.put(SRC, input);
        self.send(&Dev::data_cmd(slot, input.len() as u32, SRC, DST));
        self.get(DST, input.len())
    }
}

fn words(bytes: &[u8]) -> Vec<u32> {
    bytes.chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn seq(n: u8) -> Vec<u8> {
    (0..n).collect()
}

// FIPS-197 appendix C: key 00 01 02 ..., plaintext 00 11 22 ... ff.
const FIPS_PLAIN: &str = "00112233445566778899aabbccddeeff";

#[test]
fn ecb_known_answers_for_all_key_sizes() {
    let cases = [
        (16, "69c4e0d86a7b0430d8cdb78070b4c55a"),
        (24, "dda97ca4864cdfe06eaf70a0ec0d7191"),
        (32, "8ea2b7ca516745bfeafc49904b496089"),
    ];
    for (len, cipher) in cases {
        let mut d = Dev::new();
        d.key(0, ECB, true, &seq(len));
        assert_eq!(d.run(0, &hex(FIPS_PLAIN)), hex(cipher), "encrypt, {len}-byte key");

        let mut d = Dev::new();
        d.key(0, ECB, false, &seq(len));
        assert_eq!(d.run(0, &hex(cipher)), hex(FIPS_PLAIN), "decrypt, {len}-byte key");
    }
}

// NIST SP 800-38A F.2.1 / F.2.2.
const CBC_KEY: &str = "2b7e151628aed2a6abf7158809cf4f3c";
const CBC_IV: &str = "000102030405060708090a0b0c0d0e0f";
const CBC_PLAIN: &str = "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51";
const CBC_CIPHER: &str = "7649abac8119b246cee98e9b12e9197d5086cb9b507219ee95db113a917678b2";

#[test]
fn cbc_known_answers() {
    let mut d = Dev::new();
    d.key(0, CBC, true, &hex(CBC_KEY));
    d.iv(&hex(CBC_IV));
    assert_eq!(d.run(0, &hex(CBC_PLAIN)), hex(CBC_CIPHER));

    let mut d = Dev::new();
    d.key(0, CBC, false, &hex(CBC_KEY));
    d.iv(&hex(CBC_IV));
    assert_eq!(d.run(0, &hex(CBC_CIPHER)), hex(CBC_PLAIN));
}

#[test]
fn ecb_ignores_the_iv_and_repeats_blocks() {
    let mut d = Dev::new();
    d.key(0, ECB, true, &hex(CBC_KEY));
    d.iv(&hex(CBC_IV));
    let block = hex("6bc1bee22e409f96e93d7e117393172a");
    let out = d.run(0, &[block.clone(), block].concat());
    assert_eq!(out[..16], out[16..]);
    assert_eq!(out[..16], hex("3ad77bb40d7a3660a89ecaf32466ef97")[..]);
}

#[test]
fn iv_zero_is_used_whichever_key_slot_runs() {
    // Slot 1 is loaded and used, but the chaining value still comes from the IV loaded first.
    let mut d = Dev::new();
    d.key(1, CBC, true, &hex(CBC_KEY));
    d.iv(&hex(CBC_IV));
    assert_eq!(d.run(1, &hex(CBC_PLAIN)), hex(CBC_CIPHER));
}

#[test]
fn key_slots_are_independent() {
    let mut d = Dev::new();
    d.key(0, ECB, true, &seq(16));
    d.key(1, ECB, true, &seq(32));
    assert_eq!(d.run(0, &hex(FIPS_PLAIN)), hex("69c4e0d86a7b0430d8cdb78070b4c55a"));
    assert_eq!(d.run(1, &hex(FIPS_PLAIN)), hex("8ea2b7ca516745bfeafc49904b496089"));
}

#[test]
fn built_in_keys() {
    // Built-in key n is a 256-bit key made of n as a little-endian word and zeros; anything above
    // 3 is the all-zero key. Recorded from the previous implementation.
    let zero = [0u8; 16];
    let iv = seq(16);
    let cases = [
        (1, ECB, "52917f3ae957d5230d3a2af57c7b5a71"),
        (1, CBC, "f2258e225d794572393a6484cfced7cf"),
        (2, ECB, "1c55fb811b5c6464c4e5de1535a75514"),
        (2, CBC, "e8a47005ad612e0a911e972db5cecb9e"),
        (3, ECB, "e3b4ac4adab88ed51dba9c516cb2c30b"),
        (3, CBC, "7ff7fb5ed432ec0ce2742df8f7260af8"),
        (4, ECB, "dc95c078a2408989ad48a21492842087"),
        (4, CBC, "b65d30030c88b44c975a343f93fb3c09"),
    ];
    for (select, mode, expect) in cases {
        let mut d = Dev::new();
        d.builtin_key(0, select, mode, true);
        d.iv(&iv);
        assert_eq!(d.run(0, &zero), hex(expect), "built-in key {select}, mode {mode}");
    }
}

#[test]
fn iv_can_be_read_back_into_ram() {
    let mut d = Dev::new();
    d.iv(&seq(16));
    d.send(&[OP_READ_IV << 28, (BASE + 0x40) as u32]);
    assert_eq!(d.get(BASE + 0x40, 16), seq(16));

    // Slot bit 27 selects IV register 2, which starts out zeroed.
    d.send(&[(OP_READ_IV << 28) | 1 << 27, (BASE + 0x80) as u32]);
    assert_eq!(d.get(BASE + 0x80, 16), vec![0; 16]);
}

#[test]
fn iv_read_outside_ram_is_ignored() {
    let mut d = Dev::new();
    d.iv(&seq(16));
    d.send(&[OP_READ_IV << 28, 0x1000]);
    assert!(d.fifo.is_empty());
    assert_eq!(d.irq, 0);
    assert_eq!(d.mem, vec![0; 0x1000]);
}

#[test]
fn addresses_use_all_forty_eight_bits() {
    // Data commands put the top 16 bits of the source in the upper half of word 1 and those of the
    // destination in the lower half; IV reads use the low byte of word 0 for bits 32..39.
    let base: u64 = 0x42_7000_0000;
    let mut mem = vec![0u8; 0x1000];
    let ram = unsafe { Ram::from_raw(base, mem.len() as u64, mem.as_mut_ptr()) };
    anathema_rt::sys::set_sink(|_| {});
    let mut aes = AesState::new();
    let (mut irq, mut flag) = (0, 0);
    // Slot 0, ECB, encrypt, 16-byte key of zeros.
    let mut fifo = vec![(OP_KEY << 28) | (1 << 20), 0, 0, 0, 0];
    aes.process(&mut fifo, &ram, &mut irq, &mut flag);
    fifo.extend(Dev::data_cmd(0, 16, base, base + 0x100));
    aes.process(&mut fifo, &ram, &mut irq, &mut flag);
    assert_eq!(ram.bytes(base + 0x100, 16), &hex("66e94bd4ef8a2c3b884cfa59ca342b2e")[..]);

    fifo.extend([(OP_READ_IV << 28) | 0x42, base as u32 + 0x200]);
    aes.process(&mut fifo, &ram, &mut irq, &mut flag);
    assert_eq!(ram.bytes(base + 0x200, 16), &[0u8; 16][..]);
    assert!(fifo.is_empty());
}

#[test]
fn data_outside_ram_or_not_whole_blocks_is_skipped_but_completes() {
    let mut d = Dev::new();
    d.key(0, ECB, true, &seq(16));
    let marker = vec![0xaa; 32];
    d.put(DST, &marker);

    // Length not a multiple of 16.
    d.put(SRC, &seq(24));
    d.send(&Dev::data_cmd(0, 24, SRC, DST));
    assert_eq!(d.get(DST, 32), marker);
    assert!(d.fifo.is_empty());

    // Destination runs off the end of RAM.
    d.send(&Dev::data_cmd(0, 32, SRC, BASE + 0x1000 - 16));
    assert_eq!(d.get(DST, 32), marker);
    assert!(d.fifo.is_empty());
    assert_eq!(d.irq, 0);
}

#[test]
fn data_without_a_key_is_skipped() {
    let mut d = Dev::new();
    d.put(DST, &[0x55; 16]);
    d.put(SRC, &seq(16));
    d.send(&Dev::data_cmd(0, 16, SRC, DST));
    assert_eq!(d.get(DST, 16), vec![0x55; 16]);
    assert!(d.fifo.is_empty());
}

#[test]
fn zero_length_data_is_a_no_op() {
    let mut d = Dev::new();
    d.send(&Dev::data_cmd(0, 0, SRC, DST));
    assert!(d.fifo.is_empty());
    assert_eq!(d.irq, 0);
}

#[test]
fn in_place_operation_works() {
    let mut d = Dev::new();
    d.key(0, ECB, true, &seq(16));
    d.put(SRC, &hex(FIPS_PLAIN));
    d.send(&Dev::data_cmd(0, 16, SRC, SRC));
    assert_eq!(d.get(SRC, 16), hex("69c4e0d86a7b0430d8cdb78070b4c55a"));
}

#[test]
fn unknown_opcodes_raise_the_error_bit() {
    for op in [0u32, 9, 12, 15] {
        let mut d = Dev::new();
        d.send(&[op << 28]);
        assert_eq!(d.irq, IRQ_ERROR, "opcode {op}");
        assert!(d.fifo.is_empty(), "opcode {op}");
    }
}

#[test]
fn unused_opcodes_inside_the_command_range_stay_queued() {
    // 3, 4 and 7 raise the error bit too, but being inside the 1..=8 command range they are only
    // dropped once the FIFO reaches nine words, like any command that never completes.
    for op in [3u32, 4, 7] {
        let mut d = Dev::new();
        d.send(&[op << 28]);
        assert_eq!(d.irq, IRQ_ERROR, "opcode {op}");
        assert_eq!(d.fifo.len(), 1, "opcode {op}");
        d.send(&[0; 8]);
        assert!(d.fifo.is_empty(), "opcode {op}");
    }
}

#[test]
fn flag_command() {
    let mut d = Dev::new();
    d.send(&[(OP_FLAG << 28) | 0x7b]);
    assert_eq!((d.irq, d.flag), (0, 0x7b));

    d.send(&[(OP_FLAG << 28) | 1 << 27 | 0x1ff]);
    assert_eq!((d.irq, d.flag), (IRQ_DONE, 0xff));
    assert!(d.fifo.is_empty());
}

#[test]
fn short_commands_wait_for_more_words() {
    let mut d = Dev::new();
    let cmd = Dev::data_cmd(0, 16, SRC, DST);
    d.send(&cmd[..2]);
    assert_eq!(d.fifo.len(), 2);
    d.send(&cmd[2..3]);
    assert_eq!(d.fifo.len(), 3);
    d.send(&cmd[3..]);
    assert!(d.fifo.is_empty());

    // An IV command with half its payload.
    d.send(&[OP_IV << 28, 1, 2]);
    assert_eq!(d.fifo.len(), 3);
    d.send(&[3, 4]);
    assert!(d.fifo.is_empty());
}

#[test]
fn a_stuck_command_is_dropped_at_nine_words() {
    // A 64-byte key is not supported, so the command can never complete.
    let mut d = Dev::new();
    d.send(&[(OP_KEY << 28) | 3 << 22, 1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(d.fifo.len(), 8);
    d.send(&[8]);
    assert!(d.fifo.is_empty());
    assert_eq!(d.irq, 0);
}

#[test]
fn rejected_key_commands_leave_the_old_key() {
    let mut d = Dev::new();
    d.key(0, ECB, true, &seq(16));
    // Reserved chaining mode 2, with a full payload.
    d.send(&[(OP_KEY << 28) | 2 << 16, 9, 9, 9, 9]);
    assert_eq!(d.fifo.len(), 5);
    d.fifo.clear();
    assert_eq!(d.run(0, &hex(FIPS_PLAIN)), hex("69c4e0d86a7b0430d8cdb78070b4c55a"));
}

#[test]
fn a_rejected_key_command_still_changes_direction_and_mode() {
    // The direction and chaining bits are latched before the payload is checked, so a key command
    // that is still waiting for words has already switched the engine to decrypt.
    let mut d = Dev::new();
    d.key(0, ECB, true, &seq(16));
    d.send(&[OP_KEY << 28]);
    assert_eq!(d.fifo.len(), 1);
    d.fifo.clear();
    let cipher = hex("69c4e0d86a7b0430d8cdb78070b4c55a");
    assert_eq!(d.run(0, &cipher), hex(FIPS_PLAIN));
}

#[test]
fn log_budget_counts_down_per_data_command() {
    let mut d = Dev::new();
    assert_eq!(d.aes.log, 60);
    d.send(&Dev::data_cmd(0, 0, SRC, DST));
    d.send(&Dev::data_cmd(0, 0, SRC, DST));
    assert_eq!(d.aes.log, 58);
}
