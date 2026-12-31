// SPDX-License-Identifier: MIT
//! Not a test: random boards, one hash of each, for `scripts/sweep.py`, which compares two trees.
//!
//! The even boards run a random program from the end of a skip-boot: loads, HALT, EI and DI, and
//! reads and writes of the I/O registers, with interrupts. After every step the hash takes the
//! CPU's registers, IF, the time and the four channels' levels, so it sees the timer, the serial
//! port and the sound before its mixer. The odd boards put the PPU on the lines where something
//! happens, in all four phases, with random memories, and write its registers in the middle of the
//! line; the hash takes the mode, the dot, IF, what is read, and the picture.
//!
//! It does not see: a button pressed, the bytes sent as a list, the sound's mixer, the cartridges
//! (all are 32 KiB without a mapper), the Super Game Boy, STOP and the speed switch, a boot ROM,
//! VRAM DMA, and OAM DMA beside a program. The same hashes are no proof: they say that these boards
//! show no difference.

mod common;

use common::*;
use sha2::{Digest, Sha256};

const MACHINES: [(&str, bool); 9] = [
    ("dmg", false),
    ("dmg", false),
    ("dmg-0", false),
    ("sgb", false),
    ("cgb", false),
    ("cgb", true),
    ("compat", false),
    ("compat", true),
    ("cgb-c", false),
];

fn machine_of(rng: &mut Rng, program: &[u8]) -> (String, gameboy_rust::GameBoy) {
    let (name, double) = rng.choice(&MACHINES);
    let (key, cgb) = match name {
        "cgb" => ("cgb", 0x80),
        "compat" => ("cgb", 0),
        "cgb-c" => ("cgb-c", 0x80 * rng.flag() as u8),
        key => (key, 0),
    };
    let mut rom = image(program, 0, cgb, 0);
    for vector in (0x40..0x68).step_by(8) {
        rom[vector..vector + 2].copy_from_slice(&[0x04, 0xD9]); // inc b; reti
    }
    let mut gb = power_on(&rom, key);
    double_speed(&mut gb, double);
    gb.hw.wram = rng.bytes(gb.hw.wram.len());
    if rng.below(8) != 0 {
        gb.hw.ppu.vram = rng.bytes(gb.hw.ppu.vram.len());
        gb.hw.ppu.bg_pal = rng.bytes(64);
        gb.hw.ppu.obj_pal = rng.bytes(64);
        let object = |_| {
            [
                rng.range(8, 160),
                rng.range(0, 170),
                rng.range(0, 256),
                rng.range(0, 256),
            ]
        };
        let oam: Vec<u8> = (0..40).flat_map(object).map(|v| v as u8).collect();
        gb.hw.ppu.oam.copy_from_slice(&oam);
    }
    (format!("{name}{}", if double { " double" } else { "" }), gb)
}

/// The I/O registers a program may touch without stopping, or losing itself in a DMA.
fn io(rng: &mut Rng) -> u8 {
    let any = rng.range(0x10, 0x40) as u8;
    let sound = rng.choice(&[any, any, 0x14, 0x19, 0x23, 0x26]); // the starts, and the switch
    let lcd = rng.choice(&[
        0x40, 0x41, 0x41, 0x42, 0x43, 0x45, 0x45, 0x47, 0x48, 0x4A, 0x4B,
    ]);
    let timer = rng.choice(&[0x04, 0x05, 0x06, 0x07, 0x0F, 0x0F]);
    let color = rng.choice(&[0x4F, 0x68, 0x69, 0x6A, 0x6B, 0x6C, 0x70, 0x76, 0x77]);
    let port = rng.choice(&[0x00, 0x01, 0x02, 0x44]);
    rng.choice(&[sound, sound, lcd, lcd, lcd, timer, timer, color, port])
}

fn program(rng: &mut Rng) -> Vec<u8> {
    let mut code = vec![0x3E, 0x1F, 0xE0, 0xFF, 0xFB]; // ld a,$1F; ldh ($FF),a; ei
    while code.len() < 0x4000 {
        let (value, low) = (rng.byte(), io(rng));
        match rng.below(16) {
            0..=3 => {
                // most values for LCDC leave the LCD on, most for NR52 the sound
                let on = (low == 0x40 && rng.below(8) != 0) || (low == 0x26 && rng.flag());
                code.extend([0x3E, value | (on as u8) << 7, 0xE0, low]);
            }
            4..=6 => code.extend([0xF0, low, 0x80]), // ldh a,(low); add a,b
            7 => code.extend([0x3E, 5, 0xE0, 0x07]), // the timer, fast
            8..=9 => code.extend([0x76, 0x3C, 0x3C]), // halt; inc a (twice)
            10 if value & 1 != 0 => {
                // the sound off and on, and a short sound on channel 2 or 4
                let (off, at) = (value & 2 == 0, if value & 4 != 0 { 0x16 } else { 0x20 });
                let short = [
                    (at, value | 0x3C),
                    (at + 1, value | 0x80),
                    (at + 3, 0xC0 | value),
                ];
                let switch = [(0x26, 0), (0x26, 0x80), (0x25, 0x77)];
                for (low, value) in switch.into_iter().skip(2 * !off as usize).chain(short) {
                    code.extend([0x3E, value, 0xE0, low]);
                }
            }
            10 => code.push(0xF3),
            11..=12 => code.push(0xFB),
            13 => code.extend([0x3E, value & 0x1F | 0x10, 0xE0, 0xFF]),
            _ => code.extend(vec![0x00; rng.below(40) as usize]),
        }
    }
    code.extend([0xC3, 0x50, 0x01]);
    code
}

