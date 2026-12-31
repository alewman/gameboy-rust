// SPDX-License-Identifier: MIT
//! What a program sees of the LCD's timing, the STAT interrupt and the OAM bug, against Pan Docs
//! (gameboy-python `tests/test_lcd_timing.py`).
//!
//! Pages: STAT.md, Rendering.md, Interrupt_Sources.md, OAM_Corruption_Bug.md. A program reads STAT
//! and LY once an M-cycle, so lengths here are good to four dots. The exact dot of each edge is
//! fitted to the timing ROMs and is theirs to judge.

mod common;

use common::*;
use gameboy_rust::GameBoy;
use sm83::Bus;

const LINE: usize = 456 / 4; // M-cycles
const STAT: u16 = 0xFF41;
const LY: u16 = 0xFF44;
const LYC: u16 = 0xFF45;
const IF: u16 = 0xFF0F;

/// A board at the start of `ly`, no objects, nothing requested.
fn on_line(name: &str, ly: u8) -> GameBoy {
    let mut gb = board(name);
    gb.hw.ppu.oam.fill(0);
    to_line(&mut gb, ly);
    gb
}

fn to_line(gb: &mut GameBoy, ly: u8) {
    while gb.peek(LY) == ly {
        cycles(gb, 1);
    }
    while gb.peek(LY) != ly {
        cycles(gb, 1);
    }
    gb.cpu.if_ = 0;
}

/// The values that a register shows over `count` M-cycles, each with its length.
fn runs(gb: &mut GameBoy, address: u16, count: usize, mask: u8) -> Vec<(u8, usize)> {
    let mut out: Vec<(u8, usize)> = Vec::new();
    for _ in 0..count {
        let value = gb.peek(address) & mask;
        match out.last_mut() {
            Some(last) if last.0 == value => last.1 += 1,
            _ => out.push((value, 1)),
        }
        cycles(gb, 1);
    }
    out
}

fn values(runs: &[(u8, usize)]) -> Vec<u8> {
    runs.iter().map(|run| run.0).collect()
}

// -- the frame -----------------------------------------------------------------------

#[test]
fn a_frame_is_154_lines_of_456_dots() {
    for (name, ..) in MAPS {
        let mut gb = on_line(name, 1);
        let seen = runs(&mut gb, LY, 154 * LINE, 0xFF);
        // LY=153 shows for a moment and reads 0 for the rest of the line
        let expected: Vec<u8> = (1..154).chain([0]).collect();
        assert_eq!(values(&seen), expected, "{name}");
        assert!(seen[..152].iter().all(|&(_, length)| length == LINE));
        assert!(seen[152].1 < 4 && seen[152].1 + seen[153].1 == 2 * LINE);
        assert_eq!(gb.peek(LY), 1);
    }
}

#[test]
fn the_modes_of_a_frame() {
    for (name, ..) in MAPS {
        let mut gb = on_line(name, 1);
        while gb.peek(STAT) & 3 != 2 {
            cycles(&mut gb, 1);
        }
        let mut seen = runs(&mut gb, STAT, 154 * LINE, 3);
        // a line's first cycle still shows mode 0, which joins the HBlank before it; line 0 has
        // none
        assert_eq!(seen.remove(143 * 3 + 1), (0, 1), "{name}");
        let mut expected = [2, 3, 0].repeat(143);
        expected.extend([1, 2, 3, 0]);
        assert_eq!(values(&seen), expected, "{name}");
        for (n, (mode, length)) in seen.into_iter().enumerate() {
            let allowed = match mode {
                1 => 10 * LINE - 1..=10 * LINE + 1,
                2 => 19..=21,
                3 => 42..=44, // 172 dots, as reads four dots apart see them
                _ => 50..=52,
            };
            assert!(allowed.contains(&length), "{name} {n} {mode} {length}");
        }
    }
}

/// One dot at a time, over a line's length: how long the PPU is in mode 3.
fn mode3(gb: &mut GameBoy) -> i32 {
    let mut total = 0;
    for _ in 0..456 {
        dots(gb, 1);
        total += (gb.hw.ppu.mode == 3) as i32;
    }
    total
}

