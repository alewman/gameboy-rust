// SPDX-License-Identifier: MIT
//! The memory map and the I/O registers, address by address, against Pan Docs' tables
//! (gameboy-python `tests/test_registers.py`).
//!
//! Pages: Memory_Map.md, Power_Up_Sequence.md, CGB_Registers.md, VDMA.md, Palettes.md, LCDC.md,
//! and each register's own page. The sound registers belong to gb-apu-rust and are left out.

mod common;

use common::*;
use gameboy_rust::{load_cartridge, machine, Clock, GameBoy};

// (address, bits that keep what is written, bits that always read 1). An address in no table
// reads $FF whatever is written.
const KEPT: [(u8, u8, u8); 16] = [
    (0x00, 0x30, 0xCF), // JOYP, no button held
    (0x01, 0xFF, 0),
    (0x05, 0xFF, 0),
    (0x06, 0xFF, 0),
    (0x07, 0x07, 0xF8),
    (0x0F, 0x1F, 0xE0),
    (0x40, 0x7F, 0), // bit 7 stays 0 here: the LCD is off
    (0x42, 0xFF, 0),
    (0x43, 0xFF, 0),
    (0x45, 0xFF, 0),
    (0x46, 0xFF, 0),
    (0x47, 0xFF, 0),
    (0x48, 0xFF, 0),
    (0x49, 0xFF, 0),
    (0x4A, 0xFF, 0),
    (0x4B, 0xFF, 0),
];
const DMG_ONLY: [(u8, u8, u8); 1] = [(0x02, 0x81, 0x7E)];
const CGB_ONLY: [(u8, u8, u8); 12] = [
    (0x02, 0x83, 0x7C),
    (0x4D, 0x01, 0x7E),
    (0x4F, 0x01, 0xFE),
    (0x56, 0xC1, 0x3E), // bit 1: no light seen
    (0x68, 0xBF, 0x40),
    (0x6A, 0xBF, 0x40),
    (0x6C, 0x01, 0xFE),
    (0x70, 0x07, 0xF8),
    (0x72, 0xFF, 0),
    (0x73, 0xFF, 0),
    (0x74, 0xFF, 0),
    (0x75, 0x70, 0x8F),
];
// the palette indices are this board's reading: Palettes.md has them read $FF outside CGB mode,
// and says of the same registers that they behave normally there
const COMPAT_ONLY: [(u8, u8, u8); 7] = [
    (0x02, 0x81, 0x7E),
    (0x4F, 0x00, 0xFE),
    (0x68, 0xBF, 0x40),
    (0x6A, 0xBF, 0x40),
    (0x72, 0xFF, 0),
    (0x73, 0xFF, 0),
    (0x75, 0x70, 0x8F),
];

/// Held by other tests: the sound, DIV, STAT, LY, the VRAM DMA's length, the colours,
/// PCM12/34.
fn elsewhere(low: u8) -> bool {
    matches!(
        low,
        0x04 | 0x10..=0x3F | 0x41 | 0x44 | 0x55 | 0x69 | 0x6B | 0x76..=0x77
    )
}

fn all(gb: &mut GameBoy) -> Vec<u8> {
    (0xFF00..0xFF80).map(|a| gb.peek(a)).collect()
}

#[test]
fn every_register_keeps_its_bits_and_no_others() {
    for ((name, ..), only) in MAPS
        .iter()
        .zip([&DMG_ONLY[..], &CGB_ONLY[..], &COMPAT_ONLY[..]])
    {
        for low in (0..0x80).filter(|&low| !elsewhere(low)) {
            let row = only.iter().chain(&KEPT).find(|row| row.0 == low);
            let (mask, ones) = row.map_or((0, 0xFF), |row| (row.1, row.2));
            let mut gb = quiet(name);
            gb.hw.timer.tma = 0;
            for value in [0x00, 0xFF, 0x55, 0xAA, 0x0F, 0xF0, 0x33, 0x81] {
                let value = if low == 0x40 { value & 0x7F } else { value };
                write(&mut gb, 0xFF07, 0); // no tick of TIMA's own while the write is made
                gb.hw.timer.counter = 0;
                gb.hw.serial.cancel_finish();
                let before = all(&mut gb);
                write(&mut gb, 0xFF00 | low as u16, value);
                let after = all(&mut gb);
                let read = after[low as usize];
                assert_eq!(read, value & mask | ones, "{name} ${low:02X} {value:02X}");
                // the palette ports show what their index points at
                let port = [0x68, 0x6A].contains(&low).then_some(low as usize + 1);
                let moved = (0..0x80).filter(|&a| after[a] != before[a] && a != low as usize);
                for a in moved {
                    assert_eq!(Some(a), port, "{name} ${low:02X} {value:02X}");
                }
            }
        }
    }
}

