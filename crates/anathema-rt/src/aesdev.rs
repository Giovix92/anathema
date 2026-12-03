//! Software model of the AES engine on the virtual Apple platform.
//!
//! The guest writes command words into a FIFO, then kicks the device. A command is the first word
//! plus a variable number of payload words. The top nibble of the first word is the opcode:
//!
//! | opcode | meaning | payload words |
//! |--------|---------|---------------|
//! | 1      | load a key into one of two key slots | key bytes (4 to 8 words), unless the command selects a built-in key |
//! | 2      | load an IV | 4 |
//! | 5      | run the cipher over a RAM range | 3 (address split across words) |
//! | 6      | write an IV back to RAM | 1 |
//! | 8      | raise a completion flag | 0 |
//!
//! Anything else raises the error bit in the interrupt status register.
//!
//! The cipher itself is plain AES (ECB or CBC, 128/192/256-bit keys) from the `aes` crate; this
//! file is only the command decoder and the register-level glue around it. It is a fresh
//! implementation of the behaviour in the table above, replacing an earlier version that followed
//! QEMU's `hw/vmapple/aes.c` (GPL-2.0-or-later); no code from that file is used here.

use crate::mem::Ram;
use aes::cipher::generic_array::GenericArray;
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use aes::{Aes128, Aes192, Aes256};
use alloc::vec::Vec;

const BLOCK: usize = 16;

const OP_KEY: u32 = 1;
const OP_IV: u32 = 2;
const OP_DATA: u32 = 5;
const OP_READ_IV: u32 = 6;
const OP_FLAG: u32 = 8;

/// Error bit in the interrupt status register.
const IRQ_ERROR: u32 = 1 << 2;
/// Completion bit in the interrupt status register.
const IRQ_DONE: u32 = 1 << 5;

/// A command that has not been fully received after this many words is dropped.
const FIFO_LIMIT: usize = 9;

/// Which block chaining mode the key command asked for.
#[derive(Clone, Copy, PartialEq)]
enum Chain {
    Ecb,
    Cbc,
}

/// One of the two key slots.
#[derive(Clone, Copy)]
struct KeySlot {
    bytes: [u8; 32],
    len: usize,
}

const EMPTY_SLOT: KeySlot = KeySlot { bytes: [0; 32], len: 0 };

/// Field accessors for the first word of a command.
struct Header(u32);

impl Header {
    fn opcode(&self) -> u32 {
        self.0 >> 28
    }

    /// The single bit that picks key slot 0 or 1.
    fn slot(&self) -> usize {
        (self.0 >> 27 & 1) as usize
    }

    /// IV commands pick their register from two bits, scaled so the result indexes a 4-entry array.
    fn iv_index(&self) -> usize {
        ((self.0 >> 27 & 3) << 1) as usize
    }

    /// Non-zero values choose one of the hard-wired keys instead of keys sent in the FIFO.
    fn builtin_key(&self) -> u32 {
        self.0 >> 24 & 7
    }

    fn chain(&self) -> Option<Chain> {
        match self.0 >> 16 & 3 {
            0 => Some(Chain::Ecb),
            1 => Some(Chain::Cbc),
            _ => None,
        }
    }

    fn encrypt(&self) -> bool {
        self.0 >> 20 & 1 != 0
    }

    fn key_bytes(&self) -> usize {
        [16, 24, 32, 64][(self.0 >> 22 & 3) as usize]
    }

    fn length(&self) -> usize {
        (self.0 & 0xff_ffff) as usize
    }
}

/// Little-endian byte image of a run of FIFO words.
fn words_to_bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn xor_into(dst: &mut [u8], src: &[u8; BLOCK]) {
    for (d, s) in dst.iter_mut().zip(src) {
        *d ^= s;
    }
}

enum Cipher {
    A128(Aes128),
    A192(Aes192),
    A256(Aes256),
}

impl Cipher {
    fn new(key: &[u8]) -> Option<Cipher> {
        match key.len() {
            16 => Some(Cipher::A128(Aes128::new(GenericArray::from_slice(key)))),
            24 => Some(Cipher::A192(Aes192::new(GenericArray::from_slice(key)))),
            32 => Some(Cipher::A256(Aes256::new(GenericArray::from_slice(key)))),
            _ => None,
        }
    }

    fn encrypt(&self, block: &mut [u8]) {
        let b = GenericArray::from_mut_slice(block);
        match self {
            Cipher::A128(c) => c.encrypt_block(b),
            Cipher::A192(c) => c.encrypt_block(b),
            Cipher::A256(c) => c.encrypt_block(b),
        }
    }

    fn decrypt(&self, block: &mut [u8]) {
        let b = GenericArray::from_mut_slice(block);
        match self {
            Cipher::A128(c) => c.decrypt_block(b),
            Cipher::A192(c) => c.decrypt_block(b),
            Cipher::A256(c) => c.decrypt_block(b),
        }
    }
}

pub struct AesState {
    slots: [KeySlot; 2],
    ivs: [[u8; BLOCK]; 4],
    encrypt: bool,
    chain: Chain,
    /// How many more data commands get a line in the log.
    pub log: usize,
}

impl AesState {
    pub fn new() -> AesState {
        AesState { slots: [EMPTY_SLOT; 2], ivs: [[0; BLOCK]; 4], encrypt: false, chain: Chain::Ecb, log: 60 }
    }

