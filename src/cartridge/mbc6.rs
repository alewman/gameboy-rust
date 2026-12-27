// SPDX-License-Identifier: MIT
//! MBC6: two half-size ROM and RAM windows and a flash chip (gameboy-python `cartridge/mbc6.py`;
//! its docs/cartridge.md "MBC6").
//!
//! One game has it, Net de Get, which downloads mini-games over the Mobile Adapter into the flash.
//! No test program checked on this chip is known, so nothing here is TEST ROM. The sources, both
//! read for facts only, by the reference:
//!
//! - DOC: Pan Docs `MBC6.md`.
//! - THREAD: the gbdev forum thread 544 that Pan Docs cites (endrift, 2018-2020, on a real
//!   cartridge): another's readings, not ours.
//!
//! What neither says is marked HYPOTHESIS or STAND-IN where it is decided.
//!
//! Where Rust forced a difference: the reference's `save_state`/`load_state` of the chip are
//! serde, as a part of the board's state (`state.rs`); `filled` is a `u128` (128 bits).

use serde::{Deserialize, Serialize};

pub const FLASH_SIZE: usize = 0x100000;
pub const SECTOR: usize = 0x20000;
pub const PAGE: usize = 0x80;
pub const HIDDEN_SIZE: usize = 0x100;

pub const ARRAY: u8 = 0;
pub const IDENTIFY: u8 = 1;
pub const SHOW_HIDDEN: u8 = 2;
pub const PROGRAM: u8 = 3;
pub const STATUS: u8 = 4;

/// the command bytes that want a second one, and the pairs they make ($30 aside; DOC)
pub const FIRST: [u8; 3] = [0x80, 0x60, 0x77];
pub const SECOND: [(u8, u8); 6] = [
    (0x80, 0x10),
    (0x60, 0x04),
    (0x77, 0x77),
    (0x60, 0xE0),
    (0x60, 0x40),
    (0x60, 0x20),
];

/// The Macronix MX29F008TC: 1 MiB in eight sectors, and 256 hidden bytes (DOC, all of it
/// unless marked).
///
/// A command is $AA to $5555, $55 to $2AAA and its byte to $5555; those that change the chip
/// take the sequence twice. Erasing sets a sector, the chip or the hidden bytes to $FF.
/// Programming takes 128 bytes of one aligned block and then one more write to the block's last
/// address (anything but $F0), which stores them; it can only clear bits. The chip then reads its
/// status until $F0. The hidden bytes and sector 0 can be changed only with `write_enable` (the
/// /WP pin) high, sector 0 also only while its own lasting protection is off.
///
/// STAND-IN: an operation takes no time, so the status always says finished (bit 7) and never
/// a timeout (bit 4).
/// HYPOTHESIS: status bit 1 follows the lasting protection of sector 0; that protection is off on
/// a new chip; an operation that is not allowed changes nothing and still ends as finished; a
/// byte that fits no sequence starts the sequence again; $F0 cancels from anywhere; the
/// identity mode reads $00 where no document gives a byte.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flash {
    pub data: Vec<u8>,
    pub hidden: Vec<u8>,
    /// sector 0, kept without power
    pub protected: bool,
    pub mode: u8,
    /// how far into $AA, $55, command
    pub step: u8,
    /// the first command byte of a pair
    pub first: u8,
    /// what PROGRAM is to change
    pub hidden_target: bool,
    /// the block being filled
    pub base: i32,
    /// which of its bytes have been given, one bit each
    pub filled: u128,
    pub block: Vec<u8>,
}

impl Default for Flash {
    fn default() -> Flash {
        Flash::new()
    }
}

impl Flash {
    pub fn new() -> Flash {
        Flash {
            data: vec![0xFF; FLASH_SIZE],
            hidden: vec![0xFF; HIDDEN_SIZE],
            protected: false,
            mode: ARRAY,
            step: 0,
            first: 0,
            hidden_target: false,
            base: -1,
            filled: 0,
            block: vec![0xFF; PAGE],
        }
    }

    pub fn read(&self, address: usize) -> u8 {
        if self.mode == STATUS {
            return 0x80 | (self.protected as u8) << 1;
        }
        if self.mode == IDENTIFY {
            return match address & 0x0F {
                0 => 0xC2,
                1 => 0x81,
                _ => 0x00,
            };
        }
        if self.mode == SHOW_HIDDEN {
            return self.hidden[address % HIDDEN_SIZE];
        }
        self.data[address]
    }

