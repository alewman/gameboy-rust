// SPDX-License-Identifier: MIT
//! Boards for the tests that need no ROM file: an image made here, time in M-cycles, and random
//! data (gameboy-python `tests/boards.py`). The reference's tests reach into the board with
//! `_store`, which takes no time and is private here: these write as the CPU does, in an M-cycle.
//!
//! A test marked `#[ignore = "waits for the carry of ..."]` fails on this board and passes on the
//! reference, which has been mended there; when the carry comes, its mark goes.
#![allow(dead_code)] // no test file uses all of it

use gameboy_rust::board::IrqCtx;
use gameboy_rust::{load_cartridge, machine, Clock, GameBoy};
use sm83::Bus;

/// The three register maps there are, as (name, machine, the header's $0143): a DMG, a Color, and
/// a Color running a DMG game.
pub const MAPS: [(&str, &str, u8); 3] = [
    ("dmg", "dmg", 0),
    ("cgb", "cgb", 0x80),
    ("compat", "cgb", 0),
];

pub const LOOP: [u8; 2] = [0x18, 0xFE]; // jr to itself

/// 32 KiB with `program` at $0150 and the header bytes a board looks at.
pub fn image(program: &[u8], kind: u8, cgb: u8, ram: u8) -> Vec<u8> {
    let mut rom = vec![0u8; 0x8000];
    rom[0x100..0x103].copy_from_slice(&[0xC3, 0x50, 0x01]); // jp $0150
    rom[0x150..0x150 + program.len()].copy_from_slice(program);
    (rom[0x143], rom[0x147], rom[0x149]) = (cgb, kind, ram);
    rom
}

/// `rom` on `machine_key`, after its skip-boot.
pub fn power_on(rom: &[u8], machine_key: &str) -> GameBoy {
    let cart = load_cartridge(rom, Clock::Board).unwrap();
    GameBoy::new(cart, machine(machine_key).unwrap(), None).unwrap()
}

/// A board that loops, on one of `MAPS`, or on a machine by its own name.
pub fn board(name: &str) -> GameBoy {
    let (key, cgb) = MAPS
        .iter()
        .find(|m| m.0 == name)
        .map_or((name, 0), |m| (m.1, m.2));
    power_on(&image(&LOOP, 0, cgb, 0), key)
}

/// The same with the LCD off and nothing requested.
pub fn quiet(name: &str) -> GameBoy {
    let mut gb = board(name);
    write(&mut gb, 0xFF40, 0);
    gb.cpu.if_ = 0;
    gb
}

/// M-cycles in which the CPU does nothing.
pub fn cycles(gb: &mut GameBoy, count: usize) {
    for _ in 0..count {
        gb.hw.idle(0, &mut gb.cpu);
    }
}

/// The M-cycle in which the CPU reads.
pub fn read(gb: &mut GameBoy, address: u16) -> u8 {
    gb.hw.read(address, &mut gb.cpu)
}

/// The M-cycle in which the CPU writes.
pub fn write(gb: &mut GameBoy, address: u16, value: u8) {
    gb.hw.write(address, value, &mut gb.cpu);
}

/// Dots of the PPU alone.
pub fn dots(gb: &mut GameBoy, count: i32) {
    let mut ctx = IrqCtx {
        cpu: &mut gb.cpu,
        b: &mut gb.hw.irq,
    };
    gb.hw.ppu.run_dots(count, &mut ctx);
}

/// Put the PPU at a line, dot and mode, past the short line after the LCD goes on.
pub fn place(gb: &mut GameBoy, ly: i32, dot: i32, mode: u8) {
    let mut ctx = IrqCtx {
        cpu: &mut gb.cpu,
        b: &mut gb.hw.irq,
    };
    gb.hw.ppu.line0 = false;
    gb.hw.ppu.place(ly, dot, mode, &mut ctx);
}

pub fn double_speed(gb: &mut GameBoy, on: bool) {
    gb.hw.double_speed = on;
    gb.hw.ppu.double_speed = on;
}

