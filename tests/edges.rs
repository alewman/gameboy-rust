// SPDX-License-Identifier: MIT
//! What a seeded fault got past the other files with, one test each, on images made here
//! (gameboy-python `tests/test_edges.py`).
//!
//! Against Pan Docs: MBC1.md, MBC3.md, MBC5.md, MBC6.md, MBC7.md, MMM01.md, Memory_Map.md,
//! STAT.md, LCDC.md, VDMA.md. The last part is PINS, not truths: `pins.rs`'s first lines hold for
//! them too, and the hashes are the reference's.

mod common;

use std::io::Write;

use common::*;
use gameboy_rust::cartridge::Mapper;
use gameboy_rust::pngread::{read_rgb555, read_rgb888, read_shades};
use gameboy_rust::testrom::run_blargg_ram;
use gameboy_rust::{load_cartridge, Cartridge, Clock, GameBoy};
use sha2::{Digest, Sha256};

const LOGO: [u8; 16] = [
    0xCE, 0xED, 0x66, 0x66, 0xCC, 0x0D, 0x00, 0x0B, 0x03, 0x73, 0x00, 0x83, 0x00, 0x0C, 0x00, 0x0D,
];

// -- cartridges ----------------------------------------------------------------------

/// 1 MiB whose banks start with their number, with whole headers, a menu's in the last 32 KiB too
/// (an MMM01's).
fn whole(kind: u8, ram: u8) -> Cartridge {
    let mut rom = vec![0u8; 64 * 0x4000];
    for (number, bank) in rom.chunks_mut(0x4000).enumerate() {
        bank[0] = number as u8;
    }
    for header in [0, 62 * 0x4000] {
        let head = &mut rom[header..header + 0x150];
        head[0x104..0x114].copy_from_slice(&LOGO);
        (head[0x147], head[0x149]) = (kind, ram);
        let sum = head[0x134..0x14D]
            .iter()
            .fold(0u8, |sum, &byte| sum.wrapping_sub(byte).wrapping_sub(1));
        head[0x14D] = sum;
    }
    load_cartridge(&rom, Clock::Board).unwrap()
}

/// The banks at $0000 and at $4000.
fn banks(cart: &mut Cartridge) -> [u8; 2] {
    [0x0000, 0x4000].map(|address| cart.read(address, 0).unwrap())
}

#[test]
fn an_mbc1_starts_in_banking_mode_0() {
    let mut cart = whole(1, 0);
    cart.write(0x4000, 1, 0);
    assert_eq!(banks(&mut cart), [0, 33]);
    cart.write(0x6000, 1, 0);
    assert_eq!(banks(&mut cart), [32, 33]);
}

#[test]
fn bit_6_alone_maps_an_mmm01s_game() {
    for value in 0..=255 {
        let mut cart = whole(0x0B, 0);
        cart.write(0x0000, value, 0);
        let shown = if value & 0x40 != 0 { [0, 1] } else { [62, 63] };
        assert_eq!(banks(&mut cart), shown, "{value}");
    }
}

#[test]
fn ram_that_is_not_there_can_be_enabled() {
    for kind in [0x00, 0x01, 0x0B, 0x11, 0x19, 0x1C] {
        let mut cart = whole(kind, 0);
        // an MBC5 takes $0A alone, an MMM01 maps its game with bit 6
        for enable in [0x0A, 0x4A] {
            cart.write(0x0000, enable, 0);
            cart.write(0xA000, 0x12, 0);
            let open = cart.read(0xA000, 0).unwrap_or(0xFF);
            assert_eq!((open, cart.ram.len()), (0xFF, 0), "{kind:02X}");
        }
    }
}

#[test]
fn an_mbc7_has_no_registers_from_b000_on() {
    let mut cart = whole(0x22, 0);
    for (address, value) in [(0x0000, 0x0A), (0x4000, 0x40), (0xA010, 0xAA)] {
        cart.write(address, value, 0);
    }
    let sample = |cart: &mut Cartridge| [0xA020, 0xA030, 0xA040, 0xA050].map(|a| cart.read(a, 0));
    let before = sample(&mut cart);
    assert_ne!(before[0], Some(0x00)); // it is latched
    for address in (0xB000..0xC000).step_by(16) {
        cart.write(address, 0x55, 0);
        assert_eq!(sample(&mut cart), before, "{address:04X}");
    }
}

