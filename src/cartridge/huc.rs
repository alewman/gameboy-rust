// SPDX-License-Identifier: MIT
//! Hudson's cartridge chips, HuC1 and HuC3 (gameboy-python `cartridge/huc.py`; its
//! docs/cartridge.md "HuC1 and HuC3").
//!
//! No test program checked on these chips is known, so nothing here is TEST ROM. Two sources, both
//! read for facts only, by the reference:
//!
//! - DOC: Pan Docs HuC1.md (after jrra, 2015) and HuC3.md.
//! - THREAD: the gbdev forum thread 744 that Pan Docs cites, where endrift, CasualPokePlayer,
//!   sfiera and cuavas report what they read out of real HuC3 cartridges (2020-2024): their
//!   readings, not ours.
//!
//! What neither says is marked HYPOTHESIS or STAND-IN where it is decided.
//!
//! Where Rust forced a difference: the ROM and the RAM belong to `Cartridge`, so `read` and
//! `write` are handed them; the reference's `save_state`/`load_state` of a chip are serde, as a
//! part of the board's state (`state.rs`).

use serde::{Deserialize, Serialize};

/// T-cycles in a minute of the board's count (4.194304 MHz)
pub const MINUTE_T: u64 = 60 * 4_194_304;
pub const MINUTES_PER_DAY: i64 = 1440;
/// the day counter is three nybbles (DOC): the clock's whole range in minutes
pub const CLOCK_RANGE: i64 = 4096 * MINUTES_PER_DAY;

/// HuC1: banks and an infrared port (DOC, all of it unless marked).
///
/// $0000-$1FFF selects what $A000-$BFFF shows: $0E the infrared register, anything else the RAM,
/// which has no write protection. $2000-$3FFF is the ROM bank (6 bits), $4000-$5FFF the RAM bank
/// (2 bits), and $6000-$7FFF does nothing. The infrared register reads $C1 when the receiver sees
/// light and $C0 when it does not; bit 0 of a write drives the transmitter.
///
/// HYPOTHESIS: ROM bank 0 stays 0 at $4000 (the documents do not say that it reads as 1, as an
/// MBC1's does), and power-on is RAM mode, ROM bank 1, RAM bank 0.
/// STAND-IN: nothing is on the other side of the infrared port, so `light` stays false.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Huc1 {
    pub rom_mask: usize,
    pub ir_mode: bool,
    pub romb: usize,
    pub ramb: usize,
    /// what the cartridge sends
    pub ir_led: bool,
    /// what it sees
    pub light: bool,
}

impl Huc1 {
    pub fn new(rom_mask: usize) -> Huc1 {
        Huc1 {
            rom_mask,
            ir_mode: false,
            romb: 1,
            ramb: 0,
            ir_led: false,
            light: false,
        }
    }

    pub fn read(&self, a: usize, rom: &[u8], ram: &[u8]) -> Option<u8> {
        if a < 0x4000 {
            return Some(rom[a]);
        }
        if a < 0x8000 {
            return Some(rom[((self.romb & self.rom_mask) << 14) | (a & 0x3FFF)]);
        }
        if (0xA000..0xC000).contains(&a) {
            if self.ir_mode {
                return Some(0xC0 | self.light as u8);
            }
            if !ram.is_empty() {
                return Some(ram[((self.ramb << 13) | (a & 0x1FFF)) % ram.len()]);
            }
            return Some(0xFF);
        }
        None
    }

    pub fn write(&mut self, a: usize, value: u8, ram: &mut [u8]) {
        if a < 0x2000 {
            self.ir_mode = value == 0x0E;
        } else if a < 0x4000 {
            self.romb = (value & 0x3F) as usize;
        } else if a < 0x6000 {
            self.ramb = (value & 0x03) as usize;
        } else if (0xA000..0xC000).contains(&a) {
            if self.ir_mode {
                self.ir_led = value & 1 != 0;
            } else if !ram.is_empty() {
                let n = ram.len();
                ram[((self.ramb << 13) | (a & 0x1FFF)) % n] = value;
            }
        }
    }
}

/// what follows the RAM in a HuC3 save: a tag, the 256 nybbles two to a byte (low one first), and
/// the T-cycles into the running minute. The reference's own layout, not another emulator's.
pub const HUC3_TAG: [u8; 8] = *b"HuC3\x01\0\0\0";
pub const HUC3_TRAILER: usize = HUC3_TAG.len() + 128 + 4;

