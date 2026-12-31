// SPDX-License-Identifier: MIT
//! PINS, not truths: what this board does where only the ROM suites know what is right
//! (gameboy-python `tests/test_pins.py`, whose hashes these are).
//!
//! Each scenario drives a board for some frames with random but repeatable accesses, the same
//! ones as the reference's file, and hashes everything a program could see. A changed hash says
//! that this board and the reference have come apart, or that both have moved:
//!
//! - by accident: mend it;
//! - because the reference moved: take the new hashes from its file, never from here.
//!
//! A hash here proves nothing about the hardware.

mod common;

use common::*;
use gameboy_rust::GameBoy;
use sha2::{Digest, Sha256};

fn hash(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    digest[..6].iter().map(|b| format!("{b:02x}")).collect()
}

/// Random memories, objects in sight, drawing.
fn ready(name: &str, seed: u32, double: bool) -> (GameBoy, Rng) {
    let mut rng = Rng::new(seed);
    let mut gb = if name == "cgb-c" {
        power_on(&image(&LOOP, 0, 0x80, 0), "cgb-c")
    } else {
        board(name)
    };
    gb.hw.ppu.vram = rng.bytes(gb.hw.ppu.vram.len());
    gb.hw.ppu.oam = (0..40)
        .flat_map(|_| {
            let (y, x) = (rng.range(8, 160) as u8, rng.below(170) as u8);
            let rest = rng.bytes(2);
            [y, x, rest[0], rest[1]]
        })
        .collect();
    gb.hw.ppu.bg_pal = rng.bytes(64);
    gb.hw.ppu.obj_pal = rng.bytes(64);
    gb.hw.wram = rng.bytes(gb.hw.wram.len());
    double_speed(&mut gb, double);
    gb.cpu.if_ = 0;
    (gb, rng)
}

/// Mostly values that show something soon: a window near the beam, the LCD left on.
fn value_for(low: u8, gb: &GameBoy, rng: &mut Rng) -> u8 {
    match low {
        0x40 => 0x80 | rng.below(128) as u8 | rng.choice(&[0x23, 0x03, 0x20, 0]),
        0x4A => (gb.hw.ppu.ly + rng.range(-1, 2)) as u8,
        0x4B => {
            let near = [rng.below(8) as u8, rng.range(8, 168) as u8, 166, 167];
            rng.choice(&near)
        }
        _ => rng.byte(),
    }
}

/// Writes to the picture's registers at any moment of the line.
fn picture(name: &str, double: bool, seed: u32) -> String {
    let (mut gb, mut rng) = ready(name, seed, double);
    let mut shown = Vec::new();
    for frame in 0..3 {
        while gb.hw.ppu.frames == frame {
            let wait = rng.range(1, 60);
            cycles(&mut gb, wait as usize);
            let low = rng.choice(&[0x40, 0x42, 0x43, 0x47, 0x48, 0x49, 0x4A, 0x4B]);
            let value = value_for(low, &gb, &mut rng);
            write(&mut gb, 0xFF00 | low as u16, value);
        }
        for &pixel in &gb.hw.ppu.frame {
            // the reference's frame: a byte a pixel, two on a Color
            shown.extend(&pixel.to_le_bytes()[..1 + gb.hw.cgb as usize]);
        }
    }
    hash(&shown)
}

/// STAT, LY, LYC, the OAM and VRAM locks and IF, read between writes to STAT, LYC, LCDC, SCX, WX,
/// OAM, VRAM and the Color's palettes.
fn interrupts(name: &str, double: bool, seed: u32) -> String {
    let (mut gb, mut rng) = ready(name, seed, double);
    let mut log = Vec::new();
    for n in 0..9000 {
        let wait = rng.choice(&[0, 0, 1, 2, 7, 25]);
        cycles(&mut gb, wait);
        match rng.below(12) {
            0..5 => {
                let address = rng.choice(&[0xFF41, 0xFF44, 0xFF0F, 0x8000, 0xFE00, 0xFF69]);
                log.push(read(&mut gb, address));
            }
            5..8 => {
                let select = (rng.below(16) << 3) as u8;
                let line = (gb.hw.ppu.ly + rng.range(-1, 3)) as u8;
                let (low, value) = rng.choice(&[(0x41, select), (0x45, line)]);
                write(&mut gb, 0xFF00 | low, value);
            }
            8 => {
                let address = rng.choice(&[0x8000, 0xFE00, 0xFF69]);
                write(&mut gb, address, rng.byte());
            }
            9 => {
                let low = rng.choice(&[0x43, 0x4A, 0x4B]);
                let value = value_for(low, &gb, &mut rng);
                write(&mut gb, 0xFF00 | low as u16, value);
            }
            10 => write(&mut gb, 0xFF0F, 0),
            _ if n % 7 == 0 => {
                let value = rng.choice(&[0x11, 0x91, 0xB3]);
                write(&mut gb, 0xFF40, value);
            }
            _ => {}
        }
        log.push(gb.cpu.if_ & 0x1F);
        if n % 50 == 0 && gb.hw.ppu.ly == 0 {
            write(&mut gb, 0xFF40, 0xB3);
        }
    }
    log.extend(&gb.hw.ppu.oam);
    log.extend(&gb.hw.ppu.vram[..2]);
    log.extend(&gb.hw.ppu.bg_pal);
    hash(&log)
}

