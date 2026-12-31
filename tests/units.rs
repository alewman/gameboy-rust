// SPDX-License-Identifier: MIT
//! The timer, the serial port, the buttons and OAM DMA, cycle by cycle, against Pan Docs
//! (gameboy-python `tests/test_units.py`).
//!
//! Pages: Timer_and_Divider_Registers.md, Timer_Obscure_Behaviour.md, Joypad_Input.md,
//! Interrupt_Sources.md, Serial_Data_Transfer_(Link_Cable).md, OAM_DMA_Transfer.md.

mod common;

use common::*;
use gameboy_rust::GameBoy;

const DIV: u16 = 0xFF04;
const TIMA: u16 = 0xFF05;
const TMA: u16 = 0xFF06;
const TAC: u16 = 0xFF07;
const IF: u16 = 0xFF0F;
/// M-cycles between two increments ("Increment every"), and so the counter bit that falls (in T)
const EVERY: [u32; 4] = [256, 4, 16, 64];

// -- the timer -----------------------------------------------------------------------

#[test]
fn div_and_tima_count_the_system_counter() {
    for tac in 0..8u8 {
        for start in [0, 4, 0x0F8, 0x3FC, 0xFFFC] {
            let mut gb = quiet("dmg");
            write(&mut gb, TAC, tac);
            write(&mut gb, TIMA, 0x20);
            gb.hw.timer.counter = start;
            let period = EVERY[tac as usize & 3] * 4;
            for n in 1..600 {
                cycles(&mut gb, 1);
                let now = start + 4 * n;
                assert_eq!(gb.peek(DIV), (now >> 8) as u8);
                let ticks = now / period - start / period;
                let ticks = if tac & 4 != 0 { ticks } else { 0 };
                assert_eq!(gb.peek(TIMA), 0x20 + ticks as u8, "{tac} {start} {n}");
            }
        }
    }
}

/// TIMA is $FF, TMA $23, and the next M-cycle is Pan Docs' cycle A.
fn about_to_overflow() -> GameBoy {
    let mut gb = quiet("dmg");
    write(&mut gb, TMA, 0x23);
    write(&mut gb, TAC, 0x05);
    write(&mut gb, TIMA, 0xFF);
    gb.hw.timer.counter = 0x2FC;
    gb
}

fn seen(gb: &mut GameBoy) -> (u8, u8) {
    (gb.peek(TIMA), gb.peek(IF))
}

#[test]
fn the_overflow_shows_00_for_one_cycle() {
    assert_eq!(seen(&mut about_to_overflow()), (0xFF, 0xE0));
    let by_cycle = [
        (0x00, 0xE0), // A
        (0x23, 0xE4), // B
        (0x23, 0xE4),
        (0x23, 0xE4),
        (0x24, 0xE4), // four cycles after A
    ];
    for (n, expected) in by_cycle.into_iter().enumerate() {
        let [tima, flag] = [TIMA, IF].map(|address| {
            let mut gb = about_to_overflow();
            cycles(&mut gb, n);
            read(&mut gb, address)
        });
        assert_eq!((tima, flag), expected, "{n}");
    }
}

#[test]
fn writes_around_the_overflow() {
    for (in_a, in_b, expected) in [
        (Some((TIMA, 0x77)), None, (0x77, 0xE0)), // 1: as if the overflow did not happen
        (Some((DIV, 0x00)), None, (0x23, 0xE4)),  // ... which no other write does
        (Some((TAC, 0x00)), None, (0x23, 0xE4)),
        (Some((TMA, 0x45)), None, (0x45, 0xE4)),
        (None, Some((TIMA, 0x77)), (0x23, 0xE4)), // 2: ignored
        (None, Some((TMA, 0x45)), (0x45, 0xE4)),  // 3: copied as well
    ] {
        let mut gb = about_to_overflow();
        for access in [in_a, in_b] {
            match access {
                Some((address, value)) => write(&mut gb, address, value),
                None => cycles(&mut gb, 1),
            }
        }
        assert_eq!(seen(&mut gb), expected, "{in_a:?} {in_b:?}");
        write(&mut gb, TIMA, 0x99); // the cycle after B: an ordinary write again
        write(&mut gb, TMA, 0x11);
        assert_eq!(gb.peek(TIMA), 0x99);
    }
}