fn run_program(rng: &mut Rng) -> (String, Sha256) {
    let code = program(rng);
    let (name, mut gb) = machine_of(rng, &code);
    let mut hash = Sha256::new();
    let (mut left, mut asleep) = (8_000, 0);
    while left > 0 {
        if gb.cpu.halted {
            asleep += 1;
            if asleep % 500 == 0 {
                gb.cpu.if_ |= 0x10; // a long sleep shows nothing: the joypad's interrupt ends it
            }
        } else {
            left -= 1;
        }
        gb.step();
        let cpu = &gb.cpu;
        hash.update([cpu.a, cpu.b, cpu.f, cpu.if_, cpu.halted as u8]);
        hash.update([cpu.pc.to_le_bytes(), cpu.sp.to_le_bytes()].concat());
        hash.update(gb.hw.t.to_le_bytes());
        hash.update([gb.hw.apu.pcm(0), gb.hw.apu.pcm(1)]);
    }
    picture(&mut gb, &mut hash);
    (format!("{name}, a program"), hash)
}

fn picture(gb: &mut gameboy_rust::GameBoy, hash: &mut Sha256) {
    write(gb, 0xFF40, 0x93);
    let start = gb.hw.ppu.frames;
    while gb.hw.ppu.frames < start + 2 {
        cycles(gb, 1);
    }
    for pixel in &gb.hw.ppu.frame {
        hash.update(pixel.to_le_bytes());
    }
    hash.update(&gb.hw.ppu.oam);
}

fn run_lines(rng: &mut Rng) -> (String, Sha256) {
    let (name, mut gb) = machine_of(rng, &LOOP);
    let mut hash = Sha256::new();
    for part in 0..12 {
        let wx = [rng.below(8) as u8, rng.range(8, 168) as u8, 166, 167, 7];
        for (low, value) in [
            (0x40, 0x80 | rng.byte()),
            (0x43, rng.byte()),
            (0x4B, rng.choice(&wx)),
            (0x4A, rng.below(150) as u8),
            (0x41, (rng.below(16) << 3) as u8),
        ] {
            write(&mut gb, 0xFF00 | low, value);
        }
        if part > 0 || rng.flag() {
            let any = rng.below(154) as i32;
            let line = rng.choice(&[0, 20, 60, 100, 142, 143, 144, 152, 153, any]);
            let dot = rng.below(456) as i32;
            // often from the end of the line before
            let dot = if dot < 100 { 440 + dot % 12 } else { dot };
            place(&mut gb, line, dot, (line >= 144) as u8);
            gb.hw.ppu.drawing = false;
            gb.hw.ppu.wy_hit = rng.flag();
        }
        let busy = rng.below(4);
        for _ in 0..260 {
            let ppu = &gb.hw.ppu;
            hash.update([ppu.mode, ppu.read_mode, ppu.dot as u8, gb.cpu.if_]);
            let action = rng.below(if busy == 0 { 200 } else { 11 * busy });
            let (value, near) = (rng.byte(), gb.hw.ppu.x as u8);
            let (low, value) = match action {
                0 => (0x41, value & 0x78),
                1 => (0x45, (gb.hw.ppu.ly + rng.range(-1, 3)) as u8),
                2 => (0x40, 0x80 | value),
                3 => {
                    let wx = [near.wrapping_add(7), near.wrapping_add(9), value & 7, 166];
                    (0x4B, rng.choice(&wx))
                }
                4 => (0x43, value),
                5 => (0x0F, 0),
                6 => (rng.choice(&[0x42, 0x47, 0x48, 0x49, 0x4A]), value),
                7 => {
                    let read_at = [
                        0xFF41, 0xFF44, 0xFF0F, 0x8000, 0xFE00, 0xFE40, 0xFF69, 0xFF6B,
                    ];
                    let address = rng.choice(&read_at);
                    hash.update([read(&mut gb, address)]);
                    continue;
                }
                8 => {
                    gb.cpu.halted = !gb.cpu.halted;
                    cycles(&mut gb, 1);
                    continue;
                }
                9 if value < 40 => (0x46, 0xC0 | value & 0x0F),
                10 => {
                    write(&mut gb, 0xFE50, value);
                    continue;
                }
                _ => {
                    cycles(&mut gb, 1);
                    continue;
                }
            };
            write(&mut gb, 0xFF00 | low, value);
        }
        gb.cpu.halted = false;
    }
    picture(&mut gb, &mut hash);
    (format!("{name}, lines"), hash)
}

#[test]
#[ignore = "scripts/sweep.py runs it"]
fn sweep() {
    let setting = |name| std::env::var(name).expect(name);
    let boards: u32 = setting("SWEEP_BOARDS").parse().unwrap();
    let mut out = String::new();
    for seed in 0..boards {
        let mut rng = Rng::new(seed);
        let (name, hash) = if seed % 2 == 0 {
            run_program(&mut rng)
        } else {
            run_lines(&mut rng)
        };
        out += &format!("{:x} {seed} {name}\n", hash.finalize());
    }
    std::fs::write(setting("SWEEP_OUT"), out).unwrap();
}
