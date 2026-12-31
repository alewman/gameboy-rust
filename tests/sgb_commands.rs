// SPDX-License-Identifier: MIT
//! The SGB's palette and attribute commands with random data, against Pan Docs, and the picture
//! they colour (gameboy-python `tests/test_sgb_commands.py`). `sgb.rs` has a worked example of
//! each.
//!
//! Pages: SGB_Command_Packet.md, SGB_Command_Palettes.md, SGB_Command_Attribute.md,
//! SGB_Color_Palettes.md, SGB_VRAM_Transfer.md, SGB_Command_Multiplayer.md.

mod common;

use common::{image, power_on, write, Rng, LOOP};
use gameboy_rust::sgb::{rgb_bytes, Icd, SuperGameBoy, GREY_RAMP};
use gameboy_rust::GameBoy;

const W: usize = 20;
const H: usize = 18;

/// A game that may use the SGB.
fn machine() -> GameBoy {
    let mut rom = image(&LOOP, 0, 0, 0);
    (rom[0x146], rom[0x14B]) = (0x03, 0x33);
    let mut gb = power_on(&rom, "sgb");
    gb.attach_sgb(GREY_RAMP).unwrap();
    gb
}

fn sgb(gb: &mut GameBoy) -> &mut SuperGameBoy {
    gb.hw.sgb.as_deref_mut().unwrap()
}

fn fresh(rng: &mut Rng) -> GameBoy {
    let mut gb = machine();
    sgb(&mut gb).attr_map = (0..W * H).map(|_| rng.below(4) as u8).collect();
    gb
}

fn pulse(gb: &mut GameBoy, lines: u8) {
    gb.joypad_write(lines);
    gb.joypad_write(0x30);
}

/// A packet's 128 bits, the lowest of each byte first, and its stop bit, as P1's select lines.
fn bits(packet: &[u8]) -> Vec<u8> {
    assert_eq!(packet.len(), 16);
    let all = (0..128).map(|n| packet[n / 8] >> (n % 8) & 1);
    all.chain([0]).map(|bit| 0x20 >> bit).collect()
}

fn send(gb: &mut GameBoy, packet: &[u8]) {
    gb.joypad_write(0x30);
    pulse(gb, 0x00);
    for lines in bits(packet) {
        pulse(gb, lines);
    }
}

fn command(gb: &mut GameBoy, code: u8, data: &[u8]) {
    let packets = (data.len() + 1).div_ceil(16);
    let mut body = vec![code << 3 | packets as u8];
    body.extend(data);
    body.resize(packets * 16, 0);
    for packet in body.chunks(16) {
        send(gb, packet);
    }
}