/// HALT until each kind of interrupt, OAM DMA from every bus under code that reads and writes,
/// HBlank and general VRAM DMA, serial and DIV: a CPU's own random program.
fn program(name: &str, double: bool, seed: u32) -> String {
    let (mut gb, mut rng) = ready(name, seed, double);
    let mut code: Vec<u8> = Vec::new();
    for _ in 0..300 {
        let writes = [
            (0x41, (rng.below(16) << 3) as u8),
            (0x45, rng.below(154) as u8),
            (0x07, rng.below(8) as u8),
            (0x05, rng.byte()),
            (0x04, 0),
            (0x02, 0x81),
            (0x0F, 0),
            (0x43, rng.below(8) as u8),
            (0x46, 0x80),
            (0x51, rng.below(0x40) as u8),
            (0x54, rng.byte()),
            (0x53, rng.below(0x20) as u8),
        ];
        let (low, value) = rng.choice(&writes);
        code.extend([0x3E, value, 0xE0, low]);
        match rng.below(8) {
            0 => code.extend([0x76, 0x00]), // halt; nop
            1 => {
                // DMA from a bus the program needs, so with a routine in HRAM
                let [source, from, to] =
                    [(); 3].map(|_| rng.choices_one(&[0x10, 0x80, 0xA0, 0xC4, 0xD8, 0xFE]));
                code.extend([0xF3, 0x21, rng.byte(), from, 0x11, rng.byte(), to]);
                code.extend([0x3E, source, 0xCD, 0x80, 0xFF, 0x21, 0x20, 0xFE, 0xFB]);
            }
            2 => {
                code.extend([0xEA, rng.byte()]);
                code.push(rng.choice(&[0x90, 0xC1, 0xDF, 0xFE]));
            }
            3 => code.extend([0xF5, 0x23, 0xC1]), // push af; inc hl; pop bc
            4 if gb.hw.cgb => code.extend([0x3E, rng.choice(&[0, 1, 0x82]), 0xE0, 0x55]),
            _ => {}
        }
        code.resize(code.len() + rng.below(6) as usize, 0);
    }
    code.extend([0xC3, 0x00, 0x04]);
    let rom = &mut gb.hw.cartridge.rom;
    for vector in (0x40..0x68).step_by(8) {
        rom[vector..vector + 5].copy_from_slice(&[0xF5, 0x0C, 0xF1, 0xD9, 0x00]);
        // reti, C counts
    }
    rom[0x400..0x400 + code.len()].copy_from_slice(&code);
    // ldh ($46),a; ld b,20; loop: ld a,(hli); ld (de),a; inc e; dec b; jr nz,loop; ret
    gb.hw.hram[..14].copy_from_slice(&[
        0xE0, 0x46, 0x06, 0x14, 0x2A, 0x12, 0x1C, 0x05, 0x20, 0xFA, 0x3E, 0x00, 0x00, 0xC9,
    ]);
    (gb.cpu.pc, gb.cpu.sp, gb.cpu.ie, gb.cpu.ime) = (0x400, 0xDFF0, 0x0F, true);
    (gb.cpu.h, gb.cpu.l) = (0xFE, 0x20);
    let mut log = Vec::new();
    for _ in 0..3000 {
        gb.step();
        while gb.cpu.halted {
            gb.step(); // VBlank ends every one
        }
        let cpu = &gb.cpu;
        log.extend([cpu.a, cpu.c, cpu.pc as u8, gb.hw.t as u8]);
        log.extend([cpu.if_ & 31, gb.hw.ppu.dot as u8]);
    }
    log.extend(&gb.hw.ppu.oam);
    log.extend(&gb.hw.ppu.vram);
    log.extend(&gb.hw.wram);
    hash(&log)
}