/// The multiplexer's output, ANDed with the enable, goes from high to low.
fn falls(before: (u32, u8), after: (u32, u8)) -> u32 {
    let level = |(counter, tac): (u32, u8)| {
        tac & 4 != 0 && counter % (EVERY[tac as usize & 3] * 4) >= EVERY[tac as usize & 3] * 2
    };
    (level(before) && !level(after)) as u32
}

/// The Color's own case, turning the timer on, "may or may not" tick: here it does not.
#[test]
fn a_write_to_tac_or_div_can_tick_tima_once() {
    let counters = [
        0x000, 0x010, 0x040, 0x0A8, 0x100, 0x200, 0x2AA, 0x3FC, 0x354, 0xFFC0,
    ];
    for (name, ..) in MAPS {
        for (old, new) in (0..64).map(|n| (n >> 3, n & 7)) {
            for counter in counters {
                let mut gb = quiet(name);
                let timer = &mut gb.hw.timer; // the writes alone, with no cycle around them
                (timer.counter, timer.tac) = (counter, old);
                timer.write_tima(0x30);
                timer.write_tac(0xF8 | new);
                let ticks = falls((counter, old), (counter, new));
                assert_eq!(timer.tima, 0x30 + ticks, "{name} {old} {new} {counter:X}");
                timer.write_tima(0x30);
                timer.write_div();
                let ticks = falls((counter, new), (0, new));
                assert_eq!(timer.tima, 0x30 + ticks, "{name} {new} {counter:X}");
                assert_eq!(timer.counter, 0);
                assert_eq!(gb.peek(TAC), 0xF8 | new);
            }
        }
    }
}

/// The counter at $3FF0 (in M-cycles), TAC $FC: $05 and $06 tick, $04 and $07 do not.
#[test]
fn pan_docs_own_example_of_the_tac_write() {
    for (value, ticks) in [(0x05, 1), (0x06, 1), (0x04, 0), (0x07, 0)] {
        let mut gb = quiet("dmg");
        (gb.hw.timer.counter, gb.hw.timer.tac) = (0x3FF0 * 4 - 4, 4);
        gb.hw.timer.tima = 0;
        write(&mut gb, TAC, value);
        assert_eq!(gb.peek(TIMA), ticks, "{value}");
    }
}

/// The write's own cycle is the page's A, so that the next one is B.
#[test]
fn an_increment_from_a_write_can_overflow() {
    for (then, expected) in [(TIMA, 0x66), (IF, 0xE4)] {
        let mut gb = quiet("dmg");
        write(&mut gb, TAC, 5);
        write(&mut gb, TIMA, 0xFF);
        write(&mut gb, TMA, 0x66);
        gb.hw.timer.counter = 0x2F8;
        write(&mut gb, DIV, 0);
        assert_eq!(read(&mut gb, then), expected);
    }
}

// -- the serial port -----------------------------------------------------------------