#[test]
fn stat_and_ly_take_no_writes_but_the_four_selects() {
    for (name, ..) in MAPS {
        let mut gb = quiet(name);
        write(&mut gb, 0xFF45, 0x77);
        let held = gb.peek(0xFF41) & 0x04; // the LY=LYC flag stands still while the LCD is off
        for value in [0x00, 0xFF, 0x55, 0xAA] {
            write(&mut gb, 0xFF41, value);
            write(&mut gb, 0xFF44, value);
            assert_eq!(gb.peek(0xFF41), 0x80 | value & 0x78 | held);
            assert_eq!(gb.peek(0xFF44), 0);
        }
    }
}

// Pan Docs Power_Up_Sequence.md, "Hardware registers"; the sound registers, DIV, STAT and LY where
// the page gives no value, and the object palettes ("left entirely uninitialized") are left out.
// Three more, where this board does not read what the page says: a Color's SC ($7C here, $7F there)
// and $FF46 ($FF here, $00 there: C10), and an SGB's JOYP (OBSERVED $FF, there $C7 or $CF).
fn hold_at_0100(name: &str, own: &[(u8, u8)]) {
    let mut gb = board(name);
    for low in [0x01, 0x05, 0x06, 0x42, 0x43, 0x45, 0x4A, 0x4B, 0xFF] {
        assert_eq!(gb.peek(0xFF00 | low), 0, "{name} ${low:02X}");
    }
    let both = [(0x07, 0xF8), (0x0F, 0xE1), (0x40, 0x91), (0x47, 0xFC)];
    for &(low, value) in own.iter().chain(&both) {
        assert_eq!(gb.peek(0xFF00 | low as u16), value, "{name} ${low:02X}");
    }
    if !gb.hw.cgb {
        assert_eq!((gb.peek(0xFF02), gb.peek(0xFF46)), (0x7E, 0xFF));
        assert!((0xFF4C..0xFF78).all(|a| gb.peek(a) == 0xFF), "{name}");
    } else {
        for (low, value) in [
            (0x00, 0xCF),
            (0x4F, 0xFE),
            (0x72, 0),
            (0x73, 0),
            (0x75, 0x8F),
        ] {
            assert_eq!(gb.peek(0xFF00 | low), value, "{name} ${low:02X}");
        }
        assert!((0xFF51..0xFF56).all(|a| gb.peek(a) == 0xFF), "{name}");
    }
}

#[test]
fn the_registers_at_0100() {
    let abc = [(0x00, 0xCF), (0x04, 0xAB), (0x41, 0x85), (0x44, 0x00)];
    hold_at_0100("dmg", &abc);
    hold_at_0100("mgb", &abc);
    hold_at_0100("sgb", &[]);
    hold_at_0100(
        "cgb",
        &[(0x4D, 0x7E), (0x56, 0x3E), (0x70, 0xF8), (0x74, 0x00)],
    );
    let compat = [0x4D, 0x56, 0x6C, 0x70, 0x74].map(|low| (low, 0xFF));
    hold_at_0100("compat", &compat);
}

#[test]
#[ignore = "waits for the carry of fault 4: the first DMG starts from the later ones' state"]
fn the_registers_at_0100_of_the_first_dmg() {
    let own = [(0x00, 0xCF), (0x04, 0x18), (0x41, 0x81), (0x44, 0x91)];
    hold_at_0100("dmg-0", &own);
}

/// "CPU registers" of the same page: A F B C D E H L.
fn hold_cpu(machine_key: &str, cgb: u8, checksum: u8, expected: [u8; 8]) {
    let mut rom = image(&LOOP, 0, cgb, 0);
    rom[0x14D] = checksum;
    let cpu = power_on(&rom, machine_key).cpu;
    let got = [cpu.a, cpu.f, cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l];
    assert_eq!(got, expected, "{machine_key} {cgb:02X} {checksum}");
    assert_eq!((cpu.pc, cpu.sp, cpu.ime), (0x0100, 0xFFFE, false));
}

const DMG_BUT_F: [u8; 8] = [0x01, 0x80, 0x00, 0x13, 0x00, 0xD8, 0x01, 0x4D];