/// By SCX modulo 8 dots; and mode 0 gives them.
#[test]
fn scx_lengthens_mode_3() {
    for (name, ..) in MAPS {
        let lengths: Vec<i32> = (0..16)
            .map(|scx| {
                let mut gb = board(name);
                gb.hw.ppu.oam.fill(0);
                write(&mut gb, 0xFF43, scx);
                to_line(&mut gb, 20);
                mode3(&mut gb)
            })
            .collect();
        for (scx, length) in lengths.iter().enumerate() {
            assert_eq!(length - lengths[0], scx as i32 % 8, "{name} {scx}");
        }
        assert!((172..=175).contains(&lengths[0]), "{name} {}", lengths[0]);
    }
}

/// Mode 3 with objects at these places, on a line whose scan has them all.
fn with_objects(name: &str, lefts: &[i32]) -> i32 {
    let mut gb = board(name);
    gb.hw.ppu.oam.fill(0);
    write(&mut gb, 0xFF40, 0x93);
    to_line(&mut gb, 20);
    for (object, &x) in gb.hw.ppu.oam.chunks_mut(4).zip(lefts) {
        (object[0], object[1]) = (36, x as u8);
    }
    dots(&mut gb, 456); // the scan of line 20 has begun: take line 21, where they show too
    mode3(&mut gb)
}

/// The OBJ penalty: 6 dots, and for the first object over a background tile the pixels of the tile
/// to its right as well, less 2 and not under 0. The first object of a line costs 3 dots less than
/// the page says (`FIRST_OBJECT_DISCOUNT`, fitted to Mooneye), so what is held here is what the
/// later ones add.
#[test]
fn objects_lengthen_mode_3() {
    for (name, ..) in MAPS {
        let mut rng = Rng::new(6);
        let base = with_objects(name, &[]);
        for _ in 0..25 {
            let count = rng.range(1, 11) as usize;
            let lefts = rng.sample(8, 160, count);
            let (mut tiles, mut penalty) = (Vec::new(), 0);
            for x in &lefts {
                penalty += 6;
                if !tiles.contains(&(x / 8)) {
                    tiles.push(x / 8);
                    penalty += (7 - x % 8 - 2).max(0);
                }
            }
            let got = with_objects(name, &lefts) - base;
            assert_eq!(got, penalty - 3, "{name} {lefts:?}");
        }
    }
}

#[test]
fn at_most_ten_objects_lengthen_a_line() {
    let [nine, ten, eleven, all] = [9, 10, 11, 40].map(|n| with_objects("dmg", &vec![60; n]));
    assert_eq!((ten - nine, eleven - ten, all - ten), (6, 0, 0));
}

// -- LY=LYC and the STAT interrupt ---------------------------------------------------

/// Bit 2 is LY=LYC, continuously; with bit 6 selected one interrupt each time it rises.
#[test]
fn the_lyc_flag_and_its_interrupt() {
    for (name, ..) in MAPS {
        for lyc in [0, 1, 77, 143, 144, 152, 153, 154, 255] {
            let mut gb = on_line(name, 5);
            write(&mut gb, LYC, lyc);
            write(&mut gb, STAT, 0x40);
            cycles(&mut gb, 2);
            gb.cpu.if_ = 0;
            let (mut matching, mut requests) = (0, 0);
            for _ in 0..154 * LINE {
                cycles(&mut gb, 1);
                matching += (gb.peek(STAT) >> 2 & 1) as usize;
                if gb.peek(IF) & 2 != 0 {
                    requests += 1;
                    gb.cpu.if_ = 0;
                    let (ly, lyc) = (gb.hw.ppu.ly, lyc as i32);
                    assert!([lyc, lyc - 1, 153].contains(&ly), "{name} {lyc} {ly}");
                }
            }
            assert_eq!(requests, (lyc < 154) as i32, "{name} {lyc}");
            let allowed = match lyc {
                0 => 2 * LINE - 6..=2 * LINE, // line 153's rest belongs to it
                153 => 1..=3,
                154.. => 0..=0,
                _ => LINE - 1..=LINE,
            };
            assert!(allowed.contains(&matching), "{name} {lyc} {matching}");
        }
    }
}

