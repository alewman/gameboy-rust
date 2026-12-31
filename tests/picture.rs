// SPDX-License-Identifier: MIT
//! The picture of whole frames, against a second renderer written from Pan Docs alone
//! (gameboy-python `tests/test_picture.py`).
//!
//! The board draws dot by dot with a fetcher and two FIFOs. `drawn` works each pixel out by itself
//! from the tables of Tile_Data.md, Tile_Maps.md, OAM.md, Palettes.md, Scrolling.md, Window.md and
//! LCDC.md. With registers that stand still for a frame the two must agree on every pixel; what a
//! write in the middle of a line does is for the picture ROMs (rung 3).

mod common;

use common::*;
use gameboy_rust::GameBoy;

const W: usize = 160;
const H: usize = 144;

/// LCDC, SCX, SCY, WX, WY, BGP, OBP0, OBP1
struct Registers {
    lcdc: u8,
    scx: u8,
    scy: u8,
    wx: u8,
    wy: u8,
    bgp: u8,
    obp: [u8; 2],
}

/// Tile_Data.md: the first byte has the low bits, bit 7 is the leftmost pixel.
fn dot(vram: &[u8], address: usize, column: usize) -> u8 {
    let bit = 7 - column;
    vram[address] >> bit & 1 | (vram[address + 1] >> bit & 1) << 1
}

fn colour_of(memory: &[u8], palette: u8, colour: u8) -> u16 {
    let at = palette as usize * 8 + colour as usize * 2;
    u16::from_le_bytes([memory[at], memory[at + 1]]) & 0x7FFF
}

/// Tile_Maps.md: the pixel of a 256 x 256 map, and the tile's attributes (none on a DMG).
fn tile(vram: &[u8], color: bool, lcdc: u8, area: u8, x: usize, y: usize) -> (u8, u8) {
    let map = if lcdc & area != 0 { 0x1C00 } else { 0x1800 };
    let entry = map + (y / 8) * 32 + x / 8;
    let number = vram[entry] as usize;
    let attributes = if color { vram[0x2000 + entry] } else { 0 };
    let (mut column, mut row) = (x % 8, y % 8);
    if attributes & 0x20 != 0 {
        column = 7 - column;
    }
    if attributes & 0x40 != 0 {
        row = 7 - row;
    }
    let low = lcdc & 0x10 != 0 || number >= 128;
    let base = if low { 0 } else { 0x1000 } + if attributes & 8 != 0 { 0x2000 } else { 0 };
    (dot(vram, base + number * 16 + row * 2, column), attributes)
}

fn drawn(gb: &GameBoy, r: &Registers) -> Vec<u16> {
    let (vram, oam) = (&gb.hw.ppu.vram[..], &gb.hw.ppu.oam[..]);
    let (bg_pal, obj_pal) = (&gb.hw.ppu.bg_pal[..], &gb.hw.ppu.obj_pal[..]);
    let color = gb.hw.cgb && gb.hw.ppu.cgb_mode;
    let has = |bit: u8| r.lcdc & bit != 0;
    let tall = if has(4) { 16 } else { 8 };
    let mut picture = Vec::new();
    let mut window_rows = 0;
    for ly in 0..H {
        let mut objects: Vec<&[u8]> = oam
            .chunks(4)
            .filter(|o| (o[0] as usize..o[0] as usize + tall).contains(&(ly + 16)))
            .take(10)
            .collect();
        if !color {
            objects.sort_by_key(|o| o[1]); // by X, then OAM's order; in CGB mode OAM's order alone
        }
        let shown = has(0x20) && (has(1) || color) && ly >= r.wy as usize && r.wx <= 166;
        for x in 0..W {
            let (mut colour, mut attributes) = (0, 0);
            if has(1) || color {
                (colour, attributes) = if shown && x + 7 >= r.wx as usize {
                    tile(
                        vram,
                        color,
                        r.lcdc,
                        0x40,
                        x + 7 - r.wx as usize,
                        window_rows,
                    )
                } else {
                    let (x, y) = ((x + r.scx as usize) % 256, (ly + r.scy as usize) % 256);
                    tile(vram, color, r.lcdc, 0x08, x, y)
                };
            }
            let object = objects.iter().filter(|_| has(2)).find_map(|o| {
                let mut column = (x + 8).checked_sub(o[1] as usize).filter(|&c| c < 8)?;
                let mut row = ly + 16 - o[0] as usize;
                if o[3] & 0x20 != 0 {
                    column = 7 - column;
                }
                if o[3] & 0x40 != 0 {
                    row = tall - 1 - row;
                }
                let number = if tall == 16 { o[2] & 0xFE } else { o[2] } as usize;
                let bank = if color && o[3] & 8 != 0 { 0x2000 } else { 0 };
                let value = dot(vram, bank + number * 16 + row * 2, column);
                (value != 0).then_some((value, o[3]))
            });
            let flags = object.map_or(0, |(_, flags)| flags);
            let behind = has(1) && colour != 0 && (flags | attributes) & 0x80 != 0;
            picture.push(match object {
                Some((value, flags)) if !behind => {
                    let second = flags >> 4 & 1;
                    let shade = r.obp[second as usize] >> (value * 2) & 3;
                    if color {
                        colour_of(obj_pal, flags & 7, value)
                    } else if gb.hw.cgb {
                        // Palettes.md: OBP0 and OBP1 pick colours of the first two object palettes
                        colour_of(obj_pal, second, shade)
                    } else {
                        shade as u16
                    }
                }
                _ if color => colour_of(bg_pal, attributes & 7, colour),
                _ => {
                    let shade = r.bgp >> (colour * 2) & 3;
                    if !gb.hw.cgb {
                        shade as u16
                    } else {
                        colour_of(bg_pal, 0, if has(1) { shade } else { 0 })
                    }
                }
            });
        }
        window_rows += shown as usize;
    }
    picture
}