/// The flash's data and its hidden bytes, written each alone.
#[test]
fn an_mbc6_saves_a_flash_with_one_part_written() {
    let parts = |cart: &Cartridge| match &cart.mapper {
        Mapper::Mbc6(m) => (m.flash.data.clone(), m.flash.hidden.to_vec()),
        _ => panic!("not an MBC6"),
    };
    for hidden in [false, true] {
        let mut cart = whole(0x20, 3);
        for (address, value) in [(0x0C00, 1), (0x1000, 1), (0x2800, 8), (0x3800, 8)] {
            cart.write(address, value, 0);
        }
        assert_eq!(cart.save_ram(0), Some(cart.ram.clone())); // nothing written: the RAM alone
        let mut poke = |address: u16, value| {
            cart.write(0x2000, (address >> 13) as u8, 0);
            cart.write(0x4000 | address & 0x1FFF, value, 0);
        };
        let commands: &[u8] = if hidden { &[0x60, 0xE0] } else { &[0xA0] };
        for &command in commands {
            poke(0x5555, 0xAA);
            poke(0x2AAA, 0x55);
            poke(0x5555, command);
        }
        for i in 0..128 {
            poke(i, i as u8 + 1);
        }
        poke(127, 0);
        let mut after = whole(0x20, 3);
        assert!(after.load_ram(&cart.save_ram(0).unwrap(), 0));
        assert!(parts(&after) == parts(&cart), "{hidden}");
        let (data, bytes) = parts(&after);
        assert_eq!(
            [data[0], bytes[0]],
            if hidden { [0xFF, 1] } else { [1, 0xFF] }
        );
    }
}

#[test]
fn a_write_outside_its_addresses_changes_nothing_in_a_cartridge() {
    for kind in [
        0x03, 0x06, 0x09, 0x0D, 0x10, 0x1B, 0x20, 0x22, 0xFD, 0xFE, 0xFF,
    ] {
        let mut cart = whole(kind, 2);
        cart.write(0x0000, 0x0A, 0);
        cart.write(0x4000, 0x40, 0);
        let before = bincode::serialize(&cart).unwrap();
        for address in [0x8000, 0x9FFF, 0xC000, 0xFFFF] {
            for value in [0x00, 0x01, 0x0A, 0x55] {
                cart.write(address, value, 1 << 23);
                let after = bincode::serialize(&cart).unwrap();
                assert!(after == before, "{kind:02X} {address:04X}");
            }
            assert_eq!(cart.read(address, 0), None, "{kind:02X} {address:04X}");
        }
    }
}

// -- the board -----------------------------------------------------------------------

/// A board at the start of a line, no objects, nothing requested.
fn on_line(name: &str, ly: u8) -> GameBoy {
    let mut gb = board(name);
    gb.hw.ppu.oam.fill(0);
    while gb.peek(0xFF44) != ly {
        cycles(&mut gb, 1);
    }
    gb.cpu.if_ = 0;
    gb
}

/// LCDC.md, "OBJ size": 8x8 or 8x16.
#[test]
fn a_tall_object_lengthens_sixteen_lines() {
    for (name, ..) in MAPS {
        for (lcdc, height) in [(0x93, 8), (0x97, 16)] {
            let mut gb = on_line(name, 20);
            gb.hw.ppu.lcdc = lcdc;
            gb.hw.ppu.oam[..2].copy_from_slice(&[16 + 24, 60]); // its first line is 24
            let lengths: Vec<i32> = (20..44)
                .map(|_| {
                    let mut total = 0;
                    for _ in 0..456 {
                        dots(&mut gb, 1);
                        total += (gb.hw.ppu.mode == 3) as i32;
                    }
                    total
                })
                .collect();
            let longer = (20..44).filter(|line| lengths[line - 20] > lengths[0]);
            assert!(longer.eq(24..24 + height), "{name} {height}");
        }
    }
}

