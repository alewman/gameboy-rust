// SPDX-License-Identifier: MIT
//! Bandai's TAMA5 cartridge (gameboy-python `cartridge/tama5.py`; its docs/cartridge.md "TAMA5").
//!
//! One game has it, Game de Hakken!! Tamagotchi - Osutchi to Mesutchi. The TAMA5 is only the chip
//! on the connector; behind it a small processor with its own program (TAMA6) keeps 32 bytes of
//! RAM, a Toshiba TC8521AM clock and a buzzer. No test program checked on it is known and Pan Docs
//! has no page, so nothing here is TEST ROM or DOC. The one source, read for facts only, by the
//! reference:
//!
//! - THREAD: the gbdev forum thread 469, where endrift, skaman, CasualPokePlayer and Lesserkuma
//!   report what they read out of real cartridges (2017-2022): their readings, not ours, and its
//!   authors call it unfinished.
//!
//! What it does not say is marked HYPOTHESIS or STAND-IN where it is decided.
//!
//! Where Rust forced a difference: the reference's `save_state`/`load_state` of the chip are
//! serde, as a part of the board's state (`state.rs`).

use serde::{Deserialize, Serialize};

pub const SECOND_T: u64 = 4_194_304;
pub const RAM_SIZE: usize = 32;

/// the clock's pages; 2 and 3 are free memory
pub const TIMER: usize = 0;
pub const ALARM: usize = 1;
pub const PAGES: usize = 4;
pub const PAGE_SIZE: usize = 13;

/// THREAD: the bits that exist in each register of the two pages; the others read 0
pub const WIRED: [[u8; PAGE_SIZE]; PAGES] = [
    [15, 7, 15, 7, 15, 3, 7, 15, 3, 15, 1, 15, 15],
    [0, 0, 15, 7, 15, 3, 7, 15, 3, 0, 1, 3, 0],
    [15; PAGE_SIZE],
    [15; PAGE_SIZE],
];

/// THREAD: what follows a units digit, and whether it carries, also from $A-$F, which no clock
/// shows but a program can write (minutes, measured by endrift)
pub const UNITS: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 0xB, 6, 0xD, 4, 0xF, 2];
pub const UNITS_CARRY: u16 = 0b1010_1010_0000_0000;
/// the same for a tens digit of minutes: 5 to 0, 6 to 7 and 7 to 2
pub const TENS: [u8; 8] = [1, 2, 3, 4, 5, 0, 7, 2];
pub const TENS_CARRY: u16 = 0b1010_0000;

pub const DAYS: [i32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// The TC8521AM: four pages of 13 nybbles, the time in the first (THREAD unless marked).
///
/// Page 0: seconds, minutes, hours, day of the week, day, month, year, each a units digit and,
/// but for the day of the week, a tens digit. Page 1: the alarm at the same places, the 24-hour
/// switch at $A and the leap year counter at $B (0 in a leap year).
///
/// The time counts the board's own T-cycles, so a run repeats exactly.
///
/// HYPOTHESIS: seconds carry as minutes were measured to; the days of a month, and the leap
/// counter's step at each new year, are the calendar's; the year's two digits both step as a
/// units digit does (Lesserkuma: $F9 goes on to $20, as this gives); power-on is 0:00 on day 1
/// of month 1 of year 0, counting, in 24-hour mode.
/// STAND-INS: no time passes while the console is off, and an alarm does nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clock {
    pub pages: Vec<u8>,
    pub counting: bool,
    pub alarm_on: bool,
    /// the T-cycle count reached
    pub now: u64,
    /// T-cycles into the running second
    pub phase: u64,
}

impl Default for Clock {
    fn default() -> Clock {
        Clock::new()
    }
}

impl Clock {
    pub fn new() -> Clock {
        let mut pages = vec![0u8; PAGES * PAGE_SIZE];
        pages[7] = 1;
        pages[9] = 1;
        pages[PAGE_SIZE + 0xA] = 1;
        Clock {
            pages,
            counting: true,
            alarm_on: false,
            now: 0,
            phase: 0,
        }
    }

    /// Bring the time up to `t`. A `t` below the last one is a new power-on (the board counts
    /// from 0 again): the clock goes on from where it was. As for a HuC3, a host that moves one
    /// cartridge object to another board calls this with the old board's `t` first.
    pub fn tick_to(&mut self, t: u64) {
        let passed = if t >= self.now { t - self.now } else { t };
        self.now = t;
        if self.counting {
            let total = self.phase + passed;
            let seconds = total / SECOND_T;
            self.phase = total % SECOND_T;
            for _ in 0..seconds {
                self.second();
            }
        }
    }

    pub fn read(&self, page: usize, register: usize) -> u8 {
        if register < PAGE_SIZE {
            self.pages[page * PAGE_SIZE + register]
        } else {
            0
        }
    }

