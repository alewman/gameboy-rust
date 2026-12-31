// SPDX-License-Identifier: MIT
//! What a seeded fault got past the other files with, one test each, on images made here
//! (gameboy-python `tests/test_edges.py`).
//!
//! Against Pan Docs: MBC1.md, MBC3.md, MBC5.md, MBC6.md, MBC7.md, MMM01.md, Memory_Map.md,
//! STAT.md, LCDC.md, VDMA.md, Audio.md, Audio_details.md, OAM_Corruption_Bug.md, CGB_Registers.md,
//! Serial_Data_Transfer_(Link_Cable).md, The_Cartridge_Header.md, Reducing_Power_Consumption.md.
//! What needs the helpers of a cartridge's or the Super Game Boy's file is at the end of that file.
//! The last part is PINS, not truths: `pins.rs`'s first lines hold for them too, and the hashes are
//! the reference's.

mod common;

use std::io::Write;

use common::*;
use gameboy_rust::cartridge::header::{parse_header, Header};
use gameboy_rust::cartridge::Mapper;
use gameboy_rust::machines::MACHINES;
use gameboy_rust::pngread::{read_rgb555, read_rgb888, read_shades};
use gameboy_rust::ppu::IRQ_LEAD;
use gameboy_rust::testrom::{run_blargg_ram, run_blargg_serial, run_microtest, run_mooneye};
use gameboy_rust::{load_cartridge, machine, Cartridge, Clock, GameBoy};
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

/// Clocks of the DIV-APU until a sound of length 2 ends, the APU switched on in this eighth of a
/// clock's period.
fn clocks_until_off(eighth: usize, double: bool) -> u32 {
    let mut gb = begin("cgb", double);
    let period = 0x800 << double as usize; // in M-cycles
    write(&mut gb, 0xFF26, 0);
    write(&mut gb, 0xFF04, 0);
    cycles(&mut gb, period * eighth / 8 + 20);
    for (low, value) in [(0x26, 0x80), (0x17, 0xF0), (0x16, 0x3E), (0x19, 0xC0)] {
        write(&mut gb, 0xFF00 | low, value);
    }
    let (mut since, mut clocks) = (period * eighth / 8 + 24, 0);
    while read(&mut gb, 0xFF26) & 2 != 0 {
        since += 1;
        clocks += (since % period == 0) as u32;
        assert!(clocks < 9);
    }
    clocks
}

fn on_with_the_clock_high(double: bool) {
    let clocks: Vec<u32> = (0..8).map(|n| clocks_until_off(n, double)).collect();
    assert_eq!(clocks, [2, 2, 2, 2, 1, 1, 1, 1]);
}

/// The reference's docs/validation.md (SameSuite div_write_trigger_10).
#[test]
fn the_apu_switched_on_with_its_clock_high_starts_at_step_1() {
    on_with_the_clock_high(false);
}

/// Audio_details.md, "DIV-APU": the clock is DIV's bit 4, 5 in double speed; Audio.md: the APU
/// works the same.
#[test]
fn and_so_it_does_in_double_speed() {
    on_with_the_clock_high(true);
}

/// Audio_details.md, "DIV-APU": bit 4 (5 in double speed) going from 1 to 0.
#[test]
fn a_div_write_clocks_the_apu_when_the_bit_was_high() {
    for double in [false, true] {
        for (wait, clocks) in [(0x300, false), (0x500, true)] {
            let mut gb = begin("cgb", double);
            let writes = [(0x26, 0), (0x04, 0), (0x26, 0x80)];
            for (low, value) in writes
                .into_iter()
                .chain([(0x17, 0xF0), (0x16, 0x3E), (0x19, 0xC0)])
            {
                write(&mut gb, 0xFF00 | low, value);
            }
            for _ in 0..4 {
                write(&mut gb, 0xFF04, 0);
                cycles(&mut gb, wait << double as usize);
                write(&mut gb, 0xFF04, 0);
            }
            assert_eq!(read(&mut gb, 0xFF26) & 2 == 0, clocks, "{double} {wait}");
        }
    }
}

#[test]
fn a_serial_interrupt_waits_through_a_write_to_sc() {
    let mut gb = begin("dmg", false);
    write(&mut gb, 0xFF0F, 0x08);
    cycles(&mut gb, 4);
    write(&mut gb, 0xFF02, 0);
    assert_eq!(gb.cpu.if_ & 0x08, 0x08);
}

/// The reasons stand in board.rs, at each skip-boot: OBSERVED, FITTED or HYPOTHESIS.
#[test]
fn where_the_beam_and_div_are_without_a_boot_rom() {
    for (key, cgb, line, dot, counter) in [
        ("dmg", 0, 153, 396, 0xABC8),
        ("dmg-0", 0, 0x91, 228, 0x1880),
        ("sgb", 0, 153, 140, 0xD844),
        ("sgb2", 0, 153, 140, 0xD844),
        ("cgb", 0x80, 144, 164, 0x1E9C),
    ] {
        let gb = power_on(&image(&LOOP, 0, cgb, 0), key);
        let got = (gb.hw.ppu.ly, gb.hw.ppu.dot - IRQ_LEAD, gb.hw.timer.counter);
        assert_eq!(got, (line, dot, counter), "{key}");
    }
}