/// Where in a frame, by the PPU's line and dot, each of these bits of IF rises.
fn requests(gb: &mut GameBoy, bit: u8, frames: usize) -> Vec<(i32, i32)> {
    let mut at = Vec::new();
    for _ in 0..frames * 154 * LINE {
        cycles(gb, 1);
        if gb.peek(IF) & bit != 0 {
            at.push((gb.hw.ppu.ly, gb.hw.ppu.dot));
            gb.cpu.if_ = 0;
        }
    }
    at
}

#[test]
fn the_stat_interrupt_of_each_mode() {
    let drawn = |&(ly, dot): &(i32, i32)| ly < 144 && dot > 240 && dot < 270;
    let scan = |&(ly, dot): &(i32, i32)| dot < 12 && ly <= 144 || dot > 444;
    for (name, ..) in MAPS {
        let of = |select: u8| {
            let mut gb = on_line(name, 1);
            write(&mut gb, LYC, 255);
            write(&mut gb, STAT, select);
            while gb.hw.ppu.ly != 2 || gb.hw.ppu.dot < 100 {
                cycles(&mut gb, 1);
            }
            gb.cpu.if_ = 0;
            requests(&mut gb, 2, 1)
        };
        assert_eq!(of(0x00), []);
        let mode0 = of(0x08);
        assert!(mode0.len() == 144 && mode0.iter().all(drawn), "{name}");
        let mode1 = of(0x10);
        assert!(mode1.len() == 1 && mode1[0].0 == 144 && mode1[0].1 < 12);
        let mode2 = of(0x20); // line 144 makes one too
        assert!(mode2.len() == 145 && mode2.iter().all(scan), "{name}");
        // mode 0 runs into mode 1, and into mode 2: the line stays high ("STAT blocking")
        let mode01 = of(0x18);
        assert!(mode01.len() == 144 && mode01.iter().all(drawn), "{name}");
        let mode02 = of(0x28);
        assert_eq!(mode02.len(), 145, "{name}");
        let own: Vec<i32> = mode02
            .iter()
            .filter(|at| !drawn(at))
            .map(|at| at.0)
            .collect();
        assert!(own == [0] || own == [153], "{name} {own:?}"); // only after VBlank
    }
}

#[test]
fn vblank_is_requested_once_a_frame() {
    for (name, ..) in MAPS {
        let mut gb = on_line(name, 1);
        let at = requests(&mut gb, 1, 3);
        assert_eq!(at.len(), 3, "{name}");
        assert!(at.iter().all(|&(ly, dot)| ly == 144 && dot < 12), "{at:?}");
    }
}

/// LY and the mode read 0, no interrupt comes; back on, line 0 begins without a scan.
#[test]
fn the_lcd_off_stops_the_beam_at_line_0() {
    for (name, ..) in MAPS {
        let mut gb = on_line(name, 60);
        write(&mut gb, LYC, 255);
        cycles(&mut gb, 40);
        write(&mut gb, 0xFF40, 0x11);
        write(&mut gb, STAT, 0x28);
        gb.cpu.if_ = 0;
        for _ in 0..400 {
            cycles(&mut gb, 1);
            assert_eq!((gb.peek(LY), gb.peek(STAT) & 3), (0, 0), "{name}");
        }
        assert_eq!(gb.peek(IF), 0xE0);
        write(&mut gb, STAT, 0);
        write(&mut gb, 0xFF40, 0x91);
        let seen = runs(&mut gb, STAT, 2 * LINE, 3);
        assert_eq!(values(&seen), [0, 3, 0, 2, 3, 0], "{name}");
        assert!((18..=21).contains(&seen[0].1), "{name} {seen:?}");
    }
}

// -- the OAM bug ---------------------------------------------------------------------