#[test]
fn the_cpu_at_0100() {
    hold_cpu("dmg", 0, 0, DMG_BUT_F);
    hold_cpu(
        "dmg",
        0,
        1,
        [0x01, 0xB0, 0x00, 0x13, 0x00, 0xD8, 0x01, 0x4D],
    );
    hold_cpu(
        "sgb",
        0,
        1,
        [0x01, 0x00, 0x00, 0x14, 0x00, 0x00, 0xC0, 0x60],
    );
    hold_cpu(
        "sgb2",
        0,
        1,
        [0xFF, 0x00, 0x00, 0x14, 0x00, 0x00, 0xC0, 0x60],
    );
    hold_cpu(
        "cgb",
        0x80,
        1,
        [0x11, 0x80, 0x00, 0x00, 0xFF, 0x56, 0x00, 0x0D],
    );
}

#[test]
#[ignore = "waits for the carry of fault 5: a Pocket has A = $01, not $FF"]
fn the_cpu_at_0100_of_a_pocket() {
    hold_cpu(
        "mgb",
        0,
        0,
        [0xFF, 0x80, 0x00, 0x13, 0x00, 0xD8, 0x01, 0x4D],
    );
    hold_cpu(
        "mgb",
        0,
        1,
        [0xFF, 0xB0, 0x00, 0x13, 0x00, 0xD8, 0x01, 0x4D],
    );
}

#[test]
#[ignore = "waits for the carry of fault 4: the first DMG starts from the later ones' state"]
fn the_cpu_at_0100_of_the_first_dmg() {
    for checksum in [0, 1] {
        let expected = [0x01, 0x00, 0xFF, 0x13, 0x00, 0xC1, 0x84, 0x03];
        hold_cpu("dmg-0", 0, checksum, expected);
    }
}

/// All 16 bytes of the title, the last included; HL is $991A for two sums, else $007C.
#[test]
#[ignore = "waits for the carry of fault 3: a DMG game on a Color finds one fixed B, DE and HL"]
fn a_dmg_game_on_a_color_finds_its_title_sum_in_b() {
    hold_cpu(
        "cgb",
        0,
        1,
        [0x11, 0x80, 0x00, 0x00, 0x00, 0x08, 0x00, 0x7C],
    );
    let sixteen = &[b'A'; 16][..]; // 16 x $41 = $410
    for (title, old, new, b) in [
        (sixteen, 0x01, b"\0\0", 0x10),
        (sixteen, 0x33, b"01", 0x10),
        (sixteen, 0x33, b"02", 0x00),
        (sixteen, 0x33, b"11", 0x00),
        (sixteen, 0x01, b"02", 0x10), // the new code counts only beside $33
        (sixteen, 0x34, b"01", 0x00),
        (b"C", 0x01, b"\0\0", 0x43),
        (b",,", 0x33, b"01", 0x58),
        (b"B", 0x01, b"\0\0", 0x42),
        (b"C", 0x02, b"\0\0", 0x00),
    ] {
        let mut rom = image(&LOOP, 0, 0, 0);
        rom[0x134..0x134 + title.len()].copy_from_slice(title);
        rom[0x144..0x146].copy_from_slice(new);
        rom[0x14B] = old;
        let cpu = power_on(&rom, "cgb").cpu;
        assert_eq!(cpu.b, b, "{title:?} {old:02X} {new:?}");
        let map = [0x43, 0x58].contains(&b);
        assert_eq!(cpu.hl(), if map { 0x991A } else { 0x007C });
    }
}

// -- the memory map ------------------------------------------------------------------

/// VRAM, WRAM, OAM and HRAM.
fn memories(gb: &mut GameBoy) -> [&mut Vec<u8>; 4] {
    let hw = &mut gb.hw;
    [
        &mut hw.ppu.vram,
        &mut hw.wram,
        &mut hw.ppu.oam,
        &mut hw.hram,
    ]
}

/// Memory_Map.md: which byte of which memory answers, with bank 1 of WRAM and 0 of VRAM.
fn place_of(address: usize) -> Option<(usize, usize)> {
    match address {
        0x8000..0xA000 => Some((0, address - 0x8000)),
        0xC000..0xFE00 => Some((1, address & 0x1FFF)), // $E000-$FDFF: echo of $C000-$DDFF
        0xFE00..0xFEA0 => Some((2, address - 0xFE00)),
        0xFF80..0xFFFF => Some((3, address - 0xFF80)),
        _ => None,
    }
}