/// STAT.md: bits 0-2 are read-only and there is no bit 7. Of two boards with the same writes but
/// for those bits, a program cannot tell which is which.
#[test]
fn only_bits_3_to_6_of_stat_can_be_written() {
    for (name, double) in [
        ("dmg", false),
        ("cgb", false),
        ("compat", false),
        ("cgb", true),
    ] {
        let mut rng = Rng::new(8);
        let mut twins = [on_line(name, 142), on_line(name, 142)];
        for gb in &mut twins {
            double_speed(gb, double);
        }
        for n in 0..6000 {
            let wait = rng.choice(&[0, 1, 2, 20]);
            let select = (rng.below(16) << 3) as u8;
            let line = (twins[0].hw.ppu.ly + rng.range(0, 3)) as u8;
            let other = rng.choice(&[0x01, 0x07, 0x80, 0x87]);
            let low = rng.choice(&[0x41, 0x41, 0x45, 0x0F]);
            let mut seen = Vec::new();
            for (gb, more) in twins.iter_mut().zip([0, other]) {
                cycles(gb, wait);
                let value = match low {
                    0x41 => select | more,
                    0x45 => line,
                    _ => 0,
                };
                write(gb, 0xFF00 | low, value);
                let if_ = gb.cpu.if_;
                seen.push((if_, [0xFF0F, 0xFF41, 0xFF44].map(|a| read(gb, a))));
            }
            assert_eq!(seen[0], seen[1], "{name} {double} {n}");
        }
    }
}

/// The reference's docs/validation.md, "a STAT write can cancel the mode 1 interrupt": in the
/// M-cycle in which the source rises, so not ten cycles after it.
#[test]
fn a_vblank_stat_interrupt_is_not_taken_back_later_in_the_line() {
    for (name, double) in [
        ("dmg", false),
        ("cgb", false),
        ("compat", false),
        ("cgb", true),
    ] {
        for (phase, wait) in phases(0..12) {
            let mut gb = begin(name, double);
            write(&mut gb, 0xFF41, 0);
            write(&mut gb, 0xFF45, 200);
            place(&mut gb, 143, 440 + phase, 0);
            cycles(&mut gb, wait);
            gb.cpu.if_ = 0;
            write(&mut gb, 0xFF41, 0x10);
            cycles(&mut gb, 10);
            assert_eq!(gb.cpu.if_ & 2, 2, "{name} {double} {phase} {wait}");
            write(&mut gb, 0xFF41, 0);
            assert_eq!(gb.cpu.if_ & 2, 2, "{name} {double} {phase} {wait}");
        }
    }
}

/// Memories of random bytes and a VRAM DMA's addresses written, the LCD off.
fn armed(source: u16) -> GameBoy {
    let mut gb = quiet("cgb");
    let mut rng = Rng::new((source ^ 0x8000) as u32);
    gb.hw.cartridge.rom = rng.bytes(0x8000);
    gb.hw.cartridge.rom[0x150..0x152].copy_from_slice(&LOOP);
    gb.hw.cartridge.ram = rng.bytes(0x2000);
    gb.hw.wram = rng.bytes(0x8000);
    gb.hw.ppu.vram.fill(0x11);
    gb.cpu.pc = 0x150;
    for (low, value) in [(0x51, source >> 8), (0x52, source), (0x53, 0x80), (0x54, 0)] {
        write(&mut gb, 0xFF00 | low, value as u8);
    }
    gb
}

/// VDMA.md: a source is $DFF0 at most, and the address goes on from block to block.
#[test]
fn a_vram_dma_that_leaves_the_wram_reads_no_more() {
    let mut gb = armed(0xDFE0);
    write(&mut gb, 0xFF55, 3);
    gb.step();
    let vram = &gb.hw.ppu.vram;
    assert_eq!(vram[..0x20], gb.hw.wram[0x1FE0..0x2000]);
    assert_eq!((&vram[0x20..0x40], vram[0x40]), (&[0xFF; 0x20][..], 0x11));
}