    pub fn write(&mut self, page: usize, register: usize, value: u8) {
        if register < PAGE_SIZE {
            // $D-$F, the shared ones: TAMA6 lets no direct write through
            self.pages[page * PAGE_SIZE + register] = value & WIRED[page][register];
        }
    }

    /// One more on the two digits at `at`; true when the tens digit carries.
    fn step(&mut self, at: usize, tens: &[u8], carries: u16) -> bool {
        let p = &mut self.pages;
        let units = p[at];
        p[at] = UNITS[units as usize];
        if (UNITS_CARRY >> units) & 1 == 0 {
            return false;
        }
        let digit = p[at + 1];
        p[at + 1] = tens[digit as usize];
        (carries >> digit) & 1 != 0
    }

    fn second(&mut self) {
        if self.step(0, &TENS, TENS_CARRY) && self.step(2, &TENS, TENS_CARRY) && self.next_hour() {
            self.day();
        }
    }

    /// 0-23 (THREAD: in 12-hour mode bit 1 of the tens digit is PM).
    pub fn hour(&self) -> i32 {
        let p = &self.pages;
        if p[PAGE_SIZE + 0xA] != 0 {
            p[4] as i32 + 10 * p[5] as i32
        } else {
            (p[4] as i32 + 10 * (p[5] as i32 & 1)) % 12 + 12 * (p[5] as i32 >> 1)
        }
    }

    pub fn put_hour(&mut self, hour: i32) {
        let (mut tens, units);
        if self.pages[PAGE_SIZE + 0xA] != 0 {
            tens = hour / 10;
            units = hour % 10;
        } else {
            // HYPOTHESIS: 0:00 and 12:00 show 12
            let h12 = if hour % 12 != 0 { hour % 12 } else { 12 };
            tens = h12 / 10;
            units = h12 % 10;
            tens |= (hour / 12) << 1;
        }
        self.pages[4] = units as u8;
        self.pages[5] = tens as u8;
    }

    fn next_hour(&mut self) -> bool {
        let hour = self.hour() + 1;
        self.put_hour(if hour < 24 { hour } else { 0 });
        hour >= 24
    }

    fn day(&mut self) {
        let (dow, mut day, mut month, leap) = {
            let p = &self.pages;
            (
                (p[6] + 1) % 7,
                p[7] as i32 + 10 * p[8] as i32 + 1,
                p[9] as i32 + 10 * p[10] as i32,
                p[PAGE_SIZE + 0xB] == 0,
            )
        };
        let days = if month == 2 && leap {
            29
        } else if (1..=12).contains(&month) {
            DAYS[(month - 1) as usize]
        } else {
            31
        };
        let mut new_year = false;
        if day > days {
            day = 1;
            month += 1;
            if month > 12 {
                month = 1;
                self.pages[PAGE_SIZE + 0xB] = (self.pages[PAGE_SIZE + 0xB] + 1) & 3;
                new_year = true;
            }
        }
        self.pages[6] = dow;
        if new_year {
            self.step(0xB, &UNITS, 0);
        }
        self.pages[7] = (day % 10) as u8;
        self.pages[8] = (day / 10) as u8;
        self.pages[9] = (month % 10) as u8;
        self.pages[10] = (month / 10) as u8;
    }
}

/// what follows the 32 bytes of RAM in a save: a tag, two switches, the 52 nybbles of the clock,
/// and the T-cycles into the running second. This repository's own layout.
pub const TAMA5_TAG: [u8; 8] = *b"TAMA5\x01\0\0";
pub const TAMA5_TRAILER: usize = TAMA5_TAG.len() + 1 + PAGES * PAGE_SIZE + 4;

/// TAMA5 and the processor behind it (THREAD unless marked).
///
/// $A001 takes a register's number and $A000 its nybble: $0-$1 the ROM bank (5 bits), $4-$5 the
/// data in, $6-$7 the command, $C-$D the data out; low nybble first but for $6-$7. $A must be
/// chosen once before anything else answers, and reads $1 when the processor is ready. Bits 4-7
/// of a read are not connected and read 1. A write to $7 runs the command: $00-$1F stores the
/// byte in RAM, $20-$3F fetches one, $40-$6F are the processor's own, $70-$7F come back as they
/// are, and $80-$BF reach the clock's registers (command bit 0 reads, bits 1-2 are the page, the
/// register is in $4 and the value in $5).
///
/// HYPOTHESIS: bit 0 of the address counts and no other ($A000 and $A001 up to $BFFF); a write
/// before $A is chosen is lost; registers with no meaning read $F; power-on is ROM bank 0;
/// commands with no known answer leave the data out as it was.
/// STAND-INS, each of which a real cartridge does otherwise: a command takes no time, so $A
/// always reads ready; the processor keeps no copy of the hours and minutes of its own (THREAD:
/// it does, and goes on giving the old ones after a direct write to the clock); no buzzer is
/// heard; command $43, seen in use, does nothing; before $A is chosen reads are $F0 (THREAD: $F0
/// and $FF by turns).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tama5 {
    pub rom_mask: usize,
    pub romb: u8,
    pub register: u8,
    pub unlocked: bool,
    pub data_in: u8,
    pub command: u8,
    pub data_out: u8,
    pub clock: Clock,
}