/// Python's `random.Random` for a small seed: the generator is MT19937 (Matsumoto and Nishimura
/// 1998, `init_by_array`), and what is made of its words is as Python's documents and results have
/// it, so that `pins.rs` drives this board exactly as the reference's `tests/test_pins.py` drives
/// its own. `the_random_numbers_are_pythons` there holds it. (`sample` alone is not Python's.)
pub struct Rng {
    state: [u32; 624],
    at: usize,
}

impl Rng {
    pub fn new(seed: u32) -> Rng {
        let mut s = [0u32; 624];
        s[0] = 19650218;
        for i in 1..624 {
            s[i] = 1812433253u32
                .wrapping_mul(s[i - 1] ^ s[i - 1] >> 30)
                .wrapping_add(i as u32);
        }
        let mut i = 1;
        for round in 0..624 + 623 {
            let mixed = s[i - 1] ^ s[i - 1] >> 30;
            s[i] = if round < 624 {
                (s[i] ^ mixed.wrapping_mul(1664525)).wrapping_add(seed)
            } else {
                (s[i] ^ mixed.wrapping_mul(1566083941)).wrapping_sub(i as u32)
            };
            i += 1;
            if i == 624 {
                s[0] = s[623];
                i = 1;
            }
        }
        s[0] = 0x8000_0000;
        Rng { state: s, at: 624 }
    }

    fn word(&mut self) -> u32 {
        if self.at == 624 {
            for i in 0..624 {
                let y = self.state[i] & 0x8000_0000 | self.state[(i + 1) % 624] & 0x7FFF_FFFF;
                let odd = if y & 1 != 0 { 0x9908_B0DF } else { 0 };
                self.state[i] = self.state[(i + 397) % 624] ^ y >> 1 ^ odd;
            }
            self.at = 0;
        }
        let mut y = self.state[self.at];
        self.at += 1;
        y ^= y >> 11;
        y ^= y << 7 & 0x9D2C_5680;
        y ^= y << 15 & 0xEFC6_0000;
        y ^ y >> 18
    }

    /// `randrange(count)`
    pub fn below(&mut self, count: u32) -> u32 {
        loop {
            let value = self.word() >> count.leading_zeros();
            if value < count {
                return value;
            }
        }
    }

    /// `randrange(low, high)`
    pub fn range(&mut self, low: i32, high: i32) -> i32 {
        low + self.below((high - low) as u32) as i32
    }

    /// `randrange(256)`
    pub fn byte(&mut self) -> u8 {
        self.below(256) as u8
    }

    pub fn flag(&mut self) -> bool {
        self.word() >> 31 != 0
    }

    /// `randbytes(count)`
    pub fn bytes(&mut self, count: usize) -> Vec<u8> {
        let mut out = Vec::new();
        while count - out.len() >= 4 {
            out.extend(self.word().to_le_bytes());
        }
        let left = count - out.len();
        if left != 0 {
            let word = self.word() >> (32 - 8 * left);
            out.extend(&word.to_le_bytes()[..left]);
        }
        out
    }

    /// `choice(items)`
    pub fn choice<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u32) as usize]
    }

    /// One of `choices(items, k=...)`, which goes by `random()`.
    pub fn choices_one<T: Copy>(&mut self, items: &[T]) -> T {
        let (a, b) = (self.word() >> 5, self.word() >> 6);
        let random = (a as f64 * 67108864.0 + b as f64) / 9007199254740992.0;
        items[(random * items.len() as f64) as usize]
    }

    /// `count` different numbers from `low..high`, in order.
    pub fn sample(&mut self, low: i32, high: i32, count: usize) -> Vec<i32> {
        let mut all: Vec<i32> = (low..high).collect();
        let mut out: Vec<i32> = (0..count)
            .map(|_| all.swap_remove(self.below(all.len() as u32) as usize))
            .collect();
        out.sort();
        out
    }
}