#[test]
fn a_write_lands_in_one_byte_of_one_memory() {
    let edges = [
        0x8000, 0xA000, 0xC000, 0xD000, 0xE000, 0xF000, 0xFE00, 0xFEA0, 0xFF80, 0xFFFF,
    ];
    let near = edges.iter().flat_map(|&e: &usize| [e - 1, e, e + 1]);
    let addresses: Vec<usize> = near
        .chain((0x8000..0xFF00).step_by(0x111))
        .filter(|&a| a < 0x10000 && !(0xFF00..0xFF80).contains(&a))
        .collect();
    for (name, ..) in MAPS {
        let mut gb = quiet(name);
        for &address in &addresses {
            for memory in memories(&mut gb) {
                memory.fill(0x11);
            }
            write(&mut gb, address as u16, 0xA6);
            let mut hits = Vec::new();
            for (m, memory) in memories(&mut gb).into_iter().enumerate() {
                hits.extend(
                    (0..memory.len())
                        .filter(|&i| memory[i] != 0x11)
                        .map(|i| (m, i)),
                );
            }
            let place = place_of(address);
            assert_eq!(hits, Vec::from_iter(place), "{name} ${address:04X}");
            if place.is_some() {
                assert_eq!(gb.peek(address as u16), 0xA6, "{name} ${address:04X}");
            }
        }
        for address in [0x0000, 0x3FFF, 0x4000, 0x7FFF] {
            write(&mut gb, address, 0xA6);
            assert_eq!(gb.peek(address), gb.hw.cartridge.rom[address as usize]);
        }
        // no RAM: an open bus
        assert_eq!((gb.peek(0xA000), gb.peek(0xBFFF)), (0xFF, 0xFF));
    }
}

/// Memory_Map.md: $00 on a DMG while OAM is free; on a CGB E the high nibble twice.
#[test]
fn the_unusable_range() {
    let (mut dmg, mut cgb) = (quiet("dmg"), quiet("cgb"));
    for address in 0xFEA0..0xFF00 {
        assert_eq!(dmg.peek(address), 0x00);
        assert_eq!(cgb.peek(address), (address >> 4 & 0xF) as u8 * 0x11);
    }
}

/// VBK's bit 0 picks one of two VRAM banks, WBK's low three bits a WRAM bank at $D000-$DFFF and
/// its echo, where 0 means 1; $C000-$CFFF is bank 0 whatever they say.
#[test]
fn the_color_banks() {
    let mut gb = quiet("cgb");
    gb.hw.wram = (0..0x8000).map(|i| (i >> 12) as u8).collect();
    gb.hw.ppu.vram = (0..0x4000).map(|i| (i >> 13) as u8).collect();
    for value in 0..=255 {
        write(&mut gb, 0xFF70, value);
        write(&mut gb, 0xFF4F, value);
        let bank = (value & 7).max(1);
        let high = [0xD000, 0xDFFF, 0xF000, 0xFDFF].map(|a| gb.peek(a));
        let low = [0xC000, 0xCFFF, 0xE000, 0xEFFF].map(|a| gb.peek(a));
        let video = [0x8000, 0x9FFF].map(|a| gb.peek(a));
        assert_eq!((high, low, video), ([bank; 4], [0; 4], [value & 1; 2]));
    }
    write(&mut gb, 0xFF70, 5);
    write(&mut gb, 0xDABC, 0x42);
    write(&mut gb, 0xFF4F, 1);
    write(&mut gb, 0x9ABC, 0x43);
    assert_eq!((gb.hw.wram[0x5ABC], gb.hw.ppu.vram[0x3ABC]), (0x42, 0x43));
    let mut compat = quiet("compat"); // a DMG game cannot move them
    write(&mut compat, 0xFF70, 5);
    write(&mut compat, 0xFF4F, 1);
    assert_eq!((compat.hw.svbk, compat.hw.ppu.vram_bank), (1, 0));
}

/// Palettes.md: 64 bytes behind a 6-bit index, which steps after a write if bit 7 is set and never
/// after a read; while the LCD draws a write is lost but the index still steps.
#[test]
fn palette_memory() {
    fn memory(gb: &GameBoy, objects: bool) -> &[u8] {
        let ppu = &gb.hw.ppu;
        if objects {
            &ppu.obj_pal
        } else {
            &ppu.bg_pal
        }
    }
    for (index, objects) in [(0xFF68, false), (0xFF6A, true)] {
        let data = index + 1;
        let mut gb = quiet("cgb");
        let colours = Rng::new(4).bytes(64);
        write(&mut gb, index, 0x80 | 0x3E);
        for i in 0..64 {
            write(&mut gb, data, colours[(i + 0x3E) % 64]);
        }
        assert_eq!(memory(&gb, objects), colours);
        assert_eq!(gb.peek(index), 0xC0 | 0x3E); // all the way round
        for _ in 0..2 {
            assert_eq!(read(&mut gb, data), colours[0x3E]);
        }
        assert_eq!(gb.peek(index), 0xC0 | 0x3E);
        write(&mut gb, index, 0x05); // no stepping
        write(&mut gb, data, 0x12);
        write(&mut gb, data, 0x34);
        assert_eq!((memory(&gb, objects)[5], gb.peek(index)), (0x34, 0x45));
        write(&mut gb, 0xFF40, 0x91);
        write(&mut gb, index, 0x89);
        while gb.hw.ppu.read_mode != 3 {
            cycles(&mut gb, 1);
        }
        cycles(&mut gb, 1);
        write(&mut gb, data, colours[9] ^ 0xFF);
        assert_eq!((gb.peek(data), gb.peek(index)), (0xFF, 0xCA));
        assert_eq!(memory(&gb, objects)[9], colours[9]);
    }
}