/// Eight shifts of the page's table, so many M-cycles apart (8192 Hz, 262144 Hz); then SC's bit 7
/// falls and the interrupt is requested.
#[test]
fn a_master_with_no_cable_shifts_in_ones() {
    for (name, control, bit) in [
        ("dmg", 0x81, 128),
        ("cgb", 0x81, 128),
        ("cgb", 0x83, 4),
        ("compat", 0x83, 128),
        ("dmg", 0x83, 128),
    ] {
        let mut gb = quiet(name);
        write(&mut gb, 0xFF01, 0x5A);
        write(&mut gb, 0xFF02, control);
        let (mut shifts, mut sb, mut t) = (Vec::new(), 0x5Au8, 0);
        while gb.peek(0xFF02) & 0x80 != 0 {
            cycles(&mut gb, 1);
            t += 1;
            assert!(t < 9 * 128 + 2, "{name} {control:02X}");
            if gb.peek(0xFF01) != sb {
                shifts.push(t);
                sb = sb << 1 | 1;
                assert_eq!(gb.peek(0xFF01), sb);
            }
        }
        // $5A changes at every shift; the last one shows with the end, a cycle later at most
        assert_eq!((sb, shifts.len()), (0xFF, 8), "{name} {control:02X}");
        assert!(shifts[..7].windows(2).all(|pair| pair[1] - pair[0] == bit));
        assert!([7 * bit, 7 * bit + 1].contains(&(t - shifts[0])));
        cycles(&mut gb, 2);
        assert_eq!((gb.peek(0xFF01), gb.peek(IF)), (0xFF, 0xE8));
        gb.cpu.if_ = 0;
        cycles(&mut gb, 9 * 128);
        assert_eq!(gb.peek(IF), 0xE0); // once
    }
}

/// A slave waits for a clock that never comes, for good; without bit 7 nothing is asked.
#[test]
fn no_transfer_without_both_bits() {
    for control in [0x80, 0x01, 0x00] {
        let mut gb = quiet("dmg");
        write(&mut gb, 0xFF01, 0x5A);
        write(&mut gb, 0xFF02, control);
        cycles(&mut gb, 3000);
        let got = [0xFF01, 0xFF02, IF].map(|address| gb.peek(address));
        assert_eq!(got, [0x5A, 0x7E | control, 0xE0]);
    }
}

#[test]
fn a_write_to_sc_starts_the_eight_bits_again() {
    let mut gb = quiet("dmg");
    write(&mut gb, 0xFF01, 0x00);
    write(&mut gb, 0xFF02, 0x81);
    while gb.peek(0xFF01) != 0x07 {
        cycles(&mut gb, 1);
    }
    write(&mut gb, 0xFF02, 0x81);
    let mut count = 0;
    while gb.peek(0xFF02) & 0x80 != 0 {
        cycles(&mut gb, 1);
        count += 1;
    }
    assert!(count > 7 * 128 && count <= 8 * 128 + 1, "{count}");
}

// -- the buttons ---------------------------------------------------------------------

/// The page's table: bits 0 to 3 of the d-pad's row, then of the buttons'.
const NAMES: [&str; 8] = ["right", "left", "up", "down", "a", "b", "select", "start"];

/// A selected row pulls its lines low; bit 5 the buttons, bit 4 the d-pad.
fn joyp(select: u8, held: u8) -> u8 {
    let pad = if select & 0x10 == 0 { held & 15 } else { 0 };
    let buttons = if select & 0x20 == 0 { held >> 4 } else { 0 };
    0xC0 | select | 0x0F & !(pad | buttons)
}

/// A line that falls requests the interrupt, by a press or by a change of row.
#[test]
fn every_button_in_every_row() {
    let mut rng = Rng::new(8);
    let flag = |before: u8, after: u8| 0xE0 | ((before & !after & 0x0F != 0) as u8) << 4;
    for _ in 0..2000 {
        let mut gb = quiet("dmg");
        let (select, other) = (rng.below(4) as u8 * 16, rng.below(4) as u8 * 16);
        let held = rng.byte() & rng.byte();
        write(&mut gb, 0xFF00, select | 0xCF);
        for (n, name) in NAMES.iter().enumerate() {
            gb.set_pressed(name, held >> n & 1 != 0);
        }
        assert_eq!(gb.peek(0xFF00), joyp(select, held));
        gb.cpu.if_ = 0;
        let (n, down) = (rng.below(8), rng.flag());
        let after = held & !(1 << n) | (down as u8) << n;
        gb.set_pressed(NAMES[n as usize], down);
        assert_eq!(gb.peek(IF), flag(joyp(select, held), joyp(select, after)));
        gb.cpu.if_ = 0;
        write(&mut gb, 0xFF00, other);
        assert_eq!(gb.peek(IF), flag(joyp(select, after), joyp(other, after)));
        assert_eq!(gb.peek(0xFF00), joyp(other, after));
    }
}