type Rows = Vec<[u16; 4]>;

/// Twenty rows of four words.
fn rows_of(oam: &[u8]) -> Rows {
    let word = |row: &[u8], n: usize| u16::from_le_bytes([row[n * 2], row[n * 2 + 1]]);
    oam.chunks(8)
        .map(|row| [0, 1, 2, 3].map(|n| word(row, n)))
        .collect()
}

/// "Corruption Patterns", in the page's own letters.
fn corrupted(mut rows: Rows, row: usize, kind: &str) -> Rows {
    if kind == "readinc" && (4..19).contains(&row) {
        let (a, b) = (rows[row - 2][0], rows[row - 1][0]);
        let (c, d) = (rows[row][0], rows[row - 1][2]);
        rows[row - 1][0] = (b & (a | c | d)) | (a & c & d);
        rows[row] = rows[row - 1];
        rows[row - 2] = rows[row - 1];
    }
    if row > 0 {
        let (a, b, c) = (rows[row][0], rows[row - 1][0], rows[row - 1][2]);
        rows[row] = rows[row - 1];
        rows[row][0] = if kind == "write" {
            ((a ^ c) & (b ^ c)) ^ c
        } else {
            b | (a & c)
        };
    }
    rows
}

/// Every row, for a read, a write, a read with the register's step, and a step alone.
#[test]
fn the_oam_bug() {
    for (kind, address) in ["read", "write", "readinc", "inc"]
        .into_iter()
        .flat_map(|kind| [(kind, 0xFE00), (kind, 0xFEFF)])
    {
        let mut rng = Rng::new(address as u32);
        let mut hit = Vec::new();
        for wait in 2..24 {
            let mut gb = on_line("dmg", 30);
            cycles(&mut gb, wait);
            let mut oam = rng.bytes(160);
            gb.hw.ppu.oam = oam.clone();
            gb.cpu.idu = matches!(kind, "readinc" | "inc") as i8;
            match kind {
                "write" => write(&mut gb, address, 0x5A),
                "inc" => gb.hw.idle(address, &mut gb.cpu),
                _ => {
                    read(&mut gb, address);
                }
            }
            let row = gb.hw.ppu.oam_row();
            let got = rows_of(&gb.hw.ppu.oam);
            let expected = match row {
                Some(row) => {
                    let kind = if kind == "inc" { "write" } else { kind };
                    corrupted(rows_of(&oam), row as usize, kind)
                }
                None => {
                    if kind == "write" && address == 0xFE00 && gb.hw.ppu.oam[0] == 0x5A {
                        oam[0] = 0x5A; // between the scan and mode 3 a DMG's write lands
                    }
                    rows_of(&oam)
                }
            };
            assert_eq!(got, expected, "{kind} {address:04X} {wait} {row:?}");
            hit.push(row);
        }
        assert!(hit[0].is_some() && hit.last() == Some(&None));
        let met: Vec<i32> = hit.into_iter().flatten().collect();
        assert_eq!(met, Vec::from_iter(met[0]..20), "{kind}");
    }
}

/// Not beside $FE00-$FEFF, not in VBlank, and not on a Color, whatever the game.
#[test]
fn where_there_is_no_oam_bug() {
    for (name, ly, addresses) in [
        ("dmg", 30, &[0xFDFF, 0xFF00][..]),
        ("dmg", 150, &[0xFDFF, 0xFF00, 0xFE10]),
        ("compat", 30, &[0xFE00, 0xFEA0]),
        ("compat", 150, &[0xFE00, 0xFEA0, 0xFE10]),
    ] {
        for &address in addresses {
            let mut gb = on_line(name, ly);
            cycles(&mut gb, 9);
            let oam = Rng::new(ly as u32).bytes(160);
            gb.hw.ppu.oam = oam.clone();
            read(&mut gb, address);
            gb.cpu.idu = 1;
            gb.hw.idle(address, &mut gb.cpu);
            assert_eq!(gb.hw.ppu.oam, oam, "{name} {ly} {address:04X}");
        }
    }
}