fn with_boot(rom: &[u8], machine_key: &str, boot: Vec<u8>) -> GameBoy {
    let cart = load_cartridge(rom, Clock::Board).unwrap();
    GameBoy::new(cart, machine(machine_key).unwrap(), Some(boot)).unwrap()
}

/// Power_Up_Sequence.md: $0000-$00FF, on a Color $0200-$08FF too, with the header between them
/// showing; a 1 in $FF50's bit 0 takes it away for good.
#[test]
fn the_boot_rom_lies_over_the_cartridge_until_ff50() {
    for (key, size) in [("dmg", 0x100), ("sgb", 0x100), ("cgb", 0x900)] {
        let mut rng = Rng::new(size as u32);
        let (boot, mut rom) = (rng.bytes(size), rng.bytes(0x8000));
        rom[0x147..0x14A].fill(0);
        let mut gb = with_boot(&rom, key, boot.clone());
        for a in 0..0x1000 {
            let over = a < size && !(0x100..0x200).contains(&a);
            let expected = if over { boot[a] } else { rom[a] };
            assert_eq!(gb.peek(a as u16), expected, "{key} ${a:04X}");
        }
        write(&mut gb, 0xFF50, 0xFE);
        assert_eq!(gb.peek(0x0000), boot[0]);
        write(&mut gb, 0xFF50, 0x01);
        write(&mut gb, 0xFF50, 0x00);
        assert!((0..0x1000).all(|a| gb.peek(a) == rom[a as usize]), "{key}");
    }
}

/// CGB_Registers.md: OPRI takes effect while the boot ROM is there; a game's write is only kept.
/// Bit 0 clear: OAM's order, set: X.
#[test]
fn the_boot_rom_chooses_the_objects_priority() {
    let mut gb = with_boot(&image(&LOOP, 0, 0x80, 0), "cgb", vec![0; 0x900]);
    for value in [0x01, 0xFE, 0xFF, 0x00] {
        write(&mut gb, 0xFF6C, value);
        assert_eq!(gb.hw.ppu.opri, value & 1);
        assert_eq!(gb.peek(0xFF6C), 0xFE | value & 1);
    }
    let mut gb = quiet("cgb");
    write(&mut gb, 0xFF6C, 1);
    assert_eq!((gb.hw.ppu.opri, gb.peek(0xFF6C)), (0, 0xFF));
    let mut gb = quiet("compat");
    write(&mut gb, 0xFF6C, 0);
    assert_eq!((gb.hw.ppu.opri, gb.peek(0xFF6C)), (1, 0xFF));
}

/// Rendering.md's table: VRAM not in mode 3, OAM not in modes 2 and 3. A locked read gives $FF and
/// a locked write is lost.
#[test]
fn what_the_cpu_can_reach_in_each_mode() {
    for mode in 0..4 {
        let mut gb = board("dmg");
        let ppu = |gb: &GameBoy| (gb.hw.ppu.read_mode, gb.hw.ppu.mode, gb.hw.ppu.ly);
        while !matches!(ppu(&gb), (a, b, 5 | 145) if a == mode && b == mode) {
            cycles(&mut gb, 1);
        }
        for (address, objects, at, free) in [
            (0x9234, false, 0x1234, mode != 3),
            (0xFE57, true, 0x57, mode < 2),
        ] {
            memories(&mut gb)[2 * objects as usize][at] = 0x3C;
            let expected = if free { 0x3C } else { 0xFF };
            assert_eq!(read(&mut gb, address), expected, "{mode} ${address:04X}");
            write(&mut gb, address, 0xC3);
            let expected = if free { 0xC3 } else { 0x3C };
            let kept = memories(&mut gb)[2 * objects as usize][at];
            assert_eq!(kept, expected, "{mode} ${address:04X}");
        }
        assert_eq!(gb.peek(0xFEA0), if mode < 2 { 0x00 } else { 0xFF });
    }
}