// -- OAM DMA -------------------------------------------------------------------------

/// Every byte of every memory its own function of where it is.
fn filled(name: &str) -> GameBoy {
    let (mut gb, mut rng) = (quiet(name), Rng::new(3));
    let hw = &mut gb.hw;
    hw.cartridge.rom = rng.bytes(0x8000);
    hw.cartridge.ram = rng.bytes(0x2000);
    hw.wram = rng.bytes(hw.wram.len());
    hw.ppu.vram = rng.bytes(hw.ppu.vram.len());
    hw.hram = rng.bytes(hw.hram.len());
    hw.ppu.oam.fill(0x11);
    gb
}

fn page(gb: &mut GameBoy, high: u8) -> Vec<u8> {
    (0..160).map(|i| gb.peek((high as u16) << 8 | i)).collect()
}

/// From $XX00-$XX9F. The page's range ends at $DF; past it a DMG reads WRAM's echo (Mooneye
/// oam_dma/sources-GS), and a CGB nothing.
#[test]
fn oam_dma_copies_160_bytes_one_a_cycle() {
    for name in ["dmg", "cgb"] {
        for high in 0..=0xFF {
            let mut gb = filled(name);
            let source = match (high, name) {
                (0..0xE0, _) => page(&mut gb, high),
                (_, "dmg") => {
                    let at = (high as usize) << 8 & 0x1FFF;
                    gb.hw.wram[at..at + 160].to_vec()
                }
                _ => vec![0xFF; 160],
            };
            write(&mut gb, 0xFF46, high);
            assert_eq!(gb.peek(0xFF46), high);
            cycles(&mut gb, 1); // one cycle of nothing
            for done in 0..=160 {
                let oam = &gb.hw.ppu.oam;
                assert_eq!(oam[..done], source[..done], "{name} {high:02X}");
                assert!(oam[done..].iter().all(|&b| b == 0x11), "{name} {high:02X}");
                cycles(&mut gb, 1);
            }
            assert!(!gb.hw.ppu.dma.active);
        }
    }
}

fn during_dma(name: &str, high: u8) -> GameBoy {
    let mut gb = filled(name);
    write(&mut gb, 0xFF46, high);
    cycles(&mut gb, 80);
    gb
}

/// HRAM always; OAM never; on the bus of the source, the byte that the transfer moves. VRAM has a
/// bus of its own, the cartridge and WRAM share the other.
#[test]
fn what_a_dmg_reads_during_the_transfer() {
    for high in [0x12, 0x85, 0xA3, 0xC1] {
        for address in [
            0x0000, 0x4567, 0x7FFF, 0x8000, 0x8ABC, 0x9FFF, 0xA000, 0xBFFF, 0xC000, 0xC345, 0xDFFF,
            0xE000, 0xFDFF, 0xFE00, 0xFE10, 0xFEB0, 0xFEFF, 0xFF80, 0xFFFE,
        ] {
            let mut gb = during_dma("dmg", high);
            let plain = gb.peek(address);
            let moved = gb.peek((high as u16) << 8 | 79);
            let shared = (0x8000..0xA000).contains(&address) == (high == 0x85);
            let expected = match address {
                0xFF80.. => plain,
                0xFE00.. => 0xFF,
                _ if shared => moved,
                _ => plain,
            };
            assert_eq!(read(&mut gb, address), expected, "{high:02X} {address:04X}");
        }
    }
}