/// HuC3: banks, infrared, and a small processor that keeps the time and plays tones.
///
/// $0000-$1FFF, low four bits, selects what $A000-$BFFF shows (DOC): $0 the RAM, read only; $A the
/// RAM; $B command and argument; $C command and response; $D the semaphore; $E infrared; the rest
/// nothing ($FF). $2000-$3FFF is the ROM bank (7 bits; 0 is allowed), $4000-$5FFF the RAM bank (2
/// bits), $6000-$7FFF does nothing. In a register, bit 7 is not connected and reads 1.
///
/// A command waits in $B (bits 6-4 the command, 3-0 the argument) until a write to $D with bit 0
/// clear runs it. The processor's 256 nybbles are `memory`: the clock is at $10-$15 (three nybbles
/// of minutes in the day, three of days, low first) and is copied to and from $00-$05.
///
/// The clock counts the board's own T-cycles, so a run repeats exactly.
///
/// STAND-INS, each of which a real cartridge does otherwise:
/// - a command takes no time, so the semaphore always reads ready (THREAD: a short wait that
///   varies, and a long one while a tone plays);
/// - no tone is heard: `tone` and `tones` record what was asked for, and nothing else happens;
/// - an alarm in $20-$FF that comes due does nothing (THREAD: it rings with the console off, or
///   with $07 set to 1);
/// - time does not pass while the console is off;
/// - nothing is on the other side of the infrared port, so `light` stays false;
/// - the read-only nybbles $08-$1F are 0 but for the clock and the four that never change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Huc3 {
    pub rom_mask: usize,
    pub mode: u8,
    pub romb: usize,
    pub ramb: usize,
    pub ir_led: bool,
    pub light: bool,
    // the processor's side
    /// as written to $B, 7 bits
    pub command: u8,
    /// 4 bits
    pub response: u8,
    /// the access address
    pub index: u8,
    /// 256 nybbles, one to a byte
    pub memory: Vec<u8>,
    /// one of the two commands that start a tone has been given
    pub tone_armed: bool,
    /// the last tone started: ($26, $27)
    pub tone: Option<(u8, u8)>,
    /// how many were started
    pub tones: u64,
    /// the T-cycle count the clock has reached
    pub now: u64,
    /// T-cycles into the running minute
    pub phase: u64,
}

impl Huc3 {
    pub fn new(rom_mask: usize) -> Huc3 {
        let mut memory = vec![0u8; 256];
        memory[0x09] = 1; // THREAD: $08-$09 always read 0, 1 and $1E-$1F always $E, 1
        memory[0x1E] = 0xE;
        memory[0x1F] = 1;
        Huc3 {
            rom_mask,
            // HYPOTHESIS: power-on selects the RAM read only, ROM bank 1, RAM bank 0
            mode: 0,
            romb: 1,
            ramb: 0,
            ir_led: false,
            light: false,
            command: 0,
            response: 0,
            index: 0,
            memory,
            tone_armed: false,
            tone: None,
            tones: 0,
            now: 0,
            phase: 0,
        }
    }

    // ----- the clock ----------------------------------------------------------------------

    /// Three nybbles, the low one first.
    fn get(&self, start: usize) -> i64 {
        let m = &self.memory;
        m[start] as i64 | (m[start + 1] as i64) << 4 | (m[start + 2] as i64) << 8
    }

    fn put(&mut self, start: usize, value: i64) {
        for i in 0..3 {
            self.memory[start + i] = (value >> (4 * i) & 0x0F) as u8;
        }
    }

    pub fn clock_minutes(&self) -> i64 {
        self.get(0x13) * MINUTES_PER_DAY + self.get(0x10)
    }

    /// Bring the clock up to `t`. A `t` below the last one is a new power-on (the board counts
    /// from 0 again): the clock goes on from where it was.
    pub fn tick_to(&mut self, t: u64) {
        self.phase += if t >= self.now { t - self.now } else { t };
        self.now = t;
        if self.phase >= MINUTE_T {
            let minutes = (self.phase / MINUTE_T) as i64;
            self.phase %= MINUTE_T;
            let total = (self.clock_minutes() + minutes) % CLOCK_RANGE;
            self.put(0x10, total % MINUTES_PER_DAY);
            self.put(0x13, total / MINUTES_PER_DAY);
        }
    }

    /// Extended command 1: $00-$05 to the clock, and the event time at $58-$5D moved by as much,
    /// so that the time left until it stays the same (DOC).
    ///
    /// THREAD: it does nothing unless $06 is 1 and $07 is 0, and it clears $06. HYPOTHESIS: the
    /// running minute is not restarted, and bit 3 of $5A, which THREAD found to end the list of
    /// alarms and not to be part of the time, is left alone.
    fn set_clock(&mut self) {
        if self.memory[0x06] != 1 || self.memory[0x07] != 0 {
            return;
        }
        self.memory[0x06] = 0;
        let before = self.clock_minutes();
        self.memory.copy_within(0x00..0x06, 0x10);
        let moved = self.clock_minutes() - before;
        let minutes = self.get(0x58);
        let mut event = self.get(0x5B) * MINUTES_PER_DAY + (minutes & 0x7FF) + moved;
        event = event.rem_euclid(CLOCK_RANGE);
        self.put(0x58, (event % MINUTES_PER_DAY) | (minutes & 0x800));
        self.put(0x5B, event / MINUTES_PER_DAY);
    }

    // ----- the commands -------------------------------------------------------------------