    pub fn write(&mut self, address: usize, value: u8, write_enable: bool) {
        if self.mode == PROGRAM {
            self.program(address, value, write_enable);
        } else if value == 0xF0 {
            self.reset();
        } else if self.step == 0 {
            self.step = (address == 0x5555 && value == 0xAA) as u8;
        } else if self.step == 1 {
            self.step = if address == 0x2AAA && value == 0x55 {
                2
            } else {
                0
            };
        } else {
            self.step = 0;
            self.command(address, value, write_enable);
        }
    }

    fn reset(&mut self) {
        self.mode = ARRAY;
        self.step = 0;
        self.first = 0;
    }

    fn command(&mut self, address: usize, value: u8, write_enable: bool) {
        let first = std::mem::replace(&mut self.first, 0);
        if first == 0x80 && value == 0x30 {
            // the one that takes its place from the address
            let sector = address / SECTOR;
            self.erase(sector..sector + 1, write_enable);
        } else if address != 0x5555 {
            // no command
        } else if first == 0 {
            if value == 0x90 {
                self.mode = IDENTIFY;
            } else if value == 0xA0 {
                self.start_program(false);
            } else if FIRST.contains(&value) {
                self.first = value;
            }
        } else if SECOND.contains(&(first, value)) {
            if value == 0x77 {
                self.mode = SHOW_HIDDEN;
            } else if value == 0xE0 {
                self.start_program(true);
            } else if value == 0x10 {
                self.erase(0..FLASH_SIZE / SECTOR, write_enable);
            } else {
                // $04 erases the hidden bytes, $40 and $20 unprotect and protect sector 0
                if write_enable {
                    if value == 0x04 {
                        self.hidden.fill(0xFF);
                    } else {
                        self.protected = value == 0x20;
                    }
                }
                self.mode = STATUS;
            }
        }
    }

    fn locked(&self, sector: usize, write_enable: bool) -> bool {
        sector == 0 && (self.protected || !write_enable)
    }

    fn erase(&mut self, sectors: std::ops::Range<usize>, write_enable: bool) {
        for sector in sectors {
            if !self.locked(sector, write_enable) {
                self.data[sector * SECTOR..(sector + 1) * SECTOR].fill(0xFF);
            }
        }
        self.mode = STATUS;
    }

    fn start_program(&mut self, hidden: bool) {
        self.mode = PROGRAM;
        self.hidden_target = hidden;
        self.base = -1;
        self.filled = 0;
        self.block.fill(0xFF);
    }

    fn program(&mut self, address: usize, value: u8, write_enable: bool) {
        let offset = address % PAGE;
        if self.filled == u128::MAX {
            if value == 0xF0 {
                self.reset();
            } else if address - offset == self.base as usize && offset == PAGE - 1 {
                self.store(write_enable);
            }
            return;
        }
        // HYPOTHESIS: the first byte chooses the block, and bytes for another are lost
        if self.base < 0 {
            self.base = (address - offset) as i32;
        }
        if address - offset == self.base as usize {
            self.block[offset] = value;
            self.filled |= 1u128 << offset;
        }
    }

    fn store(&mut self, write_enable: bool) {
        if self.hidden_target {
            let base = (self.base as usize) % HIDDEN_SIZE;
            if write_enable {
                for (i, &value) in self.block.iter().enumerate() {
                    self.hidden[base + i] &= value;
                }
            }
        } else {
            let base = self.base as usize;
            if !self.locked(base / SECTOR, write_enable) {
                for (i, &value) in self.block.iter().enumerate() {
                    self.data[base + i] &= value;
                }
            }
        }
        self.mode = STATUS;
    }
}

/// what follows the RAM in a save: a tag, the lasting protection, the hidden bytes, the flash. This
/// repository's own layout, not another emulator's.
pub const MBC6_TAG: [u8; 8] = *b"MBC6\x01\0\0\0";
pub const MBC6_TRAILER: usize = MBC6_TAG.len() + 1 + HIDDEN_SIZE + FLASH_SIZE;