/// STAT.md, "Spurious STAT interrupts": also when it writes $00, here in VBlank.
#[test]
fn a_stat_write_asks_for_an_interrupt_on_a_monochrome_machine() {
    for (key, _) in MACHINES {
        let mut gb = board(key);
        write(&mut gb, 0xFF41, 0);
        place(&mut gb, 150, 100, 1);
        cycles(&mut gb, 2);
        gb.cpu.if_ = 0;
        write(&mut gb, 0xFF41, 0);
        cycles(&mut gb, 2);
        assert_eq!(gb.cpu.if_ & 2 == 0, key.starts_with("cgb"), "{key}");
    }
}

/// CGB_Registers.md, "FF4C": bit 2, and bit 3 is said to be a mode of its own.
#[test]
fn a_boot_program_chooses_compatibility_with_key0() {
    let cart = load_cartridge(&image(&LOOP, 0, 0x80, 0), Clock::Board).unwrap();
    let boot = Some(vec![0; 0x900]);
    let mut gb = GameBoy::new(cart, machine("cgb").unwrap(), boot).unwrap();
    for value in 0..=255 {
        write(&mut gb, 0xFF4C, value);
        assert_eq!(gb.hw.ppu.cgb_mode, value & 0x0C == 0, "{value}");
    }
    write(&mut gb, 0xFF50, 1);
    write(&mut gb, 0xFF4C, 0);
    assert!(!gb.hw.ppu.cgb_mode);
}

#[test]
fn the_wave_ram_from_its_first_byte_to_its_last() {
    let mut gb = begin("dmg", false);
    write(&mut gb, 0xFF1A, 0);
    for low in 0x30..0x40 {
        write(&mut gb, 0xFF00 | low, (low * 5) as u8);
    }
    for low in 0x30..0x40 {
        assert_eq!(read(&mut gb, 0xFF00 | low), (low * 5) as u8);
    }
}

/// The_Cartridge_Header.md, "0147"; the clocks of $FD and $FE, and 32 KiB for a size byte that is
/// not in its table, are the reference's own.
#[test]
fn what_a_types_name_says_and_how_big_the_image_is() {
    let kinds: Vec<u8> = (0..0x23).chain([0xFD, 0xFE, 0xFF]).collect();
    let with = |has: fn(&Header) -> bool| {
        let of = |&&kind: &&u8| {
            let mut rom = image(&[], kind, 0, 0);
            rom[0x148] = 0x52;
            has(&parse_header(&rom))
        };
        kinds.iter().filter(of).copied().collect::<Vec<u8>>()
    };
    assert_eq!(with(|header| header.rom_banks == 2), kinds);
    assert_eq!(with(|header| header.has_timer), [0x0F, 0x10, 0xFD, 0xFE]);
    assert_eq!(with(|header| header.has_rumble), [0x1C, 0x1D, 0x1E, 0x22]);
}

/// At the speed of the CPU's cycles: half a cycle's dots in double speed.
#[test]
fn the_time_goes_on_in_stop() {
    for double in [false, true] {
        let mut gb = power_on(&image(&[0x10, 0x00, 0x18, 0xFE], 0, 0x80, 0), "cgb");
        double_speed(&mut gb, double);
        while !gb.cpu.stopped {
            gb.step();
        }
        let (time, frames) = (gb.hw.t, gb.hw.ppu.frames);
        cycles(&mut gb, 114 * 154 * 2);
        assert!(gb.cpu.stopped);
        assert_eq!(gb.hw.t - time, (456 * 154 * 2) >> double as u32);
        assert_eq!(gb.hw.ppu.frames - frames, 2 >> double as u32);
    }
}

/// The store in board.rs, after Gambatte's oamdma_src*_busypush*: a DMG's cartridge gives way, its
/// WRAM does not.
#[test]
fn a_write_on_the_bus_of_an_oam_dma_goes_to_the_oam() {
    for page in [0x00u16, 0xBF, 0xC0, 0xDF] {
        let mut gb = board("dmg");
        gb.hw.cartridge.rom.fill(0x3C);
        gb.hw.wram.fill(0x3C);
        write(&mut gb, 0xFF46, page as u8);
        cycles(&mut gb, 10);
        let index = gb.hw.ppu.dma.index;
        write(&mut gb, page << 8 | 0x10, 0x55);
        cycles(&mut gb, 3);
        let moved = if page == 0xBF { 0xFF } else { 0x3C };
        let written = if page < 0xC0 { 0x55 } else { 0x14 };
        assert_eq!(gb.hw.ppu.oam[index - 1..index + 2], [moved, written, moved]);
    }
}

/// CGB_Registers.md, "FF4F".
#[test]
fn an_oam_dma_from_the_vram_reads_the_bank_that_is_mapped() {
    let mut gb = quiet("cgb");
    gb.hw.ppu.vram = Rng::new(5).bytes(0x4000);
    for bank in [0, 1] {
        write(&mut gb, 0xFF4F, bank as u8);
        write(&mut gb, 0xFF46, 0x9E);
        cycles(&mut gb, 170);
        let source = &gb.hw.ppu.vram[bank * 0x2000 + 0x1E00..][..160];
        assert_eq!(gb.hw.ppu.oam, source);
    }
}