    fn execute(&mut self, t: u64) {
        self.tick_to(t);
        let (command, argument) = (self.command >> 4, self.command & 0x0F);
        match command {
            // read (THREAD: 0 and 2 are 1 and 3 without the increment)
            0 | 1 => self.response = self.memory[self.index as usize],
            // write
            2 | 3 => {
                if self.index == 0x07 {
                    self.memory[0x07] = argument & 1; // THREAD: one bit is there
                } else if !(0x08..0x20).contains(&self.index) {
                    // THREAD: $08-$1F are read only
                    self.memory[self.index as usize] = argument;
                }
            }
            4 => self.index = self.index & 0xF0 | argument,
            5 => self.index = self.index & 0x0F | argument << 4,
            6 => self.extended(argument),
            _ => {} // 7: THREAD: no effect seen
        }
        if command == 1 || command == 3 {
            self.index = self.index.wrapping_add(1);
        }
    }

    fn extended(&mut self, argument: u8) {
        // HYPOTHESIS: another extended command between the two of a tone starts the pair again
        let armed = std::mem::replace(&mut self.tone_armed, false);
        if argument == 0 {
            // the clock to $00-$05 (THREAD: $06 and $07 are left alone)
            self.memory.copy_within(0x10..0x16, 0x00);
        } else if argument == 1 {
            self.set_clock();
        } else if argument == 2 {
            // "some kind of status request": the games wait for 1 (DOC)
            self.response = 1;
        } else if argument == 0x0E {
            // the second of two starts the tone in $26-$27 (DOC)
            if !armed {
                self.tone_armed = true;
            } else if self.memory[0x27] != 0 {
                // 1 a built-in tone, 2 and up data in this memory (THREAD)
                self.tone = Some((self.memory[0x26], self.memory[0x27]));
                self.tones += 1;
                self.memory[0x00..0x07].fill(0); // THREAD: a tone clears $00-$06
            }
        }
    }

    // ----- the bus ------------------------------------------------------------------------

    pub fn read(&self, a: usize, rom: &[u8], ram: &[u8]) -> Option<u8> {
        if a < 0x4000 {
            return Some(rom[a]);
        }
        if a < 0x8000 {
            return Some(rom[((self.romb & self.rom_mask) << 14) | (a & 0x3FFF)]);
        }
        if (0xA000..0xC000).contains(&a) {
            let mode = self.mode;
            if mode == 0x0 || mode == 0xA {
                if !ram.is_empty() {
                    return Some(ram[((self.ramb << 13) | (a & 0x1FFF)) % ram.len()]);
                }
                return Some(0xFF);
            }
            // THREAD: $D shows $B's bits 2-6 with bit 1 high; $E shows $C's bits 2-6
            if mode == 0xB {
                return Some(0x80 | self.command);
            }
            let shown = 0x80 | self.command & 0x70 | self.response;
            if mode == 0xC {
                return Some(shown);
            }
            if mode == 0xD {
                return Some(0x83 | self.command & 0x7C);
            }
            if mode == 0xE {
                return Some(shown & 0xFC | self.light as u8);
            }
            return Some(0xFF);
        }
        None
    }

    pub fn write(&mut self, a: usize, value: u8, t: u64, ram: &mut [u8]) {
        if a < 0x2000 {
            self.mode = value & 0x0F;
        } else if a < 0x4000 {
            self.romb = (value & 0x7F) as usize;
        } else if a < 0x6000 {
            self.ramb = (value & 0x03) as usize;
        } else if (0xA000..0xC000).contains(&a) {
            if self.mode == 0xA {
                if !ram.is_empty() {
                    let n = ram.len();
                    ram[((self.ramb << 13) | (a & 0x1FFF)) % n] = value;
                }
            } else if self.mode == 0xB {
                self.command = value & 0x7F;
            } else if self.mode == 0xD {
                if value & 1 == 0 {
                    self.execute(t);
                }
            } else if self.mode == 0xE {
                self.ir_led = value & 1 != 0;
            }
        }
    }

    // ----- persistence --------------------------------------------------------------------

    /// What follows the RAM in a save: the processor's memory and the running minute
    /// ([`HUC3_TAG`]), as of the last `tick_to`.
    pub fn trailer(&self) -> Vec<u8> {
        let mut out = HUC3_TAG.to_vec();
        let (pairs, _) = self.memory.as_chunks::<2>();
        out.extend(pairs.iter().map(|m| m[0] | m[1] << 4));
        out.extend_from_slice(&(self.phase as u32).to_le_bytes());
        out
    }

    /// The trailer of a save of this class; anything else is bare RAM (the clock then starts from
    /// day 0).
    pub fn load_trailer(&mut self, trailer: &[u8]) {
        if trailer.len() == HUC3_TRAILER && trailer.starts_with(&HUC3_TAG) {
            let packed = &trailer[HUC3_TAG.len()..HUC3_TRAILER - 4];
            for (i, b) in packed.iter().enumerate() {
                self.memory[2 * i] = b & 0x0F;
                self.memory[2 * i + 1] = b >> 4;
            }
            let phase = &trailer[HUC3_TRAILER - 4..HUC3_TRAILER];
            self.phase = u32::from_le_bytes(phase.try_into().unwrap()) as u64 % MINUTE_T;
        }
    }
}