    /// Opcode 1. The direction and chaining mode are latched before the key is checked, so a key
    /// command that is then rejected still changes them.
    fn load_key(&mut self, fifo: &[u32]) -> bool {
        let head = Header(fifo[0]);
        match head.chain() {
            Some(c) => self.chain = c,
            None => return false,
        }
        self.encrypt = head.encrypt();

        let slot = head.slot();
        let builtin = head.builtin_key();
        if builtin != 0 {
            // Built-in keys 1..=3 are the key number in the first word, zero padded.
            let mut bytes = [0u8; 32];
            if builtin <= 3 {
                bytes[..4].copy_from_slice(&builtin.to_le_bytes());
            }
            self.slots[slot] = KeySlot { bytes, len: 32 };
            return true;
        }

        let len = head.key_bytes();
        if len > 32 || fifo.len() < 1 + len / 4 {
            return false;
        }
        let mut bytes = [0u8; 32];
        bytes[..len].copy_from_slice(&words_to_bytes(&fifo[1..1 + len / 4]));
        self.slots[slot] = KeySlot { bytes, len };
        true
    }

    /// Opcode 2.
    fn load_iv(&mut self, fifo: &[u32]) -> bool {
        if fifo.len() < 5 {
            return false;
        }
        let which = Header(fifo[0]).iv_index();
        if which < self.ivs.len() {
            self.ivs[which].copy_from_slice(&words_to_bytes(&fifo[1..5]));
        }
        true
    }

    /// Run the selected key over `data` in place. Fails, leaving `data` unusable, if the slot has
    /// no key or the length is not a whole number of blocks.
    fn run_cipher(&self, slot: usize, data: &mut [u8]) -> bool {
        let key = &self.slots[slot];
        let cipher = match Cipher::new(&key.bytes[..key.len]) {
            Some(c) => c,
            None => return false,
        };
        if data.len() % BLOCK != 0 {
            return false;
        }

        // The chaining value always starts from IV 0, whichever key slot is in use.
        let mut chain = self.ivs[0];
        for block in data.chunks_exact_mut(BLOCK) {
            if self.encrypt {
                if self.chain == Chain::Cbc {
                    xor_into(block, &chain);
                }
                cipher.encrypt(block);
                chain.copy_from_slice(block);
            } else {
                let mut cipher_text = [0u8; BLOCK];
                cipher_text.copy_from_slice(block);
                cipher.decrypt(block);
                if self.chain == Chain::Cbc {
                    xor_into(block, &chain);
                }
                chain = cipher_text;
            }
        }
        true
    }

    /// Opcode 5. Source and destination are 48-bit addresses: the low 32 bits come from their own
    /// words and the top 16 bits share the second word, source in the upper half.
    fn transform(&mut self, fifo: &[u32], ram: &Ram) -> bool {
        if fifo.len() < 4 {
            return false;
        }
        let head = Header(fifo[0]);
        let slot = head.slot();
        let len = head.length();
        let hi = fifo[1] as u64;
        let src = fifo[2] as u64 | (hi << 16 & 0xffff_0000_0000);
        let dst = fifo[3] as u64 | (hi << 32 & 0xffff_0000_0000);

        if self.log > 0 {
            self.log -= 1;
            println!(
                "  aes data len {} src {:#x} dst {:#x} key {} enc {} cbc {}",
                len,
                src,
                dst,
                self.slots[slot].len,
                self.encrypt,
                self.chain == Chain::Cbc
            );
        }

        // A bad range or a failed cipher run is silently ignored; the command still completes.
        if ram.contains(src, len as u64) && ram.contains(dst, len as u64) {
            let mut buf = ram.bytes(src, len).to_vec();
            if self.run_cipher(slot, &mut buf) {
                ram.bytes(dst, len).copy_from_slice(&buf);
            }
        }
        true
    }

    /// Opcode 6. The target address has 40 bits: the low 32 are the second word, the rest are the
    /// low byte of the first.
    fn store_iv(&self, fifo: &[u32], ram: &Ram) -> bool {
        if fifo.len() < 2 {
            return false;
        }
        let which = Header(fifo[0]).iv_index();
        let addr = fifo[1] as u64 | ((fifo[0] as u64) << 32 & 0xff_0000_0000);
        if which < self.ivs.len() && ram.contains(addr, BLOCK as u64) {
            ram.bytes(addr, BLOCK).copy_from_slice(&self.ivs[which]);
        }
        true
    }

    /// Opcode 8.
    fn raise_flag(&self, fifo: &[u32], irq_status: &mut u32, flag_info: &mut u32) -> bool {
        if fifo[0] & (1 << 27) != 0 {
            *irq_status |= IRQ_DONE;
        }
        *flag_info = fifo[0] & 0xff;
        true
    }

    /// Execute the command at the front of `fifo`, if there is one, and consume it. A command that
    /// is still missing payload stays queued until more words arrive, up to `FIFO_LIMIT` words.
    pub fn process(&mut self, fifo: &mut Vec<u32>, ram: &Ram, irq_status: &mut u32, flag_info: &mut u32) {
        if fifo.is_empty() {
            return;
        }
        let opcode = Header(fifo[0]).opcode();
        let done = match opcode {
            OP_KEY => self.load_key(fifo),
            OP_IV => self.load_iv(fifo),
            OP_DATA => self.transform(fifo, ram),
            OP_READ_IV => self.store_iv(fifo, ram),
            OP_FLAG => self.raise_flag(fifo, irq_status, flag_info),
            _ => {
                *irq_status |= IRQ_ERROR;
                false
            }
        };
        let known = (OP_KEY..=OP_FLAG).contains(&opcode);
        if done || fifo.len() >= FIFO_LIMIT || !known {
            fifo.clear();
        }
    }
}
