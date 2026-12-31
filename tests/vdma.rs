// SPDX-License-Identifier: MIT
//! The Color's VRAM DMA and its speed switch, on programs made here, against Pan Docs
//! (gameboy-python `tests/test_vdma.py`).
//!
//! Pages: VDMA.md, CGB_Registers.md. `board.rs` has a destination that overflows and what $FF55
//! reads after a stop.

mod common;

use common::*;
use gameboy_rust::GameBoy;

const LINE: u64 = 456;

/// Memories of random bytes, the addresses written, the CPU in a loop of its own.
fn armed(source: u16, destination: u16, lcd: u8) -> GameBoy {
    let mut gb = quiet("cgb");
    let mut rng = Rng::new((source ^ destination) as u32);
    gb.hw.cartridge.rom = rng.bytes(0x8000);
    gb.hw.cartridge.rom[0x150..0x152].copy_from_slice(&LOOP);
    gb.hw.cartridge.ram = rng.bytes(0x2000);
    gb.hw.wram = rng.bytes(0x8000);
    gb.hw.ppu.vram.fill(0x11);
    gb.cpu.pc = 0x150;
    for (address, value) in [(0xFF51, source), (0xFF53, destination)] {
        write(&mut gb, address, (value >> 8) as u8);
        write(&mut gb, address + 1, value as u8);
    }
    write(&mut gb, 0xFF40, lcd);
    gb
}

fn bytes(gb: &mut GameBoy, from: u16, count: u16) -> Vec<u8> {
    (0..count).map(|i| gb.peek(from + i)).collect()
}

#[test]
fn a_general_transfer_copies_its_blocks_at_once() {
    for (source, destination, blocks) in [
        (0x0000, 0x8000, 1),
        (0x37FF, 0x95FF, 8), // the low four bits of both are ignored
        (0x4560, 0x0120, 3), // and so are the destination's top three
        (0xA020, 0xF340, 2),
        (0xBFF0, 0x8010, 2), // out of the cartridge into WRAM
        (0xC100, 0x9000, 0x20),
        (0xD000, 0x8800, 0x80),
    ] {
        for bank in [0, 1] {
            let mut gb = armed(source, destination, 0);
            write(&mut gb, 0xFF4F, bank);
            write(&mut gb, 0xFF70, 3);
            let from = source & 0xFFF0;
            let data = bytes(&mut gb, from, 16 * blocks);
            let at = (bank as usize) << 13 | destination as usize & 0x1FF0;
            let mut expected = vec![0x11; 0x4000];
            expected[at..at + data.len()].copy_from_slice(&data);
            write(&mut gb, 0xFF55, (blocks - 1) as u8);
            let before = gb.hw.t;
            gb.step();
            assert!(gb.hw.ppu.vram == expected, "{source:04X} {bank}");
            assert_eq!(gb.peek(0xFF55), 0xFF);
            // 8 M-cycles a block, with the CPU stopped, and one to start (the loop's own three
            // aside)
            assert_eq!((gb.hw.t - before) / 4, 3 + 1 + 8 * blocks as u64);
            assert_eq!(bytes(&mut gb, 0xFF51, 4), [0xFF; 4]);
            // the addresses have moved on: a second write to $FF55 goes on where this one ended
            let next = from as usize + data.len();
            if next < 0xE000 {
                let more = bytes(&mut gb, next as u16, 16);
                write(&mut gb, 0xFF55, 0);
                gb.step();
                let after = (bank as usize) << 13 | (destination as usize + data.len()) & 0x1FF0;
                assert_eq!(gb.hw.ppu.vram[after..after + 16], more);
            }
        }
    }
}

/// The page: ROM, cartridge RAM or WRAM; VRAM gives garbage (here $FF), the rest untested.
#[test]
fn no_byte_comes_from_vram_or_past_dfff() {
    for source in [0x8000, 0x9FF0, 0xE000, 0xFF80] {
        let mut gb = armed(source, 0x8000, 0);
        write(&mut gb, 0xFF55, 0);
        gb.step();
        assert_eq!(gb.hw.ppu.vram[..16], [0xFF; 16], "{source:04X}");
        assert_eq!(gb.hw.ppu.vram[16], 0x11);
    }
}