/// The cartridge and WRAM have a bus each. (The page also has WRAM free during a transfer from the
/// cartridge; this board has the bank of WRAM that the DMA's address names answer there.)
#[test]
fn what_a_color_reads_during_the_transfer() {
    let free: [(u8, &[u16]); 4] = [
        (0x12, &[0x8000, 0x9FFF, 0xFF80, 0xFFFE]),
        (
            0xC1,
            &[0x0000, 0x7FFF, 0x8000, 0x9FFF, 0xA000, 0xBFFF, 0xFF80],
        ),
        (
            0x85,
            &[
                0x0000, 0x7FFF, 0xA000, 0xBFFF, 0xC000, 0xDFFF, 0xFDFF, 0xFF80,
            ],
        ),
        (0xA3, &[0x8000, 0x9FFF, 0xFF80, 0xFFFE]),
    ];
    for (high, addresses) in free {
        for &address in addresses {
            let mut gb = during_dma("cgb", high);
            let plain = gb.peek(address);
            let oam = gb.hw.ppu.oam.clone();
            assert_eq!(read(&mut gb, address), plain, "{high:02X} {address:04X}");
            assert_eq!(gb.hw.ppu.oam[..79], oam[..79]);
        }
        let mut gb = during_dma("cgb", high);
        let oam = [0xFE10, 0xFEB0].map(|address| read(&mut gb, address));
        assert_eq!(oam, [0xFF; 2]);
    }
}

/// HRAM and the other bus take them; OAM and the transfer's own bus do not.
#[test]
fn writes_during_the_transfer() {
    for (high, address, lands) in [
        (0xC1, 0xFF90, true),
        (0xC1, 0x8ABC, true),
        (0xC1, 0xC345, false),
        (0xC1, 0xA234, false),
        (0x85, 0xC345, true),
        (0x85, 0x8ABC, false),
        (0x12, 0xFE9F, false),
    ] {
        let mut gb = during_dma("dmg", high);
        let before = gb.peek(address);
        write(&mut gb, address, !before);
        cycles(&mut gb, 200);
        let expected = match address {
            0xFE9F => gb.peek((high as u16) << 8 | 0x9F),
            _ if lands => !before,
            _ => before,
        };
        assert_eq!(gb.peek(address), expected, "{high:02X} {address:04X}");
    }
}

/// The old transfer goes on through the cycle after the write (the reference's timing.md "OAM
/// DMA").
#[test]
fn a_second_write_starts_again() {
    let mut gb = filled("dmg");
    let (first, second) = (page(&mut gb, 0xC0), page(&mut gb, 0xD0));
    let hold = |gb: &GameBoy, new: usize, old: usize| {
        let oam = &gb.hw.ppu.oam;
        assert_eq!(oam[..new], second[..new]);
        assert_eq!(oam[new..old.max(new)], first[new..old.max(new)]);
        assert!(oam[old.max(new)..].iter().all(|&b| b == 0x11));
    };
    write(&mut gb, 0xFF46, 0xC0);
    cycles(&mut gb, 50);
    hold(&gb, 0, 49);
    write(&mut gb, 0xFF46, 0xD0);
    hold(&gb, 0, 50);
    cycles(&mut gb, 1);
    hold(&gb, 0, 51);
    cycles(&mut gb, 3);
    hold(&gb, 3, 51);
    cycles(&mut gb, 157);
    hold(&gb, 160, 0);
}

// -- IF ------------------------------------------------------------------------------

/// Interrupts.md: a bit written is a request like any other, the lowest bit is served first.
#[test]
fn if_can_be_written_and_the_core_clears_what_it_serves() {
    for flags in 1..32u8 {
        let mut gb = quiet("dmg");
        (gb.cpu.ie, gb.cpu.ime, gb.cpu.sp) = (0x1F, true, 0xD000);
        write(&mut gb, IF, 0xE0 | flags);
        assert_eq!(gb.peek(IF), 0xE0 | flags);
        gb.step();
        let lowest = flags.trailing_zeros();
        assert_eq!(gb.cpu.pc, 0x40 + 8 * lowest as u16);
        assert_eq!(gb.peek(IF), 0xE0 | flags & !(1 << lowest));
        assert!(!gb.cpu.ime);
    }
}