fn little(words: &[u16]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

fn colours(rng: &mut Rng, count: usize) -> Vec<u16> {
    (0..count).map(|_| rng.below(0x8000) as u16).collect()
}

#[test]
fn the_four_palette_commands() {
    for (code, first, second) in [(0x00, 0, 1), (0x01, 2, 3), (0x02, 0, 3), (0x03, 1, 2)] {
        let mut rng = Rng::new(code as u32);
        let mut gb = fresh(&mut rng);
        let words = colours(&mut rng, 7);
        let mut expected = sgb(&mut gb).cgram.clone();
        command(&mut gb, code, &little(&words));
        for palette in 0..4 {
            expected[palette * 16] = words[0];
        }
        expected[first * 16 + 1..first * 16 + 4].copy_from_slice(&words[1..4]);
        expected[second * 16 + 1..second * 16 + 4].copy_from_slice(&words[4..7]);
        assert_eq!(sgb(&mut gb).cgram, expected, "{code}");
    }
}

/// The two-bit value `n` of packed bytes, the first in the highest bits.
fn packed(data: &[u8], n: usize) -> u8 {
    data[n / 4] >> (6 - n % 4 * 2) & 3
}

/// What the page's description of one command makes of the 20 x 18 map.
fn attributes(code: u8, data: &[u8], old: &[u8]) -> Vec<u8> {
    let mut map = old.to_vec();
    let cells = || (0..H).flat_map(|y| (0..W).map(move |x| (x, y)));
    match code {
        0x04 => {
            for set in data[1..].chunks(6).take(data[0] as usize) {
                let (control, colours) = (set[0], set[1]);
                let [x1, y1, x2, y2] = [2, 3, 4, 5].map(|n| set[n] as usize);
                // inside, surrounding line, outside
                let mut parts = [0, 1, 2]
                    .map(|part| (control >> part & 1 != 0).then_some(colours >> (2 * part) & 3));
                match parts {
                    [Some(one), None, None] | [None, None, Some(one)] => parts[1] = Some(one),
                    _ => {}
                }
                for (x, y) in cells() {
                    let part = if x1 < x && x < x2 && y1 < y && y < y2 {
                        0
                    } else if (x1..=x2).contains(&x) && (y1..=y2).contains(&y) {
                        1
                    } else {
                        2
                    };
                    if let Some(palette) = parts[part] {
                        map[y * W + x] = palette;
                    }
                }
            }
        }
        0x05 => {
            for line in &data[1..1 + data[0] as usize] {
                for (x, y) in cells() {
                    let at = if line >> 7 != 0 { y } else { x };
                    if at == *line as usize & 31 {
                        map[y * W + x] = line >> 5 & 3;
                    }
                }
            }
        }
        0x06 => {
            for (x, y) in cells() {
                let at = if data[0] >> 6 & 1 != 0 { y } else { x };
                let shift = match at.cmp(&(data[1] as usize)) {
                    std::cmp::Ordering::Less => 2,
                    std::cmp::Ordering::Equal => 4,
                    std::cmp::Ordering::Greater => 0,
                };
                map[y * W + x] = data[0] >> shift & 3;
            }
        }
        _ => {
            let (x, y) = (data[0] as usize, data[1] as usize);
            let count = data[2] as usize | (data[3] as usize) << 8;
            // the cells in the order of writing: along the rows, or down the columns
            let (start, places): (usize, Vec<usize>) = if data[4] == 0 {
                (y * W + x, (0..W * H).collect())
            } else {
                (x * H + y, (0..W * H).map(|n| n % H * W + n / H).collect())
            };
            for (n, &place) in places[start..].iter().take(count).enumerate() {
                map[place] = packed(&data[5..], n);
            }
        }
    }
    map
}

fn attribute_data(code: u8, rng: &mut Rng) -> Vec<u8> {
    match code {
        0x04 => {
            let count = rng.range(1, 19);
            let mut data = vec![count as u8];
            for _ in 0..count {
                let (x, y) = (rng.sample(0, W as i32, 2), rng.sample(0, H as i32, 2));
                data.extend([rng.below(8) as u8, rng.below(64) as u8]);
                data.extend([x[0], y[0], x[1], y[1]].map(|v| v as u8));
            }
            data
        }
        0x05 => {
            let count = rng.choice(&[1, 5, 14, 15, 110]);
            let mut data = vec![count as u8];
            data.extend(rng.bytes(count));
            data
        }
        0x06 => {
            let across = rng.flag();
            let at = rng.below(if across { H } else { W } as u32) as u8;
            vec![(across as u8) << 6 | rng.below(64) as u8, at]
        }
        _ => {
            let count: usize = rng.choice(&[1, 7, 40, 41, 359, 360]);
            let (x, y) = if count > 300 {
                (0, 0)
            } else {
                (rng.below(W as u32) as u8, rng.below(H as u32) as u8)
            };
            let mut data = vec![x, y, count as u8, (count >> 8) as u8, rng.flag() as u8];
            data.extend(rng.bytes(count.div_ceil(4)));
            data
        }
    }
}

#[test]
fn the_attribute_commands() {
    for code in [0x04, 0x05, 0x06, 0x07] {
        let mut rng = Rng::new(code as u32);
        for _ in 0..40 {
            let mut gb = fresh(&mut rng);
            let data = attribute_data(code, &mut rng);
            let expected = attributes(code, &data, &sgb(&mut gb).attr_map);
            command(&mut gb, code, &data);
            assert_eq!(sgb(&mut gb).attr_map, expected, "{code} {data:02X?}");
        }
    }
}

/// SGB_Command_Attribute.md: the files are $00-$2C; the others leave the map alone.
fn file(number: u8, files: &[u8], old: &[u8]) -> Vec<u8> {
    if number > 0x2C {
        return old.to_vec();
    }
    let at = number as usize * 90;
    (0..W * H).map(|n| packed(&files[at..at + 90], n)).collect()
}

#[test]
fn pal_set_and_attr_set_take_from_the_transferred_tables() {
    let mut rng = Rng::new(9);
    for _ in 0..60 {
        let mut gb = fresh(&mut rng);
        let (tables, files) = (colours(&mut rng, 2048), rng.bytes(90 * 45));
        let unit = sgb(&mut gb);
        unit.system_palettes = tables.clone();
        unit.attr_files = files.clone();
        unit.mask = 1;
        let numbers = [(); 4].map(|_| rng.below(512) as u16);
        let flags = rng.byte();
        let mut map = unit.attr_map.clone();
        let mut data = little(&numbers);
        data.push(flags);
        command(&mut gb, 0x0A, &data);
        let unit = sgb(&mut gb);
        for (palette, number) in numbers.into_iter().enumerate() {
            let mut row = tables[number as usize * 4..][..4].to_vec();
            row[0] = tables[numbers[0] as usize * 4];
            assert_eq!(unit.cgram[palette * 16..palette * 16 + 4], row);
        }
        if flags & 0x80 != 0 {
            map = file(flags & 0x3F, &files, &map);
        }
        assert_eq!(unit.attr_map, map, "{flags:02X}");
        assert_eq!(unit.mask, (flags & 0x40 == 0) as u8);
        unit.mask = 1;
        let value = rng.below(128) as u8;
        command(&mut gb, 0x16, &[value]);
        let unit = sgb(&mut gb);
        assert_eq!(
            unit.attr_map,
            file(value & 0x3F, &files, &map),
            "{value:02X}"
        );
        assert_eq!(unit.mask, (value & 0x40 == 0) as u8);
    }
}

#[test]
fn the_attribute_files_end_at_2c() {
    let mut gb = fresh(&mut Rng::new(1));
    sgb(&mut gb).attr_files.fill(0xFF);
    let old = sgb(&mut gb).attr_map.clone();
    for number in 0x2D..0x40 {
        command(&mut gb, 0x16, &[number]);
        assert_eq!(sgb(&mut gb).attr_map, old, "{number:02X}");
    }
    command(&mut gb, 0x16, &[0x2C]);
    assert_eq!(sgb(&mut gb).attr_map, [3; W * H]);
}

/// A random picture: 256 tiles of it as VRAM data, and each pixel through its cell's palette with
/// shade 0 the backdrop, at (48, 40) of the border's layer, one line up on the screen.
#[test]
fn the_screen_as_transferred_and_as_coloured() {
    let mut rng = Rng::new(3);
    let mut gb = fresh(&mut rng);
    let picture: Vec<u8> = (0..160 * 144).map(|_| rng.below(4) as u8).collect();
    let unit = sgb(&mut gb);
    for palette in 0..4 {
        unit.cgram[palette * 16] = 0x1234;
        unit.cgram[palette * 16 + 1..][..3].copy_from_slice(&colours(&mut rng, 3));
    }
    unit.lcd = picture.clone();
    unit.shown = picture.clone();
    let data = unit.screen_data();
    for tile in 0..256 {
        for (row, column) in (0..64).map(|n| (n / 8, n % 8)) {
            let at = tile * 16 + row * 2;
            let [low, high] = [data[at], data[at + 1]].map(|byte| byte >> (7 - column) & 1);
            let pixel = picture[(tile / W * 8 + row) * 160 + tile % W * 8 + column];
            assert_eq!(low | high << 1, pixel, "{tile} {row} {column}");
        }
    }
    let out = gb.sgb_render();
    assert_eq!(out.len(), 256 * 224);
    let unit = sgb(&mut gb);
    for (n, &pixel) in out.iter().enumerate() {
        let (x, y) = ((n % 256).wrapping_sub(48), (n / 256 + 1).wrapping_sub(40));
        let expected = if x < 160 && y < 144 {
            let palette = unit.attr_map[y / 8 * W + x / 8] as usize;
            unit.cgram[palette * 16 + picture[y * 160 + x] as usize]
        } else {
            0
        };
        assert_eq!(pixel, expected, "{n}");
    }
}

fn load(gb: &mut GameBoy, state: &[u8]) -> Result<(), String> {
    let hw = &mut gb.hw;
    let mut icd = Icd {
        joypad: &mut hw.joypad,
        boot_mapped: hw.boot_mapped,
        t: hw.t,
        irq: false,
    };
    hw.sgb.as_deref_mut().unwrap().load_state(state, &mut icd)
}

/// Random values in every field that neither runs the fade nor drives the lines survive the round
/// trip, and none lands in another's place.
#[test]
fn a_state_keeps_every_field() {
    let mut rng = Rng::new(12);
    let (mut one, mut other) = (machine(), machine());
    let s = sgb(&mut one);
    for field in [
        &mut s.bit_count,
        &mut s.players,
        &mut s.packets_due,
        &mut s.packets_got,
        &mut s.mask,
        &mut s.transfer,
        &mut s.transfer_wait,
    ] {
        *field = rng.range(1, 256) as u8;
    }
    (s.receiving, s.wait_high, s.border_loaded, s.enabled) = (true, true, true, false);
    (s.p1, s.player, s.fade_due) = (0x10, 3, 0x0123_4567_89AB_CDEF);
    s.packet = rng.bytes(16).try_into().unwrap();
    s.pads = rng.bytes(4).try_into().unwrap();
    for field in [
        &mut s.command,
        &mut s.header,
        &mut s.lcd,
        &mut s.shown,
        &mut s.attr_map,
        &mut s.attr_files,
        &mut s.tiles,
        &mut s.tiles_pending,
    ] {
        *field = rng.bytes(field.len());
    }
    for field in [
        &mut s.cgram,
        &mut s.system_palettes,
        &mut s.border_map,
        &mut s.border_map_pending,
        &mut s.border_colors_pending,
    ] {
        *field = field.iter().map(|_| rng.below(0x10000) as u16).collect();
    }
    let state = one.sgb_save_state();
    load(&mut other, &state).unwrap();
    let [one, other] = [one, other].map(|mut gb| format!("{:?}", sgb(&mut gb)));
    assert!(one == other);
}

#[test]
#[ignore = "waits for the carry of fault 6: a short SGB state panics, a long one is taken"]
fn a_state_is_taken_whole_or_not_at_all() {
    let mut gb = machine();
    let good = gb.sgb_save_state();
    let (mut long, mut version) = (good.clone(), good.clone());
    long.push(0);
    version[0] ^= 1;
    let mut short = good[..good.len() - 1].to_vec();
    short[1] ^= 0x30; // p1, the first field: it must not have moved
    for bad in [&version, &long, &short, &vec![], &good[..1].to_vec()] {
        assert!(load(&mut gb, bad).is_err(), "{} bytes", bad.len());
        assert!(gb.sgb_save_state() == good, "{} bytes", bad.len());
    }
    load(&mut gb, &good).unwrap();
}

/// MLT_REQ's three values, and an ID a step for each time P15 rises.
#[test]
fn the_players_turn() {
    for (value, order) in [
        (0, &[0, 0, 0][..]),
        (1, &[1, 0, 1, 0]),
        (3, &[1, 2, 3, 0, 1]),
    ] {
        let mut gb = machine();
        command(&mut gb, 0x11, &[value]);
        sgb(&mut gb).player = 0;
        gb.joypad_write(0x30);
        for player in order {
            pulse(&mut gb, 0x10);
            assert_eq!(gb.peek(0xFF00) & 0x0F, 0x0F - player, "{value}");
        }
    }
}

/// PAL01, all its colours $5A5A.
fn a_palette() -> Vec<u8> {
    let mut packet = vec![0x5A; 16];
    packet[0] = 0x01;
    packet
}

/// SGB_Command_Packet.md: a packet starts with a pulse of both lines, and each pulse goes back to
/// both lines high before the next.
#[test]
fn a_packet_without_its_pulses_is_nothing() {
    let mut gb = machine();
    let before = sgb(&mut gb).cgram.clone();
    for lines in bits(&a_palette()) {
        pulse(&mut gb, lines);
    }
    assert_eq!(sgb(&mut gb).cgram, before);
    gb.joypad_write(0x30);
    pulse(&mut gb, 0x00);
    for (number, lines) in bits(&a_palette()).into_iter().enumerate() {
        gb.joypad_write(lines);
        if number == 40 {
            gb.joypad_write(lines ^ 0x30);
        }
        gb.joypad_write(0x30);
    }
    assert_eq!(sgb(&mut gb).cgram, before);
    send(&mut gb, &a_palette()); // and the next one is taken
    assert_eq!(sgb(&mut gb).cgram[1], 0x5A5A);
}

/// The same through the CPU's own writes to $FF00.
#[test]
fn a_packet_from_the_bus() {
    let mut gb = machine();
    let start = [0x30, 0x00, 0x30].into_iter();
    let packet = bits(&a_palette());
    for lines in start.chain(packet.into_iter().flat_map(|lines| [lines, 0x30])) {
        write(&mut gb, 0xFF00, lines);
    }
    assert_eq!(sgb(&mut gb).cgram[1], 0x5A5A);
}

/// Red is the low five bits; each channel's top bits fill the three it lacks.
#[test]
fn snes_colours_as_rgb() {
    let words = colours(&mut Rng::new(2), 500);
    let expected: Vec<u8> = words
        .iter()
        .flat_map(|word| [0, 5, 10].map(|shift| (word >> shift & 31) as u8))
        .map(|channel| channel << 3 | channel >> 2)
        .collect();
    assert_eq!(rgb_bytes(&words), expected);
}
