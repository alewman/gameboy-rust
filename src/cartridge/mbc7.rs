// SPDX-License-Identifier: MIT
//! MBC7: a tilt sensor and a serial EEPROM in place of RAM (gameboy-python `cartridge/mbc7.py`;
//! its docs/cartridge.md "MBC7").
//!
//! No test program checked on this chip is known, so nothing here is TEST ROM. The sources, all
//! read for facts only, by the reference:
//!
//! - DOC: Pan Docs `MBC7.md`, and Microchip's data sheet DS21712C for the 93LC56 and 93LC66.
//! - THREAD: the gbdev forum thread 448 that Pan Docs cites, where endrift, Tauwasser, skaman and
//!   bbbbbr report what they found on real cartridges (2017-2025): their readings, not ours.
//!
//! What none of them says is marked HYPOTHESIS or STAND-IN where it is decided.
//!
//! Where Rust forced a difference: the reference's `ram` and the EEPROM's `data` are one object;
//! here there is one buffer, `Cartridge::ram`, handed to the EEPROM's methods (the header says
//! 0 bytes of RAM: the size comes from the ROM's). The chip's `save_state`/`load_state` are
//! serde, as part of the board's state (`state.rs`).

use serde::{Deserialize, Serialize};

/// 4.194304 MHz
pub const T_PER_MS: u64 = 4194;
/// how long programming takes, the data sheet's typical times: a word, ERAL, WRAL
pub const WORD_T: u64 = 4 * T_PER_MS;
pub const ERASE_ALL_T: u64 = 8 * T_PER_MS;
pub const WRITE_ALL_T: u64 = 16 * T_PER_MS;

pub const IDLE: u8 = 0;
pub const COMMAND: u8 = 1;
pub const DATA: u8 = 2;
pub const READING: u8 = 3;
pub const LOADED: u8 = 4;

/// A 93LC56 (128 words) or 93LC66 (256 words) wired for 16-bit words (DOC, the data sheet,
/// unless marked).
///
/// CS, CLK and DI are pins the CPU drives; an instruction is shifted in on CLK's rising edges
/// while CS is high: a start bit 1, two bits of opcode, eight of address (the 93LC56 ignores the
/// top one), then 16 of data for WRITE and WRAL. READ shifts a 0 and then the word out, high bit
/// first, and goes on with the next word for as long as it is clocked. The other instructions
/// that change the memory start when CS falls, take milliseconds, and need EWEN first; with CS
/// high again, DO is 0 until they are done. An instruction cut short does nothing.
///
/// DO floats at other times. HYPOTHESIS: it then reads 1, as if pulled up (THREAD: a game waits
/// for a 1 there after raising CS).
/// HYPOTHESIS: clocks while the chip is busy are lost; clocks after the last data bit, before CS
/// falls, do not cancel the write (the data sheet forbids them).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Eeprom {
    pub cs: bool,
    pub clk: bool,
    pub di: bool,
    pub phase: u8,
    /// the bits taken in, or the word going out
    pub shift: u32,
    /// how many of them
    pub count: u8,
    /// the instruction (10 bits) being carried out
    pub pending: u32,
    /// EWEN given; off at power-on
    pub enabled: bool,
    pub busy_from: u64,
    pub busy_until: u64,
}

impl Default for Eeprom {
    fn default() -> Eeprom {
        Eeprom::new()
    }
}

impl Eeprom {
    pub fn new() -> Eeprom {
        Eeprom {
            cs: false,
            clk: false,
            di: false,
            phase: IDLE,
            shift: 0,
            count: 0,
            pending: 0,
            enabled: false,
            busy_from: 0,
            busy_until: 0,
        }
    }

    fn word(data: &[u8], index: u32) -> u32 {
        let words = (data.len() / 2) as u32;
        let at = (index % words) as usize * 2;
        data[at] as u32 | (data[at + 1] as u32) << 8
    }

    fn store(data: &mut [u8], index: u32, value: u32) {
        let words = (data.len() / 2) as u32;
        let at = (index % words) as usize * 2;
        data[at] = (value & 0xFF) as u8;
        data[at + 1] = (value >> 8) as u8;
    }

    /// A new power-on counts from 0 again.
    pub fn busy(&self, t: u64) -> bool {
        self.busy_from <= t && t < self.busy_until
    }

    /// Set the three input pins.
    pub fn drive(&mut self, cs: bool, clk: bool, di: bool, t: u64, data: &mut [u8]) {
        if !cs {
            if self.phase == LOADED && self.enabled {
                self.program(t, data);
            }
            self.phase = IDLE;
        } else if self.cs && clk && !self.clk && !self.busy(t) {
            self.clock(di, data);
        }
        self.cs = cs;
        self.clk = clk;
        self.di = di;
    }

    /// The DO pin.
    pub fn output(&self, t: u64) -> u8 {
        if !self.cs {
            return 1;
        }
        if self.phase == READING {
            // before the first clock of the word: the dummy 0
            return if self.count != 0 {
                (self.shift >> (16 - self.count)) as u8 & 1
            } else {
                0
            };
        }
        if self.busy(t) {
            0
        } else {
            1
        }
    }

    fn clock(&mut self, di: bool, data: &[u8]) {
        if self.phase == IDLE {
            if di {
                // the start bit
                self.phase = COMMAND;
                self.shift = 0;
                self.count = 0;
            }
        } else if self.phase == READING {
            if self.count == 16 {
                self.pending += 1; // the next word follows without a gap
                self.shift = Self::word(data, self.pending);
                self.count = 0;
            }
            self.count += 1;
        } else if self.phase == COMMAND || self.phase == DATA {
            self.shift = self.shift << 1 | di as u32;
            self.count += 1;
            if self.phase == DATA && self.count == 16 {
                self.phase = LOADED;
            } else if self.phase == COMMAND && self.count == 10 {
                let command = self.shift;
                self.decode(command, data);
            }
        }
    }