/// On a Color. No document: Pan Docs has it as written only.
#[test]
fn ff50_shows_whether_the_boot_rom_is_mapped() {
    let cart = load_cartridge(&image(&LOOP, 0, 0, 0), Clock::Board).unwrap();
    let boot = Some(vec![0; 0x900]);
    let mut gb = GameBoy::new(cart, machine("cgb").unwrap(), boot).unwrap();
    assert_eq!(read(&mut gb, 0xFF50), 0xFE);
    write(&mut gb, 0xFF50, 1);
    assert_eq!(read(&mut gb, 0xFF50), 0xFF);
}

/// LCDC.md, "LCDC.7": white, a Color's as well.
#[test]
fn a_screen_that_is_off_is_white() {
    for (name, white) in [("dmg", 0), ("cgb", 0x7FFF)] {
        let mut gb = board(name);
        write(&mut gb, 0xFF47, 0xFF);
        gb.run_frames(2);
        write(&mut gb, 0xFF40, 0);
        assert!(gb.hw.ppu.px().framebuffer.iter().all(|&v| v == white));
    }
}

/// No document: Palettes.md calls an object's colours random. The reference's are all 0.
#[test]
fn a_color_finds_palettes_of_0_at_power_on() {
    let cart = load_cartridge(&image(&LOOP, 0, 0, 0), Clock::Board).unwrap();
    let gb = GameBoy::new(cart, machine("cgb").unwrap(), Some(vec![0; 0x900])).unwrap();
    assert_eq!([&gb.hw.ppu.bg_pal, &gb.hw.ppu.obj_pal], [&vec![0u8; 64]; 2]);
}

/// LCDC.md, "LCDC.0": outside Color mode bit 5 counts for nothing while bit 0 is off.
#[test]
fn a_window_lengthens_no_line_while_the_background_is_off() {
    for (name, ..) in MAPS {
        let length = |lcdc| {
            let mut gb = on_line(name, 20);
            let ppu = &mut gb.hw.ppu;
            (ppu.lcdc, ppu.wx, ppu.wy, ppu.wy_hit) = (lcdc, 60, 0, true);
            (0..456 * 2).fold(0, |total, _| {
                dots(&mut gb, 1);
                total + (gb.hw.ppu.mode == 3) as i32
            })
        };
        assert!(length(0xB1) > length(0x91), "{name}");
        assert_eq!(length(0xB0) > length(0x90), name == "cgb", "{name}");
    }
}

/// Reducing_Power_Consumption.md, "The bizarre case of the Game Boy STOP instruction", the
/// chart: no button held.
#[test]
fn stop_has_its_second_byte_unless_an_interrupt_is_pending() {
    for (name, ..) in MAPS {
        for pending in [false, true] {
            let mut gb = board(name);
            gb.cpu.pc = 0xC000;
            gb.hw.wram[..2].copy_from_slice(&[0x10, 0x00]);
            (gb.cpu.ime, gb.cpu.ie, gb.cpu.if_) = (false, 4, 4 * pending as u8);
            gb.step();
            assert!(gb.cpu.stopped);
            assert_eq!(gb.cpu.pc, 0xC002 - pending as u16);
        }
    }
}

/// No document: the dispatch's own push writes P1 and lets a held button's line fall.
#[test]
fn a_joypad_interrupt_raised_by_its_own_dispatch_is_lost() {
    let mut gb = quiet("dmg");
    gb.hw.joypad.pressed = 1;
    write(&mut gb, 0xFF00, 0x30);
    (gb.cpu.sp, gb.cpu.pc, gb.cpu.ime) = (0xFF02, 0xC010, true);
    (gb.cpu.ie, gb.cpu.if_) = (0x10, 0x10);
    gb.step();
    assert_eq!((gb.cpu.pc, gb.cpu.if_ & 0x1F), (0x60, 0));
    assert_eq!(gb.peek(0xFF00) & 0x3F, 0x1E); // it did fall
}

/// Of this crate's own: the reference pickles the whole CPU.
#[test]
fn a_state_keeps_each_of_the_cpus_flags() {
    let flags = |gb: &GameBoy| {
        let c = &gb.cpu;
        let started = [c.ime, c.ei_pending, c.halted, c.halt_bug];
        (started, [c.halt_dispatch, c.stopped, c.locked])
    };
    for n in 0..7 {
        let mut gb = board("dmg");
        let c = &mut gb.cpu;
        (c.ime, c.ei_pending, c.halted, c.halt_bug) = (n == 0, n == 1, n == 2, n == 3);
        (c.halt_dispatch, c.stopped, c.locked) = (n == 4, n == 5, n == 6);
        let mut other = board("dmg");
        other.load_state(&gb.save_state()).unwrap();
        assert_eq!(flags(&other), flags(&gb), "{n}");
    }
}