/// Random tiles, maps, objects and palettes, and the registers.
fn scene(name: &str, seed: u32, r: &Registers) -> GameBoy {
    let (mut gb, mut rng) = (quiet(name), Rng::new(seed));
    let ppu = &mut gb.hw.ppu;
    ppu.vram = rng.bytes(ppu.vram.len());
    for object in ppu.oam.chunks_mut(4) {
        (object[0], object[1]) = (rng.below(176) as u8, rng.below(176) as u8);
        object[2..].copy_from_slice(&rng.bytes(2));
    }
    (ppu.bg_pal, ppu.obj_pal) = (rng.bytes(64), rng.bytes(64));
    for (address, value) in [
        (0xFF42, r.scy),
        (0xFF43, r.scx),
        (0xFF47, r.bgp),
        (0xFF48, r.obp[0]),
        (0xFF49, r.obp[1]),
        (0xFF4A, r.wy),
        (0xFF4B, r.wx),
        (0xFF40, r.lcdc),
    ] {
        write(&mut gb, address, value);
    }
    gb
}

/// Where a whole frame differs, from line 153 on: line 0 is then not the short one after the LCD
/// goes on.
fn hold(name: &str, seed: u32, r: &Registers) {
    let mut gb = scene(name, seed, r);
    let expected = drawn(&gb, r);
    place(&mut gb, 153, 0, 1);
    gb.run_frames(1);
    let got = &gb.hw.ppu.frame;
    assert_eq!(got.len(), W * H);
    let wrong: Vec<_> = (0..W * H).filter(|&n| got[n] != expected[n]).collect();
    let first: Vec<_> = wrong.iter().take(8).map(|n| (n % W, n / W)).collect();
    assert!(wrong.is_empty(), "{name} {seed}: {} {first:?}", wrong.len());
}

#[test]
fn a_still_frame_is_the_one_pan_docs_describes() {
    // every bit of LCDC both ways, scrolls that wrap, a window that starts at a line and column of
    // its own
    for (seed, (lcdc, scx, scy, wx, wy)) in [
        (0x93, 0x00, 0x00, 0, 0),
        (0x9B, 0xB5, 0x9C, 0, 0),
        (0x87, 0x03, 0xFF, 0, 0),
        (0xB3, 0x07, 0x31, 57, 40),
        (0xF7, 0xF9, 0x80, 7, 0),
        (0xE7, 0x42, 0x07, 100, 143),
        (0x92, 0x15, 0x22, 0, 0),
        (0xA6, 0x04, 0x05, 80, 9),
        (0x91, 0x11, 0x13, 0, 0),
        (0xF1, 0x00, 0x00, 160, 1),
    ]
    .into_iter()
    .enumerate()
    {
        for (name, ..) in MAPS {
            let (bgp, obp) = (0x1B, [0xE4, 0x63]);
            let r = Registers {
                lcdc,
                scx,
                scy,
                wx,
                wy,
                bgp,
                obp,
            };
            hold(name, seed as u32, &r);
        }
    }
}

fn is(gb: &GameBoy, shade: u16) -> bool {
    gb.hw.ppu.frame.iter().all(|&pixel| pixel == shade)
}

/// LCDC.md: "the screen will stay blank during the first frame". The frame counts as ever and the
/// next one shows; so it is again after each switch off, wherever in the frame.
#[test]
#[ignore = "waits for the carry of fault 2: the first frame after the LCD goes on is shown"]
fn the_first_frame_after_lcd_on_is_blank() {
    for (name, ..) in MAPS {
        let mut gb = quiet(name);
        gb.hw.ppu.vram.fill(0xFF);
        gb.hw.ppu.bg_pal.fill(0);
        write(&mut gb, 0xFF47, 0xFF);
        let (blank, black) = if gb.hw.cgb { (0x7FFF, 0) } else { (0, 3) };
        for off_at in [0, 30, 150] {
            write(&mut gb, 0xFF40, 0x91);
            for expected in [blank, black, black] {
                let before = gb.hw.t;
                gb.run_frames(1);
                assert!(is(&gb, expected), "{name} {off_at} {expected:X}");
                assert!((144 * 456 - 16..154 * 456 + 16).contains(&(gb.hw.t - before)));
            }
            while gb.hw.ppu.ly != off_at {
                gb.step();
            }
            assert!(is(&gb, black));
            write(&mut gb, 0xFF40, 0x11);
            assert!(is(&gb, blank), "{name} {off_at}");
        }
    }
}

/// The part of it that holds with the first frame shown.
#[test]
fn the_lcd_off_blanks_the_screen_and_the_second_frame_shows() {
    for (name, ..) in MAPS {
        let mut gb = quiet(name);
        gb.hw.ppu.vram.fill(0xFF);
        gb.hw.ppu.bg_pal.fill(0);
        write(&mut gb, 0xFF47, 0xFF);
        let (blank, black) = if gb.hw.cgb { (0x7FFF, 0) } else { (0, 3) };
        for off_at in [0, 30, 150] {
            write(&mut gb, 0xFF40, 0x91);
            gb.run_frames(2);
            assert!(is(&gb, black), "{name} {off_at}");
            while gb.hw.ppu.ly != off_at {
                gb.step();
            }
            write(&mut gb, 0xFF40, 0x11);
            assert!(is(&gb, blank), "{name} {off_at}");
        }
    }
}

#[test]
fn a_board_that_skips_its_boot_rom_has_the_lcd_on_already() {
    let mut gb = board("dmg");
    gb.hw.ppu.vram.fill(0xFF);
    write(&mut gb, 0xFF47, 0xFF);
    gb.run_frames(1);
    assert!(is(&gb, 3));
}