    fn decode(&mut self, command: u32, data: &[u8]) {
        self.pending = command;
        let (opcode, wide) = (command >> 8, command >> 6);
        self.shift = 0;
        self.count = 0;
        if opcode == 2 {
            // READ
            self.pending = command & 0xFF;
            self.phase = READING;
            self.shift = Self::word(data, self.pending);
        } else if opcode == 1 || wide == 1 {
            // WRITE, WRAL
            self.phase = DATA;
        } else if opcode == 3 || wide == 2 {
            // ERASE, ERAL
            self.phase = LOADED;
            self.shift = 0xFFFF;
        } else {
            // EWEN, EWDS: done at once
            self.enabled = wide == 3;
            self.phase = IDLE;
        }
    }

    fn program(&mut self, t: u64, data: &mut [u8]) {
        let took = if self.pending >> 8 != 0 {
            Self::store(data, self.pending & 0xFF, self.shift);
            WORD_T
        } else {
            for index in 0..(data.len() / 2) as u32 {
                Self::store(data, index, self.shift);
            }
            if self.pending >> 6 == 1 {
                WRITE_ALL_T
            } else {
                ERASE_ALL_T
            }
        };
        self.busy_from = t;
        self.busy_until = t + took;
    }
}

/// what the sensor reads lying flat, and how much 1 g of gravity adds or takes away (DOC)
pub const LEVEL: i32 = 0x81D0;
pub const GRAVITY: i32 = 0x70;
pub const ERASED: u16 = 0x8000;

/// MBC7 (DOC unless marked).
///
/// $0000-$1FFF takes $0A and $4000-$5FFF takes $40 to switch on the registers at $A000-$AFFF
/// (anything else switches them off); $2000-$3FFF is the ROM bank, 7 bits. The registers are
/// chosen by address bits 4-7: $0 and $1 latch the sensor ($55 to $0 erases, then $AA to $1 takes
/// one sample, which stays until the next $55), $2-$3 its X, $4-$5 its Y (low byte first), $6
/// reads 0, $8 is the EEPROM's pins: bit 7 CS, 6 CLK, 1 DI, 0 DO (THREAD: the three inputs read
/// back). The rest and $B000-$BFFF read $FF.
///
/// `tilt_x` and `tilt_y` are the input: whole counts of the sensor, 0 lying flat, `GRAVITY`
/// for 1 g, positive tilted to the right and up (away from the player). X falls to the right and
/// Y rises to the top.
///
/// HYPOTHESIS: ROM bank 0 stays 0 at $4000 (Pan Docs: "needs confirmation"); power-on is bank 1
/// with the registers off; bits 2-5 of the EEPROM register read 0.
/// STAND-INS: a sample has no noise, however soon the CPU halts after the latch (DOC: it needs 1.2
/// ms of the cartridge's clock). The header's type byte promises a rumble motor; no document
/// gives it a register, and there is none here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mbc7 {
    pub rom_mask: usize,
    pub enable1: bool,
    pub enable2: bool,
    pub romb: usize,
    pub latched: bool,
    pub x: u16,
    pub y: u16,
    pub tilt_x: i32,
    pub tilt_y: i32,
    pub eeprom: Eeprom,
}

impl Mbc7 {
    pub fn new(rom_mask: usize) -> Mbc7 {
        Mbc7 {
            rom_mask,
            enable1: false,
            enable2: false,
            romb: 1,
            latched: false,
            x: ERASED,
            y: ERASED,
            tilt_x: 0,
            tilt_y: 0,
            eeprom: Eeprom::new(),
        }
    }

    pub fn read(&self, a: usize, t: u64, rom: &[u8]) -> Option<u8> {
        if a < 0x4000 {
            return Some(rom[a]);
        }
        if a < 0x8000 {
            return Some(rom[((self.romb & self.rom_mask) << 14) | (a & 0x3FFF)]);
        }
        if (0xA000..0xC000).contains(&a) {
            if a >= 0xB000 || !(self.enable1 && self.enable2) {
                return Some(0xFF);
            }
            let register = (a >> 4) & 0x0F;
            return Some(match register {
                2 => self.x as u8,
                3 => (self.x >> 8) as u8,
                4 => self.y as u8,
                5 => (self.y >> 8) as u8,
                6 => 0x00,
                8 => {
                    let e = &self.eeprom;
                    (e.cs as u8) << 7 | (e.clk as u8) << 6 | (e.di as u8) << 1 | e.output(t)
                }
                _ => 0xFF,
            });
        }
        None
    }

    pub fn write(&mut self, a: usize, value: u8, t: u64, ram: &mut [u8]) {
        if a < 0x2000 {
            self.enable1 = value == 0x0A;
        } else if a < 0x4000 {
            self.romb = (value & 0x7F) as usize;
        } else if a < 0x6000 {
            self.enable2 = value == 0x40;
        } else if (0xA000..0xB000).contains(&a) && self.enable1 && self.enable2 {
            let register = (a >> 4) & 0x0F;
            if register == 0 {
                if value == 0x55 {
                    self.latched = false;
                    self.x = ERASED;
                    self.y = ERASED;
                }
            } else if register == 1 {
                if value == 0xAA && !self.latched {
                    self.latched = true;
                    self.x = (LEVEL - self.tilt_x) as u16;
                    self.y = (LEVEL + self.tilt_y) as u16;
                }
            } else if register == 8 {
                self.eeprom.drive(
                    value & 0x80 != 0,
                    value & 0x40 != 0,
                    value & 0x02 != 0,
                    t,
                    ram,
                );
            }
        }
    }
}