impl Tama5 {
    pub fn new(rom_mask: usize) -> Tama5 {
        Tama5 {
            rom_mask,
            romb: 0,
            register: 0,
            unlocked: false,
            data_in: 0,
            command: 0,
            data_out: 0,
            clock: Clock::new(),
        }
    }

    pub fn tick_to(&mut self, t: u64) {
        self.clock.tick_to(t);
    }

    pub fn read(&self, a: usize, rom: &[u8]) -> Option<u8> {
        if a < 0x4000 {
            return Some(rom[a]);
        }
        if a < 0x8000 {
            return Some(rom[((self.romb as usize & self.rom_mask) << 14) | (a & 0x3FFF)]);
        }
        if (0xA000..0xC000).contains(&a) {
            if !self.unlocked {
                return Some(0xF0);
            }
            if a & 1 != 0 {
                return Some(0xFF);
            }
            return Some(match self.register {
                0xA => 0xF1,
                0xC => 0xF0 | self.data_out & 0x0F,
                0xD => 0xF0 | self.data_out >> 4,
                _ => 0xFF,
            });
        }
        None
    }

    pub fn write(&mut self, a: usize, value: u8, t: u64, ram: &mut [u8]) {
        if !(0xA000..0xC000).contains(&a) {
            return;
        }
        if a & 1 != 0 {
            self.register = value & 0x0F;
            if self.register == 0xA {
                self.unlocked = true;
            }
            return;
        }
        if !self.unlocked {
            return;
        }
        let nybble = value & 0x0F;
        match self.register {
            0x0 => self.romb = self.romb & 0x10 | nybble,
            0x1 => self.romb = self.romb & 0x0F | (nybble & 1) << 4,
            0x4 => self.data_in = self.data_in & 0xF0 | nybble,
            0x5 => self.data_in = self.data_in & 0x0F | nybble << 4,
            0x6 => self.command = self.command & 0x0F | nybble << 4,
            0x7 => {
                self.command = self.command & 0xF0 | nybble;
                self.clock.tick_to(t);
                self.execute(ram);
            }
            _ => {}
        }
    }

    fn execute(&mut self, ram: &mut [u8]) {
        let command = self.command;
        if command < 0x20 {
            ram[command as usize] = self.data_in;
        } else if command < 0x40 {
            self.data_out = ram[(command & 0x1F) as usize];
        } else if command < 0x70 {
            self.processor(command);
        } else if command < 0x80 {
            self.data_out = command;
        } else if command < 0xC0 {
            let page = ((command >> 1) & 3) as usize;
            let register = (self.data_in & 0x0F) as usize;
            if command & 1 != 0 {
                self.data_out = self.clock.read(page, register);
            } else {
                self.clock.write(page, register, self.data_in >> 4);
            }
        }
    }

    /// TAMA6's own commands; values are two decimal digits.
    fn processor(&mut self, command: u8) {
        let units = self.data_in & 0x0F;
        let tens = self.data_in >> 4;
        match command {
            0x40 => self.clock.counting = false,
            0x41 => {
                self.clock.counting = true;
                self.clock.phase = 0; // HYPOTHESIS: the part of a second too
                self.clock.pages[0] = 0;
                self.clock.pages[1] = 0;
            }
            0x44 => {
                self.clock.write(TIMER, 2, units);
                self.clock.write(TIMER, 3, tens);
            }
            0x45 => {
                // HYPOTHESIS: hours are 0-23 here in either mode
                self.clock.put_hour((units as i32 + 10 * tens as i32) % 24);
            }
            0x46 => self.data_out = self.clock.pages[2] | self.clock.pages[3] << 4,
            0x47 => {
                let hour = self.clock.hour();
                self.data_out = (hour % 10) as u8 | ((hour / 10) as u8) << 4;
            }
            0x50 => self.clock.alarm_on = false,
            0x51 => self.clock.alarm_on = true,
            _ => {}
        }
    }

    /// The RAM, then the clock (`TAMA5_TAG`), as of the last `tick_to`.
    pub fn save(&self, ram: &[u8]) -> Vec<u8> {
        let clock = &self.clock;
        let switches = clock.counting as u8 | (clock.alarm_on as u8) << 1;
        let mut out = ram.to_vec();
        out.extend_from_slice(&TAMA5_TAG);
        out.push(switches);
        out.extend_from_slice(&clock.pages);
        out.extend_from_slice(&(clock.phase as u32).to_le_bytes());
        out
    }
}