/// Beside what Python 3.14 gives for `random.Random(5)`.
#[test]
fn the_random_numbers_are_pythons() {
    let mut rng = Rng::new(5);
    let six = [(); 6].map(|_| rng.below(100));
    assert_eq!(six, [79, 32, 94, 45, 88, 94]);
    assert_eq!(rng.bytes(7), [0x9E, 0x8C, 0xEB, 0xA6, 0x7D, 0x1D, 0xEC]);
    let thousand: Vec<u32> = (0..1000).collect();
    assert_eq!(rng.choice(&thousand), 542);
    assert_eq!([(); 3].map(|_| rng.choices_one(&thousand)), [29, 465, 943]);
    assert_eq!((rng.range(-1, 3), rng.flag()), (-1, true));
}

type Pin = (&'static str, bool, u32, &'static str);

/// Every pin that has moved, not the first alone.
fn hold(scenario: fn(&str, bool, u32) -> String, pins: &[Pin]) {
    let moved: Vec<_> = pins
        .iter()
        .map(|&(name, double, seed, _)| (name, double, seed, scenario(name, double, seed)))
        .zip(pins)
        .filter(|(got, pin)| got.3 != pin.3)
        .collect();
    assert!(moved.is_empty(), "read this file's first lines: {moved:?}");
}

#[test]
fn the_picture_has_not_moved() {
    hold(
        picture,
        &[
            ("dmg", false, 1, "ec3e0c62affd"),
            ("dmg", false, 2, "1f74d82d4bed"),
            ("compat", false, 1, "25c015cc4218"),
            ("compat", false, 2, "f190ef89d7b4"),
            ("cgb", false, 1, "911ba481c25f"),
            ("cgb", false, 2, "736856fd54d2"),
            ("cgb", true, 1, "5d6312308b4b"),
            ("cgb", true, 2, "01a2c0bb9a60"),
            ("cgb-c", false, 1, "631b44686973"),
            ("cgb-c", false, 2, "a514d4489a06"),
        ],
    );
}

#[test]
fn the_interrupts_have_not_moved() {
    hold(
        interrupts,
        &[
            ("dmg", false, 1, "f52aee54e6ba"),
            ("dmg", false, 2, "61ad96e3846e"),
            ("compat", false, 1, "0d6351256699"),
            ("compat", false, 2, "69948290f9f7"),
            ("cgb", false, 1, "f5a2fd14fbe9"),
            ("cgb", false, 2, "4c04a8f24111"),
            ("cgb", true, 1, "6b7595814994"),
            ("cgb", true, 2, "3fdc30aaae75"),
        ],
    );
}

#[test]
fn a_random_program_has_not_moved() {
    hold(
        program,
        &[
            ("dmg", false, 1, "731d47631b81"),
            ("dmg", false, 2, "7efc10dc6f0e"),
            ("compat", false, 1, "f301a767b4fa"),
            ("compat", false, 2, "197a893a0092"),
            ("cgb", false, 1, "a325f51f6db3"),
            ("cgb", false, 2, "5b15eea59643"),
            ("cgb", true, 1, "0f8916e2d89b"),
            ("cgb", true, 2, "4aa3d81c4cbb"),
        ],
    );
}

/// One hash for the seeds 100 to 124 of each scenario and board. The reference's file has no such
/// pins, but its functions make them; in its clone, after `from tests.test_pins import *`:
/// `sha256("".join(picture("dmg", False, seed) for seed in range(100, 125)).encode())`.
#[test]
fn nor_with_many_more_seeds() {
    let more = |scenario: fn(&str, bool, u32) -> String, name, double| {
        let all: String = (100..125)
            .map(|seed| scenario(name, double, seed))
            .collect();
        hash(all.as_bytes())
    };
    let got = [
        more(picture, "dmg", false),
        more(picture, "compat", false),
        more(picture, "cgb", false),
        more(picture, "cgb", true),
        more(picture, "cgb-c", false),
        more(interrupts, "dmg", false),
        more(interrupts, "compat", false),
        more(interrupts, "cgb", false),
        more(interrupts, "cgb", true),
        more(program, "dmg", false),
        more(program, "compat", false),
        more(program, "cgb", false),
        more(program, "cgb", true),
    ];
    let expected = [
        "ccded1401693",
        "cdeee2919e6c",
        "8e2348c5da5c",
        "0f75a55cd15a",
        "6fb7f7e64a8e",
        "27413e85bb2c",
        "1b95f6497767",
        "733cf0d2b75d",
        "1d104c9da5fc",
        "6c9531c8af9e",
        "2114547dc904",
        "9866eb39fbc0",
        "2e81755e7535",
    ];
    assert_eq!(got, expected, "read this file's first lines");
}