/// Three bytes after the result, as his readme.txt has them.
#[test]
fn a_text_in_the_ram_is_blarggs_only_with_his_signature() {
    for signed in [false, true] {
        let mut gb = power_on(&image(&LOOP, 9, 0, 2), "dmg");
        let last = if signed { 0x61 } else { 0x62 };
        gb.hw.cartridge.ram[..4].copy_from_slice(&[0x00, 0xDE, 0xB0, last]);
        gb.hw.cartridge.ram[4..9].copy_from_slice(b"Fine\0");
        let result = run_blargg_ram(&mut gb, 3);
        let expected = if signed {
            ("blargg-ram", true, "Fine")
        } else {
            ("timeout", false, "")
        };
        let got = (result.protocol, result.passed, result.text.as_str());
        assert_eq!(got, expected);
    }
}

// -- the PNG reader ------------------------------------------------------------------

fn channels(ctype: u8) -> usize {
    [1, 0, 3, 1, 0, 0, 4][ctype as usize]
}

/// A file of these packed rows, row n under filter n mod 5 (PNG specification, "Filtering").
fn png(rows: &[Vec<u8>], width: usize, depth: usize, ctype: u8, palette: &[u8]) -> Vec<u8> {
    let step = (channels(ctype) * depth / 8).max(1);
    let (mut raw, mut above) = (Vec::new(), vec![0; rows[0].len()]);
    for (n, row) in rows.iter().enumerate() {
        raw.push(n as u8 % 5);
        for i in 0..row.len() {
            let before = |line: &[u8]| i.checked_sub(step).map_or(0, |at| line[at] as i32);
            let (a, b, c) = (before(row), above[i] as i32, before(&above));
            let nearest = *[a, b, c]
                .iter()
                .min_by_key(|&&x| (a + b - c - x).abs()) // the first of equals
                .unwrap();
            let guess = [0, a, b, (a + b) / 2, nearest][n % 5];
            raw.push(row[i].wrapping_sub(guess as u8));
        }
        above = row.clone();
    }
    let mut packer = flate2::write::ZlibEncoder::new(Vec::new(), Default::default());
    packer.write_all(&raw).unwrap();
    let mut head = Vec::new();
    head.extend((width as u32).to_be_bytes());
    head.extend((rows.len() as u32).to_be_bytes());
    head.extend([depth as u8, ctype, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let idat = packer.finish().unwrap();
    for (kind, body) in [(b"IHDR", &head[..]), (b"PLTE", palette), (b"IDAT", &idat)] {
        if !body.is_empty() {
            out.extend((body.len() as u32).to_be_bytes());
            out.extend([&kind[..], body, &[0; 4]].concat()); // the reader asks for no checksum
        }
    }
    out
}

/// A file of this test's own.
fn file(name: &str, data: &[u8]) -> std::path::PathBuf {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, data).unwrap();
    path
}

#[test]
fn the_png_reader() {
    let (width, height) = (13, 11);
    for (ctype, depth) in [
        (0, 1),
        (0, 2),
        (0, 4),
        (0, 8),
        (2, 8),
        (6, 8),
        (3, 1),
        (3, 2),
        (3, 4),
        (3, 8),
    ] {
        let mut rng = Rng::new((ctype as u32) << 4 | depth as u32);
        let top = (1 << depth) - 1;
        let palette = rng.bytes(if ctype == 3 { 3 * (top + 1) } else { 0 });
        let (mut rows, mut colours) = (Vec::new(), Vec::new());
        for _ in 0..height {
            let samples: Vec<usize> = (0..width * channels(ctype))
                .map(|_| rng.below(top as u32 + 1) as usize)
                .collect();
            let mut row = vec![0; (samples.len() * depth).div_ceil(8)];
            for (i, value) in samples.iter().enumerate() {
                row[i * depth / 8] |= (value << (8 - depth - i * depth % 8)) as u8;
            }
            rows.push(row);
            for pixel in samples.chunks(channels(ctype)) {
                colours.push(match ctype {
                    3 => [0, 1, 2].map(|c| palette[pixel[0] * 3 + c] as usize),
                    0 => [pixel[0] * 255 / top; 3],
                    _ => [pixel[0], pixel[1], pixel[2]],
                });
            }
        }
        let path = file(
            &format!("{ctype}-{depth}.png"),
            &png(&rows, width, depth, ctype, &palette),
        );
        let expected: Vec<u32> = colours
            .iter()
            .map(|c| (c[0] << 16 | c[1] << 8 | c[2]) as u32)
            .collect();
        assert!(read_rgb888(&path) == Ok((expected, width, height)));
        // a channel of 5 bits is the nearest: no eight-bit value lies half way between two
        let five = |c: usize| (c * 62 + 255) / 510;
        let words: Vec<u16> = colours
            .iter()
            .map(|c| (five(c[0]) | five(c[1]) << 5 | five(c[2]) << 10) as u16)
            .collect();
        assert!(read_rgb555(&path) == Ok((words, width, height)));
    }
}

#[test]
fn the_png_reader_knows_the_four_greys() {
    for (ctype, depth) in [(0u8, 1), (0, 2), (0, 8), (2, 8), (3, 2)] {
        let greys: &[u8] = if depth == 1 {
            &[0, 255]
        } else {
            &[0, 85, 170, 255]
        };
        let thrice: Vec<u8> = greys.iter().flat_map(|&grey| [grey; 3]).collect();
        let row = match (ctype, depth) {
            (_, 1) => vec![0x40],
            (_, 2) => vec![0x1B],
            (0, _) => greys.to_vec(),
            _ => thrice.clone(),
        };
        let palette = if ctype == 3 { &thrice[..] } else { &[] };
        let rows = vec![row; 6];
        let path = file(
            &format!("grey-{ctype}-{depth}.png"),
            &png(&rows, greys.len(), depth, ctype, palette),
        );
        let shades: Vec<u8> = greys.iter().map(|grey| 3 - grey / 85).collect();
        assert_eq!(read_shades(&path), Ok((shades.repeat(6), greys.len(), 6)));
    }
    let path = file("no-grey.png", &png(&[vec![0x55, 0x55, 0x56]], 1, 8, 2, &[]));
    assert!(read_shades(&path).is_err());
}

// -- pins ----------------------------------------------------------------------------

/// Every phase of a cycle against the dots, with each wait: a program meets some of them after a
/// speed switch only.
fn phases(waits: std::ops::Range<usize>) -> impl Iterator<Item = (i32, usize)> {
    (0..4).flat_map(move |phase| waits.clone().map(move |wait| (phase, wait)))
}

fn begin(name: &str, double: bool) -> GameBoy {
    let mut gb = board(name);
    gb.hw.ppu.oam.fill(0);
    double_speed(&mut gb, double);
    gb
}

/// One write to STAT or LYC in each cycle around the start of a line, and what IF and STAT show of
/// it.
fn around_a_line(name: &str, double: bool) -> Vec<u8> {
    let (mut gb, mut log) = (begin(name, double), Vec::new());
    for (line, mode) in [(153, 1), (0, 0), (19, 0), (142, 0), (143, 0), (152, 1)] {
        let (ly, after) = (line as u8, ((line + 1) % 154) as u8);
        let mut writes = [0x00, 0x08, 0x10, 0x20, 0x40, 0x78]
            .map(|value| (0x41, value))
            .to_vec();
        writes.extend([ly, after, 200].map(|value| (0x45, value)));
        for select in [0x00, 0x08, 0x10, 0x20, 0x40, 0x48] {
            for lyc in [ly, after] {
                for &(low, value) in &writes {
                    for (phase, wait) in phases(1..8 << double as usize) {
                        write(&mut gb, 0xFF41, 0);
                        write(&mut gb, 0xFF45, lyc);
                        place(&mut gb, line, 436 + phase, mode);
                        write(&mut gb, 0xFF41, select);
                        gb.cpu.if_ = 0;
                        cycles(&mut gb, wait);
                        write(&mut gb, 0xFF00 | low, value);
                        log.push(gb.cpu.if_);
                        for address in [0xFF0F, 0xFF41, 0xFF0F] {
                            log.push(read(&mut gb, address));
                        }
                        log.push(gb.cpu.if_);
                    }
                }
            }
        }
    }
    log
}

/// In each cycle of a line, whether VRAM, OAM and the palettes take a write and give a read.
fn along_a_line(name: &str, double: bool) -> Vec<u8> {
    let (mut gb, mut log) = (begin(name, double), Vec::new());
    for address in [0x8000, 0xFE00, 0xFF69] {
        for (phase, wait) in phases(0..114 << double as usize) {
            write(&mut gb, 0xFF68, 0);
            let ppu = &mut gb.hw.ppu;
            (ppu.vram[0], ppu.oam[0], ppu.bg_pal[0]) = (0x5A, 0x5A, 0x5A);
            place(&mut gb, 20, phase, 2);
            cycles(&mut gb, wait);
            write(&mut gb, address, 0xA5);
            let ppu = &gb.hw.ppu;
            log.extend([ppu.vram[0], ppu.oam[0], ppu.bg_pal[0]]);
            log.push(read(&mut gb, address));
        }
    }
    log
}

/// How long mode 3 is when WX is written while the window is drawn.
fn window_again(name: &str, double: bool) -> Vec<u8> {
    let (mut gb, mut log) = (begin(name, double), Vec::new());
    for wx in [15, 16, 31, 63, 166] {
        for (phase, wait) in phases(20 << double as usize..60 << double as usize) {
            for (address, value) in [(0xFF40, 0xB1), (0xFF4A, 0), (0xFF4B, 7)] {
                write(&mut gb, address, value);
            }
            place(&mut gb, 20, phase, 2);
            gb.hw.ppu.wy_hit = true;
            cycles(&mut gb, wait);
            write(&mut gb, 0xFF4B, wx);
            while gb.hw.ppu.mode == 3 {
                dots(&mut gb, 1);
            }
            log.extend((gb.hw.ppu.dot as u16).to_le_bytes());
        }
    }
    log
}

/// Three VRAM DMAs of 2 KiB from an address nothing answers at.
fn from_e000(_: &str, double: bool) -> Vec<u8> {
    let mut log = Vec::new();
    for source in [0xE000, 0xE010, 0xF000] {
        let mut gb = armed(source);
        double_speed(&mut gb, double);
        for _ in 0..3 {
            write(&mut gb, 0xFF55, 0x7F);
            gb.step();
            log.extend(&gb.hw.ppu.vram[..0x2000]);
        }
    }
    log
}

#[test]
fn nothing_at_these_edges_has_moved() {
    type Kind = fn(&str, bool) -> Vec<u8>;
    let kinds: [(Kind, &[&str]); 4] = [
        (
            around_a_line,
            &["d0b871b666cc", "64a90159dc25", "8553dfbe5e07"],
        ),
        (
            along_a_line,
            &["14c632571287", "c01619253bc8", "0489342b9d48"],
        ),
        (
            window_again,
            &["ea9af2e7357c", "101ef35d4bef", "0b790418dd72"],
        ),
        (from_e000, &["-", "c0ef3640fe1c", "c0ef3640fe1c"]),
    ];
    for (n, (kind, pins)) in kinds.iter().enumerate() {
        for ((name, double), &pin) in [("dmg", false), ("cgb", false), ("cgb", true)]
            .iter()
            .zip(*pins)
        {
            if pin != "-" {
                let log = kind(name, *double);
                let digest = Sha256::digest(&log);
                let got: String = digest[..6].iter().map(|b| format!("{b:02x}")).collect();
                assert_eq!(got, pin, "{n} {name} {double}");
            }
        }
    }
}