fn run_to(gb: &mut GameBoy, ly: i32, dot: i32) {
    while !(gb.hw.ppu.ly == ly && gb.hw.ppu.dot >= dot) {
        gb.step();
    }
}

/// Blocks that differ from the fill.
fn copied(gb: &GameBoy) -> usize {
    let blocks = gb.hw.ppu.vram[..0x2000].chunks(16);
    blocks.filter(|block| *block != [0x11; 16]).count()
}

#[test]
fn an_hblank_transfer_copies_a_block_a_line() {
    for double in [false, true] {
        let mut gb = armed(0x4000, 0x8000, 0x91);
        double_speed(&mut gb, double);
        run_to(&mut gb, 140, 100);
        write(&mut gb, 0xFF55, 0x80 | 9);
        for (ly, done) in [
            (140, 0),
            (141, 1),
            (142, 2),
            (143, 3),
            (144, 4),
            (150, 4),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
            (4, 8),
            (5, 9),
        ] {
            run_to(&mut gb, ly, 120);
            assert_eq!(copied(&gb), done, "{double} {ly}");
            assert_eq!(gb.peek(0xFF55), 9 - done as u8); // bit 7 clear: active
        }
        assert_eq!(gb.hw.ppu.ly, 5);
        let before = gb.hw.t;
        run_to(&mut gb, 6, 120);
        assert_eq!((copied(&gb), gb.peek(0xFF55)), (10, 0xFF));
        assert!((gb.hw.t - before).abs_diff(LINE) <= 16);
        run_to(&mut gb, 8, 120);
        assert_eq!(copied(&gb), 10);
        assert_eq!(gb.hw.ppu.vram[..160], gb.hw.cartridge.rom[0x4000..0x40A0]);
    }
}

#[test]
fn an_hblank_transfer_begun_in_hblank_or_with_the_lcd_off_copies_one_block() {
    let mut gb = armed(0x4000, 0x8000, 0x91);
    run_to(&mut gb, 10, 400);
    write(&mut gb, 0xFF55, 0x83);
    gb.step();
    assert_eq!(copied(&gb), 1);
    run_to(&mut gb, 11, 120);
    assert_eq!(copied(&gb), 1); // not a second in the same HBlank
    run_to(&mut gb, 12, 120);
    assert_eq!(copied(&gb), 2);

    let mut gb = armed(0x4000, 0x8000, 0);
    write(&mut gb, 0xFF55, 0x83);
    for _ in 0..400 {
        gb.step();
    }
    assert_eq!(copied(&gb), 1); // and no more until the LCD is on
}

#[test]
fn a_halted_cpu_holds_an_hblank_transfer_up() {
    let mut gb = armed(0x4000, 0x8000, 0x91);
    gb.cpu.pc = 0xC000;
    gb.hw.wram[..3].copy_from_slice(&[0x76, 0x18, 0xFE]); // halt; jr to itself
    while !(gb.hw.ppu.ly == 20 && gb.hw.ppu.dot > 100) {
        cycles(&mut gb, 1);
    }
    gb.cpu.if_ = 0;
    write(&mut gb, 0xFF55, 0x85);
    while gb.hw.ppu.ly != 30 {
        gb.step();
    }
    assert_eq!((gb.cpu.halted, copied(&gb)), (true, 0));
    (gb.cpu.ie, gb.cpu.if_) = (0x04, 0x04);
    while gb.hw.ppu.ly != 31 {
        gb.step();
    }
    assert!([1, 2].contains(&copied(&gb)), "{}", copied(&gb));
}

#[test]
fn clearing_bit_7_stops_an_hblank_transfer() {
    for remaining in [1u8, 4] {
        let done = 6 - remaining as usize;
        let mut gb = armed(0x4000, 0x8000, 0x91);
        run_to(&mut gb, 50, 100);
        write(&mut gb, 0xFF55, 0x80 | 5);
        run_to(&mut gb, 50 + done as i32, 120);
        assert_eq!((copied(&gb), gb.peek(0xFF55)), (done, remaining - 1));
        write(&mut gb, 0xFF55, remaining - 1);
        assert_eq!(gb.peek(0xFF55), 0x80 | (remaining - 1));
        run_to(&mut gb, 70, 100);
        assert_eq!(copied(&gb), done);
    }
}