/// OAM_Corruption_Bug.md: "the PPU is in mode 2", so lines 0 to 143.
#[test]
fn the_oam_bug_ends_with_the_last_drawn_line() {
    for (line, mode, harmed) in [
        (143, 2, true),
        (144, 1, false),
        (150, 1, false),
        (153, 1, false),
    ] {
        let changed = (1..100).any(|wait| {
            let mut gb = begin("dmg", false);
            let before = Rng::new(wait).bytes(160);
            gb.hw.ppu.oam.copy_from_slice(&before);
            place(&mut gb, line, 0, mode);
            cycles(&mut gb, wait as usize);
            read(&mut gb, 0xFE00);
            gb.hw.ppu.oam[..] != before
        });
        assert_eq!(changed, harmed, "{line}");
    }
}

/// The IDU rests in that fetch (sm83-python, U4: DIE MODEL, not measured on a chip), so OAM is
/// harmed as by a plain read, and by any other fetch as by a read with the register's step.
#[test]
fn the_fetch_after_a_halt_bug_inside_oam_reads_without_a_step() {
    let mut apart = 0;
    for wait in 2..24 {
        let after = [(Some(true), 0), (None, 0), (Some(false), 0), (None, 1)].map(|(bug, idu)| {
            let mut gb = on_line("dmg", 30);
            cycles(&mut gb, wait);
            gb.hw.ppu.oam = Rng::new(wait as u32).bytes(160);
            (gb.cpu.pc, gb.cpu.sp) = (0xFE01, 0xDFF0);
            if let Some(bug) = bug {
                gb.cpu.halt_bug = bug;
                gb.step();
            } else {
                gb.cpu.idu = idu;
                read(&mut gb, 0xFE01);
            }
            gb.hw.ppu.oam.to_vec()
        });
        assert!(after[0] == after[1] && after[2] == after[3], "{wait}");
        apart += (after[0] != after[2]) as u32;
    }
    assert!(apart > 10);
}

/// HALT's second cycle samples IF at its start (`HALT_CYCLE_HALTED`), a rule for a CPU that then
/// halts. After the HALT bug there is no such cycle: the byte before PC makes no difference.
#[test]
fn a_halt_that_did_not_halt_delays_no_stat_interrupt() {
    for name in ["dmg", "cgb"] {
        let [plain, halt] = [0x00, 0x76].map(|before| {
            let (mut gb, mut log) = (begin(name, false), Vec::new());
            write(&mut gb, 0xC000, before);
            for address in 0xC001..0xC009 {
                write(&mut gb, address, 0x00);
            }
            for (select, line, dot, first) in [
                (0x08, 19, 448, 60),
                (0x20, 19, 440, 0),
                (0x40, 19, 440, 0),
                (0x10, 143, 440, 0),
            ] {
                for (phase, wait) in phases(first..first + 9) {
                    write(&mut gb, 0xFF41, 0);
                    write(&mut gb, 0xFF45, 20);
                    place(&mut gb, line, dot + phase, 0);
                    write(&mut gb, 0xFF41, select);
                    cycles(&mut gb, wait);
                    (gb.cpu.if_, gb.cpu.pc, gb.cpu.halt_bug) = (0, 0xC001, true);
                    for _ in 0..3 {
                        gb.step();
                        log.push(gb.cpu.if_ & 2);
                    }
                }
            }
            log
        });
        assert!(plain.contains(&0) && plain.contains(&2));
        assert_eq!(plain, halt, "{name}");
    }
}

#[test]
fn a_color_that_wakes_from_stop_has_its_memories_back() {
    let mut gb = power_on(&image(&[0x10, 0x00, 0x18, 0xFE], 0, 0x80, 0), "cgb");
    write(&mut gb, 0xFF40, 0);
    write(&mut gb, 0xFF00, 0x10); // the buttons
    let mut rng = Rng::new(3);
    let ppu = &mut gb.hw.ppu;
    ppu.vram = rng.bytes(ppu.vram.len());
    (ppu.bg_pal, ppu.obj_pal) = (rng.bytes(64), rng.bytes(64));
    let memories = |gb: &GameBoy| {
        let ppu = &gb.hw.ppu;
        [ppu.vram.clone(), ppu.bg_pal.clone(), ppu.obj_pal.clone()]
    };
    let before = memories(&gb);
    while !gb.cpu.stopped {
        gb.step();
    }
    for _ in 0..20 {
        gb.step();
    }
    assert!(gb.cpu.stopped && memories(&gb)[0] != before[0]);
    gb.set_pressed("a", true);
    for _ in 0..10 {
        gb.step();
    }
    assert!(!gb.cpu.stopped && memories(&gb) == before);
}

/// A DMG game's: the revision C's late palette writes ask for the palette of each object.
#[test]
fn a_still_picture_is_the_same_on_both_colors() {
    let [e, c] = ["cgb", "cgb-c"].map(|key| {
        let mut gb = power_on(&image(&LOOP, 0, 0, 0), key);
        let mut rng = Rng::new(4);
        gb.hw.ppu.vram = rng.bytes(gb.hw.ppu.vram.len());
        gb.hw.ppu.oam.copy_from_slice(&rng.bytes(160));
        gb.hw.ppu.obj_pal = rng.bytes(64);
        for (low, value) in [(0x40, 0x93), (0x48, 0xE4), (0x49, 0x1B)] {
            write(&mut gb, 0xFF00 | low, value);
        }
        let start = gb.hw.ppu.frames;
        while gb.hw.ppu.frames < start + 3 {
            cycles(&mut gb, 1);
        }
        gb.hw.ppu.frame.clone()
    });
    assert!(e == c);
    assert!(e.iter().collect::<std::collections::BTreeSet<_>>().len() > 6);
}