/// MBC6 (DOC unless marked).
///
/// $4000-$5FFF (A) and $6000-$7FFF (B) are 8 KiB windows, each on any bank of the ROM or of the
/// flash; $A000-$AFFF (A) and $B000-$BFFF (B) are 4 KiB windows, each on one of 8 RAM banks.
/// Registers: $0000 RAM enable, $0400 and $0800 RAM banks A and B, $0C00 flash enable (bit 0),
/// $1000 the flash's write enable (bit 0), $2000 and $3000 ROM/flash banks A and B, $2800 and
/// $3800 ROM (0) or flash (8).
///
/// THREAD: a ROM bank with bit 7 set "seems to" read nothing, $FF here; the game also writes $C6
/// to $2800 and $3800, nobody knows why.
/// HYPOTHESIS: only bit 3 of $2800 and $3800 counts, so $C6 is the ROM; $1000 answers up to $1FFF;
/// a flash that is not enabled reads $FF; power-on shows banks 2 and 3, as another cartridge
/// does. THREAD also has $1000 guard the flash enable at $0C00; Pan Docs, written later, does not
/// say so, and it is not done.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mbc6 {
    pub rom_mask: usize,
    pub ram_enabled: bool,
    pub ram_a: usize,
    pub ram_b: usize,
    pub flash_enabled: bool,
    pub write_enable: bool,
    pub bank_a: u8,
    pub bank_b: u8,
    pub flash_a: bool,
    pub flash_b: bool,
    pub flash: Flash,
}

impl Mbc6 {
    /// `rom_mask` is in 8 KiB banks.
    pub fn new(rom_mask: usize) -> Mbc6 {
        Mbc6 {
            rom_mask,
            ram_enabled: false,
            ram_a: 0,
            ram_b: 0,
            flash_enabled: false,
            write_enable: false,
            bank_a: 2,
            bank_b: 3,
            flash_a: false,
            flash_b: false,
            flash: Flash::new(),
        }
    }

    /// The bank and whether it is the flash's, for $4000-$7FFF.
    fn window(&self, address: usize) -> (u8, bool) {
        if address < 0x6000 {
            (self.bank_a, self.flash_a)
        } else {
            (self.bank_b, self.flash_b)
        }
    }

    fn ram_offset(&self, address: usize, ram_len: usize) -> usize {
        let bank = if address < 0xB000 {
            self.ram_a
        } else {
            self.ram_b
        };
        ((bank << 12) | (address & 0x0FFF)) % ram_len
    }

    pub fn read(&self, a: usize, rom: &[u8], ram: &[u8]) -> Option<u8> {
        if a < 0x4000 {
            return Some(rom[a]);
        }
        if a < 0x8000 {
            let (bank, flash) = self.window(a);
            if flash {
                if self.flash_enabled {
                    let address = ((bank & 0x7F) as usize) << 13 | (a & 0x1FFF);
                    return Some(self.flash.read(address));
                }
                return Some(0xFF);
            }
            if bank & 0x80 != 0 {
                return Some(0xFF);
            }
            return Some(rom[((bank as usize & self.rom_mask) << 13) | (a & 0x1FFF)]);
        }
        if (0xA000..0xC000).contains(&a) {
            if self.ram_enabled && !ram.is_empty() {
                return Some(ram[self.ram_offset(a, ram.len())]);
            }
            return Some(0xFF);
        }
        None
    }

    pub fn write(&mut self, a: usize, value: u8, ram: &mut [u8]) {
        if a < 0x0400 {
            self.ram_enabled = value & 0x0F == 0x0A;
        } else if a < 0x0800 {
            self.ram_a = (value & 0x07) as usize;
        } else if a < 0x0C00 {
            self.ram_b = (value & 0x07) as usize;
        } else if a < 0x1000 {
            self.flash_enabled = value & 1 != 0;
        } else if a < 0x2000 {
            self.write_enable = value & 1 != 0;
        } else if a < 0x2800 {
            self.bank_a = value;
        } else if a < 0x3000 {
            self.flash_a = value & 0x08 != 0;
        } else if a < 0x3800 {
            self.bank_b = value;
        } else if a < 0x4000 {
            self.flash_b = value & 0x08 != 0;
        } else if a < 0x8000 {
            let (bank, flash) = self.window(a);
            if flash && self.flash_enabled {
                let address = ((bank & 0x7F) as usize) << 13 | (a & 0x1FFF);
                self.flash.write(address, value, self.write_enable);
            }
        } else if (0xA000..0xC000).contains(&a) && self.ram_enabled && !ram.is_empty() {
            let offset = self.ram_offset(a, ram.len());
            ram[offset] = value;
        }
    }

    /// The RAM; and, once the flash is not blank, all of it after the RAM (`MBC6_TAG`).
    pub fn save(&self, ram: &[u8]) -> Vec<u8> {
        let f = &self.flash;
        let blank = !f.protected
            && f.data.iter().all(|&b| b == 0xFF)
            && f.hidden.iter().all(|&b| b == 0xFF);
        if blank {
            return ram.to_vec();
        }
        let mut data = ram.to_vec();
        data.extend_from_slice(&MBC6_TAG);
        data.push(f.protected as u8);
        data.extend_from_slice(&f.hidden);
        data.extend_from_slice(&f.data);
        data
    }
}