/// The write that clears bit 7, at every M-cycle of a line, the one in which the HBlank's block
/// falls due included: at most that block still runs, and no other.
#[test]
#[ignore = "waits for the carry of fault 1: stopped as its block falls due, it runs the whole length"]
fn a_stop_in_any_cycle_never_starts_a_general_transfer() {
    for (double, value) in [false, true]
        .into_iter()
        .flat_map(|double| [0x00, 0x05, 0x7F].map(|value| (double, value)))
    {
        let mut done = Vec::new();
        for wait in 0..if double { 232 } else { 116 } {
            let mut gb = armed(0x4000, 0x8000, 0);
            double_speed(&mut gb, double);
            let mut program = vec![0; wait]; // nops; ldh ($55),a
            program.extend([0x3E, value, 0xE0, 0x55, 0x18, 0xFE]);
            gb.hw.cartridge.rom[0x150..][..program.len()].copy_from_slice(&program);
            write(&mut gb, 0xFF40, 0x91);
            place(&mut gb, 4, 0, 2);
            gb.hw.last_mode = 2;
            write(&mut gb, 0xFF55, 0xFF);
            run_to(&mut gb, 6, 100);
            done.push(copied(&gb));
        }
        assert!(
            done.is_sorted() && done[0] < 2,
            "{double} {value:02X} {done:?}"
        );
        assert_eq!(
            done.last(),
            Some(&(done[0] + 1)),
            "{double} {value:02X} {done:?}"
        );
    }
}

// -- the speed switch ----------------------------------------------------------------

/// After the page's own program.
fn switched() -> GameBoy {
    let program = [
        0xAF, 0xE0, 0xFF, 0x3E, 0x30, 0xE0, 0x00, 0x3E, 0x01, 0xE0, 0x4D, 0x10, 0x00, 0x18, 0xFE,
    ];
    let mut gb = power_on(&image(&program, 0, 0x80, 0), "cgb");
    while gb.cpu.pc != 0x15D || gb.cpu.halted {
        gb.step();
    }
    gb
}

#[test]
fn double_speed_doubles_the_cpus_side_and_not_the_lcds() {
    let mut gb = switched();
    assert_eq!(gb.peek(0xFF4D), 0xFE); // double, and no longer armed
    write(&mut gb, 0xFF07, 5);
    write(&mut gb, 0xFF05, 0);
    gb.hw.timer.counter &= !15;
    let at = |gb: &GameBoy| (gb.hw.ppu.ly * 456 + gb.hw.ppu.dot) as u64;
    let (start, counter, beam) = (gb.hw.t, gb.hw.timer.counter, at(&gb));
    cycles(&mut gb, 200);
    assert_eq!(gb.hw.t - start, 400); // dots: two an M-cycle
    assert_eq!(gb.hw.timer.counter - counter, 800);
    assert_eq!(gb.peek(0xFF05), 50);
    assert_eq!((at(&gb) + 154 * LINE - beam) % (154 * LINE), 400);
}

#[test]
fn the_switch_goes_back_and_only_when_armed() {
    let mut gb = switched();
    gb.cpu.pc = 0xC000;
    gb.hw.wram[..4].copy_from_slice(&[0x10, 0x00, 0x18, 0xFE]);
    write(&mut gb, 0xFF4D, 0x01);
    assert_eq!(gb.peek(0xFF4D), 0xFF);
    gb.hw.timer.counter = 0x5678;
    gb.step();
    assert_eq!(gb.peek(0xFF4D), 0x7E);
    assert_eq!(gb.peek(0xFF04), 0); // DIV is reset and stands still
    let program = [0x3E, 0x30, 0xE0, 0x00, 0x10, 0x00, 0x18, 0xFE];
    let mut gb = power_on(&image(&program, 0, 0x80, 0), "cgb");
    for _ in 0..5 {
        gb.step();
    }
    assert_eq!((gb.peek(0xFF4D), gb.cpu.stopped), (0x7E, true));
}

/// 16 M-cycles a block, which are the same 8 microseconds.
#[test]
fn a_general_transfer_takes_as_long_at_double_speed() {
    let mut gb = armed(0x4000, 0x8000, 0);
    double_speed(&mut gb, true);
    write(&mut gb, 0xFF55, 9);
    let before = gb.hw.t;
    gb.step();
    assert_eq!(copied(&gb), 10);
    assert_eq!((gb.hw.t - before) / 2, 3 + 1 + 16 * 10);
}