/// Each M-cycle as gameboy-trace unpacks it: the time, the kind (0 read, 1 write, 2 neither), the
/// address and the value.
#[test]
fn the_bus_log_has_a_field_for_each_part() {
    let mut gb = board("dmg");
    gb.hw.bus_log = Some(Vec::new());
    let start = gb.hw.t;
    write(&mut gb, 0xC0FF, 0xA5);
    read(&mut gb, 0xC0FF);
    cycles(&mut gb, 1);
    let fields = |word: &u64| (word >> 26, word >> 24 & 3, word >> 8 & 0xFFFF, word & 0xFF);
    let log: Vec<_> = gb.hw.bus_log.unwrap().iter().map(fields).collect();
    let expected = [
        (start + 4, 1, 0xC0FF, 0xA5),
        (start + 8, 0, 0xC0FF, 0xA5),
        (start + 12, 2, 0, 0),
    ];
    assert_eq!(log, expected);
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

/// Serial_Data_Transfer_(Link_Cable).md: SC bit 7 starts one.
#[test]
fn a_text_on_the_serial_port_has_the_bytes_that_were_started() {
    for word in ["Passed", "Failed"] {
        let text = format!("a b\n\n{word}\n");
        // each after an x that is not sent
        let sent = |byte| {
            [
                0x3E, 0x78, 0xE0, 1, 0x3E, 1, 0xE0, 2, 0x3E, byte, 0xE0, 1, 0x3E, 0x81, 0xE0, 2,
            ]
        };
        let mut code: Vec<u8> = text.bytes().flat_map(sent).collect();
        code.extend(LOOP);
        let result = run_blargg_serial(&mut power_on(&image(&code, 0, 0, 0), "dmg"), 3);
        let got = (result.protocol, result.passed, result.text);
        assert_eq!(got, ("blargg-serial", word == "Passed", text));
    }
}

#[test]
fn a_rom_that_never_ends_gets_its_frames_and_no_more() {
    for run in [run_mooneye, run_blargg_serial, run_blargg_ram] {
        let mut gb = board("dmg");
        let start = gb.hw.t;
        let result = run(&mut gb, 2);
        assert_eq!(result.protocol, "timeout");
        assert_eq!((result.t_cycles - start) / 100, 2 * 70224 / 100);
    }
}

/// As the suite's readme has them, at an ld b,b.
#[test]
fn a_mooneye_test_ends_with_its_registers() {
    for (registers, protocol, passed) in [
        ([3, 5, 8, 13, 21, 34], "mooneye", true),
        ([0x42; 6], "mooneye", false),
        ([3, 5, 8, 13, 22, 34], "timeout", false),
        ([0x42, 0x42, 0x42, 0x42, 0x42, 0], "timeout", false),
    ] {
        let load = [0x06, 0x0E, 0x16, 0x1E, 0x26, 0x2E].into_iter();
        let mut code: Vec<u8> = load.zip(registers).flat_map(|(op, v)| [op, v]).collect();
        code.extend([0x40, 0x18, 0xFD]);
        let result = run_mooneye(&mut power_on(&image(&code, 0, 0, 0), "dmg"), 2);
        let got = (result.registers, result.protocol, result.passed);
        assert_eq!(got, (registers, protocol, passed));
    }
}

#[test]
fn a_microtest_leaves_what_it_got_what_it_expected_and_its_result() {
    for result in [0x00, 0x01, 0xFF] {
        let bytes = [0x12, 0x34, result, (result != 1) as u8];
        let store = |(n, value): (u8, u8)| [0x3E, value, 0xE0, 0x80 + n];
        let mut code: Vec<u8> = (0..).zip(bytes).flat_map(store).collect();
        code.extend(LOOP);
        let shown = run_microtest(&mut power_on(&image(&code, 0, 0, 0), "dmg"), 2, false);
        assert_eq!(shown.passed, result == 1);
        assert_eq!(shown.text, "got $12 expected $34");
    }
}

#[test]
fn an_early_microtest_leaves_a_flag_in_the_vram() {
    for flag in [0x55, 0xAA] {
        let mut gb = board("dmg");
        gb.hw.ppu.vram[..2].copy_from_slice(&[flag, !flag]);
        let shown = run_microtest(&mut gb, 1, true);
        assert_eq!(shown.passed, flag == 0x55);
        assert_eq!(shown.text, format!("flag ${flag:02X}, expected $55"));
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

/// By an error or by a panic: the reader is for pictures this project made.
#[test]
fn the_png_reader_takes_no_file_that_ends_in_a_chunks_head() {
    let mut data = png(&[vec![0x40]], 2, 1, 0, &[]);
    let path = file("whole.png", &data);
    assert!(read_shades(&path).is_ok());
    data.extend(*b"\0\0\0\x01IDAT");
    let path = file("cut.png", &data);
    let result = std::panic::catch_unwind(|| read_shades(&path));
    assert!(!matches!(result, Ok(Ok(_))));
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

/// How long mode 3 is when LCDC.5 is cleared while the window is drawn, an object to come.
fn window_off(name: &str, double: bool) -> Vec<u8> {
    let (mut gb, mut log) = (begin(name, double), Vec::new());
    for scx in [0, 3] {
        for (wx, x) in [4, 12, 40, 166]
            .into_iter()
            .flat_map(|wx| [(wx, 20), (wx, 50)])
        {
            for (phase, wait) in phases(22 << double as usize..36 << double as usize) {
                gb.hw.ppu.oam[..2].copy_from_slice(&[36, x]);
                for (low, value) in [(0x40, 0xB3), (0x43, scx), (0x4A, 0), (0x4B, wx)] {
                    write(&mut gb, 0xFF00 | low, value);
                }
                place(&mut gb, 19, 448 + phase, 0);
                gb.hw.ppu.wy_hit = true;
                cycles(&mut gb, wait);
                write(&mut gb, 0xFF40, 0x93);
                while gb.hw.ppu.mode == 3 {
                    dots(&mut gb, 1);
                }
                log.extend((gb.hw.ppu.dot as u16).to_le_bytes());
            }
        }
    }
    log
}

/// The next line's mode 3 when LCDC.5 is cleared near the end of one with WX=166 (Window.md: a
/// monochrome machine's window then starts a line late), and set again.
fn window_166(name: &str, double: bool) -> Vec<u8> {
    let (mut gb, mut log) = (begin(name, double), Vec::new());
    for x in [4, 20, 90] {
        for first in 50..66 {
            for again in [0, 40, 56, 62, 200] {
                gb.hw.ppu.oam[..2].copy_from_slice(&[37, x]);
                for (low, value) in [(0x40, 0xB3), (0x43, 0), (0x4A, 0), (0x4B, 166)] {
                    write(&mut gb, 0xFF00 | low, value);
                }
                place(&mut gb, 19, 448, 0);
                gb.hw.ppu.wy_hit = true;
                cycles(&mut gb, first);
                write(&mut gb, 0xFF40, 0x93);
                cycles(&mut gb, again);
                write(&mut gb, 0xFF40, if again < 200 { 0xB3 } else { 0x93 });
                while gb.hw.ppu.ly == 20 {
                    dots(&mut gb, 1);
                }
                while gb.hw.ppu.mode != 3 {
                    dots(&mut gb, 1);
                }
                while gb.hw.ppu.mode == 3 {
                    dots(&mut gb, 1);
                }
                log.push(gb.hw.ppu.ly as u8);
                log.extend((gb.hw.ppu.dot as u16).to_le_bytes());
            }
        }
    }
    log
}

/// Which interrupt a dispatch for the joypad's takes when the PPU raises one in the middle.
fn vectors(name: &str, double: bool) -> Vec<u8> {
    let (mut gb, mut log) = (begin(name, double), Vec::new());
    for (select, line, dot, first) in [
        (0x00, 143, 420, 0),
        (0x10, 143, 420, 0),
        (0x08, 19, 448, 54 << double as usize),
        (0x20, 19, 420, 0),
        (0x40, 19, 420, 0),
    ] {
        for phase in 0..4 {
            for wait in first..first + (16 << double as usize) {
                write(&mut gb, 0xFF41, 0);
                write(&mut gb, 0xFF45, 20);
                place(&mut gb, line, dot + phase, 0);
                write(&mut gb, 0xFF41, select);
                cycles(&mut gb, wait);
                (gb.cpu.if_, gb.cpu.ie, gb.cpu.ime) = (0x10, 0x1F, true);
                (gb.cpu.pc, gb.cpu.sp) = (0x200, 0xDFF0);
                for _ in 0..2 {
                    gb.step();
                    log.extend([gb.cpu.pc as u8, gb.cpu.if_ & 31]);
                }
            }
        }
    }
    log
}

/// Whether a line's mode 3 has the window when WY moves away, or LCDC.5 is set and then WY moves
/// away, around its start.
fn window_wy(name: &str, double: bool) -> Vec<u8> {
    let (mut gb, mut log) = (begin(name, double), Vec::new());
    for n in 0..4 * 4 * (12 << double as usize) * 4 {
        let (gap, n) = (n % 4, n / 4);
        let (wait, n) = (n % (12 << double as usize), n / (12 << double as usize));
        let (phase, late, line) = (n as i32 % 4, n / 4 % 2 != 0, 20 * (n as i32 / 8));
        let (before, mode) = if line == 0 { (153, 1) } else { (line - 1, 0) };
        place(&mut gb, before, 424 + phase, mode);
        gb.hw.ppu.wy_hit = false;
        write(&mut gb, 0xFF40, if late { 0x91 } else { 0xB1 });
        write(&mut gb, 0xFF4B, 60);
        write(&mut gb, 0xFF4A, line as u8);
        cycles(&mut gb, wait);
        write(&mut gb, 0xFF40, 0xB1);
        cycles(&mut gb, gap);
        write(&mut gb, 0xFF4A, 200);
        while gb.hw.ppu.mode == 3 || gb.hw.ppu.ly != line {
            dots(&mut gb, 1);
        }
        while gb.hw.ppu.mode != 3 {
            dots(&mut gb, 1);
        }
        while gb.hw.ppu.mode == 3 {
            dots(&mut gb, 1);
        }
        log.push(gb.hw.ppu.ly as u8);
        log.extend((gb.hw.ppu.dot as u16).to_le_bytes());
    }
    log
}

/// A line's mode 3 when WX is moved on to a later tile of the window and LCDC.5 is off for a
/// moment: whether the window goes on shows in how long the object at the right waits.
fn window_pulse(name: &str, double: bool) -> Vec<u8> {
    let (mut gb, mut log) = (begin(name, double), Vec::new());
    for phase in 0..4 {
        for tile in 1..4 {
            for off in 0..24 << double as usize {
                for gap in 0..2 {
                    gb.hw.ppu.oam[..2].copy_from_slice(&[36, 130]);
                    for (low, value) in [(0x40, 0xB3), (0x43, 3), (0x4A, 0), (0x4B, 23)] {
                        write(&mut gb, 0xFF00 | low, value);
                    }
                    place(&mut gb, 19, 440 + phase, 0);
                    gb.hw.ppu.wy_hit = true;
                    cycles(&mut gb, 34 << double as usize);
                    write(&mut gb, 0xFF4B, 23 + 8 * tile);
                    cycles(&mut gb, off);
                    write(&mut gb, 0xFF40, 0x93);
                    cycles(&mut gb, gap);
                    write(&mut gb, 0xFF40, 0xB3);
                    while gb.hw.ppu.mode == 3 {
                        dots(&mut gb, 1);
                    }
                    log.push(gb.hw.ppu.ly as u8);
                    log.extend((gb.hw.ppu.dot as u16).to_le_bytes());
                }
            }
        }
    }
    log
}

/// What IF and STAT show of a write around the start of HBlank, LY=LYC holding the line high.
fn around_hblank(name: &str, double: bool) -> Vec<u8> {
    let (mut gb, mut log) = (begin(name, double), Vec::new());
    let writes = [
        (0x41, 0x00),
        (0x41, 0x08),
        (0x41, 0x40),
        (0x45, 200),
        (0x0F, 0),
    ];
    for select in [0x40, 0x48, 0x08, 0x60] {
        for (low, value) in writes {
            for (phase, wait) in phases(62 << double as usize..67 << double as usize) {
                write(&mut gb, 0xFF41, 0);
                write(&mut gb, 0xFF45, 20);
                place(&mut gb, 19, 448 + phase, 0); // a line's start ends the last HBlank
                write(&mut gb, 0xFF41, select);
                cycles(&mut gb, wait);
                gb.cpu.if_ = 0;
                cycles(&mut gb, 1);
                write(&mut gb, 0xFF00 | low, value);
                log.push(gb.cpu.if_);
                log.extend([0xFF0F, 0xFF41, 0xFF0F].map(|address| read(&mut gb, address)));
            }
        }
    }
    log
}

/// The same around the change of LY from 153 to 0 within its line.
fn line_153(name: &str, double: bool) -> Vec<u8> {
    let (mut gb, mut log) = (begin(name, double), Vec::new());
    let writes = [
        (0x0F, 0),
        (0x45, 0),
        (0x45, 5),
        (0x41, 0),
        (0x41, 0x40),
        (0x41, 0x60),
    ];
    for (select, lyc) in [0x40, 0x50, 0x60]
        .into_iter()
        .flat_map(|s| [(s, 0), (s, 153)])
    {
        for (low, value) in writes {
            for (phase, wait) in phases(2..11 << double as usize) {
                write(&mut gb, 0xFF41, 0);
                write(&mut gb, 0xFF45, lyc);
                place(&mut gb, 152, 440 + phase, 1);
                write(&mut gb, 0xFF41, select);
                gb.cpu.if_ = 0;
                cycles(&mut gb, wait);
                write(&mut gb, 0xFF00 | low, value);
                log.push(gb.cpu.if_);
                let shown = [0xFF0F, 0xFF41, 0xFF44, 0xFF41, 0xFF0F];
                log.extend(shown.map(|address| read(&mut gb, address)));
            }
        }
    }
    log
}

/// HALT at each cycle around each STAT interrupt, with and without IME: when it ends.
fn halts(name: &str, double: bool) -> Vec<u8> {
    let (mut gb, mut log) = (begin(name, double), Vec::new());
    let rom = &mut gb.hw.cartridge.rom;
    rom[0x48..0x4B].copy_from_slice(&[0x04, 0x04, 0xD9]); // inc b (twice); reti
    rom[0x200..0x20C].copy_from_slice(&[
        0x00, 0x00, 0x76, 0x3C, 0x3C, 0x3C, 0x3C, 0x3C, 0x3C, 0x3C, 0x18,
        0xFE, // halt; inc a...
    ]);
    for (select, line, dot, first) in [
        (0x08, 19, 448, 60 << double as usize),
        (0x20, 19, 440, 0),
        (0x40, 19, 440, 0),
        (0x10, 143, 440, 0),
    ] {
        for ime in [false, true] {
            for (phase, wait) in phases(first..first + 9) {
                write(&mut gb, 0xFF41, 0);
                write(&mut gb, 0xFF45, 20);
                place(&mut gb, line, dot + phase, 0);
                write(&mut gb, 0xFF41, select);
                cycles(&mut gb, wait);
                (gb.cpu.if_, gb.cpu.ie, gb.cpu.ime) = (0, 2, ime);
                (gb.cpu.pc, gb.cpu.sp, gb.cpu.a, gb.cpu.b) = (0x200, 0xDFF0, 0, 0);
                let start = gb.hw.t;
                for _ in 0..8 {
                    gb.step();
                    for _ in 0..200 {
                        if gb.cpu.halted {
                            gb.step();
                        }
                    }
                    let (cpu, since) = (&gb.cpu, (gb.hw.t - start) as u8);
                    log.extend([cpu.a, cpu.b, cpu.pc as u8, cpu.if_ & 31, since]);
                }
                gb.cpu.halted = false;
            }
        }
    }
    log
}

/// What a Color's CPU reads in the first cycles of an OAM DMA, from each bus against each.
fn dma_conflicts(_: &str, double: bool) -> Vec<u8> {
    let (mut gb, mut log) = (armed(0xC000), Vec::new());
    double_speed(&mut gb, double);
    for source in [0x12, 0x80, 0xA0, 0xC1, 0xE0] {
        for page in [0x12, 0x80, 0xA0, 0xC1, 0xD1, 0xFE] {
            for low in [0, 1, 2, 9] {
                for wait in 0..8 {
                    write(&mut gb, 0xFF46, source);
                    cycles(&mut gb, wait);
                    log.push(read(&mut gb, page << 8 | low));
                    cycles(&mut gb, 170);
                }
            }
        }
    }
    log
}

/// The picture while OAM DMAs run at any moment of it.
fn drawn_under_dma(name: &str, double: bool) -> Vec<u8> {
    let (mut gb, mut rng) = (begin(name, double), Rng::new(6));
    gb.hw.ppu.vram = rng.bytes(gb.hw.ppu.vram.len());
    (gb.hw.ppu.bg_pal, gb.hw.ppu.obj_pal) = (rng.bytes(64), rng.bytes(64));
    gb.hw.wram = rng.bytes(gb.hw.wram.len());
    write(&mut gb, 0xFF40, 0x93);
    let start = gb.hw.ppu.frames;
    while gb.hw.ppu.frames < start + 3 {
        cycles(&mut gb, rng.range(150, 260) as usize);
        write(&mut gb, 0xFF46, rng.range(0xC0, 0xD0) as u8);
    }
    // the reference's frame: a byte a pixel, two on a Color
    let bytes = 1 + gb.hw.cgb as usize;
    let frame = gb.hw.ppu.frame.iter();
    frame
        .flat_map(|pixel| pixel.to_le_bytes()[..bytes].to_vec())
        .collect()
}

/// A channel's level when its envelope is switched on in each half clock of the DIV-APU, of the
/// eight that make a step.
fn envelopes(name: &str, double: bool) -> Vec<u8> {
    let period = 0x800 << double as usize; // in M-cycles
    let mut log = Vec::new();
    for half in 0..16 {
        let mut gb = begin(name, double);
        for (low, value) in [
            (0x26, 0),
            (0x04, 0),
            (0x26, 0x80),
            (0x21, 0x80),
            (0x23, 0x80),
        ] {
            write(&mut gb, 0xFF00 | low, value);
        }
        cycles(&mut gb, period * half / 2 + 100);
        write(&mut gb, 0xFF21, 0x81 + (half % 3) as u8);
        for _ in 0..12 {
            cycles(&mut gb, period);
            log.push(gb.hw.apu.ch4.env.volume as u8);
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
    let kinds: [(Kind, &[&str]); 15] = [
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
        (
            window_off,
            &["686198c312e4", "95b4974105dd", "529a0359575a"],
        ),
        (
            window_166,
            &["76b622e14e82", "b1ca5ef6bc13", "a7b300099274"],
        ),
        (window_wy, &["d4e25ebf89af", "6a6423a9092c", "1472721115ff"]),
        (
            window_pulse,
            &["da21c2868362", "a85be73bd889", "99f8496ee741"],
        ),
        (
            around_hblank,
            &["b19971eac131", "9c08af17efa4", "ce1353f75bf7"],
        ),
        (line_153, &["c20256356d4b", "3c7d024a27d9", "cd19ca398112"]),
        (halts, &["ed87b93701a0", "8c4d7d067f4d", "a22b9f8864be"]),
        (vectors, &["e802cfefc48f", "db51e11c2568", "5ad0664b6b32"]),
        (dma_conflicts, &["-", "3f661fd94814", "3f661fd94814"]),
        (
            drawn_under_dma,
            &["ec9443c0480e", "32ae4428f6ba", "9293f8d398ae"],
        ),
        (envelopes, &["-", "9fc27714f9c1", "9fc27714f9c1"]),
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
