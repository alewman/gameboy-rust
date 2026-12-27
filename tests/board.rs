// SPDX-License-Identifier: MIT
//! Board tests that need no ROM files: a small program built in place (CI runs these; the
//! lockstep and suite rungs need the reference and the test ROMs and run by hand).

use gameboy_rust::board::{IrqBoard, IrqCtx};
use gameboy_rust::cartridge::parse_header;
use gameboy_rust::ppu::Ppu;
use gameboy_rust::{load_cartridge, machine, Clock, GameBoy, CGB, DMG_B};
use sm83::Sm83;

const FRAME: u64 = 70224;

/// A 32 KiB ROM-only image: LCD on, a loop that counts in WRAM, writes the count to SB, starts a
/// transfer and halts until the serial interrupt.
fn program() -> Vec<u8> {
    let mut rom = vec![0u8; 0x8000];
    let code: &[u8] = &[
        0x3E, 0x08, // LD A,$08 (IE: serial)
        0xE0, 0xFF, // LDH ($FF),A
        0xFB, // EI
        0x21, 0x00, 0xC0, // LD HL,$C000
        0x34, // loop: INC (HL)
        0x7E, // LD A,(HL)
        0xE0, 0x01, // LDH ($01),A
        0x3E, 0x81, // LD A,$81
        0xE0, 0x02, // LDH ($02),A
        0x76, // HALT
        0x00, // NOP
        0x18, 0xF4, // JR loop
    ];
    rom[0x100..0x104].copy_from_slice(&[0x00, 0xC3, 0x50, 0x01]); // NOP; JP $0150
    rom[0x150..0x150 + code.len()].copy_from_slice(code);
    rom[0x58] = 0xD9; // RETI at the serial vector
    rom
}

#[test]
fn header_of_the_program() {
    let header = parse_header(&program());
    assert_eq!(header.board.name(), "rom");
    assert_eq!(header.rom_banks, 2);
}

#[test]
fn serial_output_counts() {
    let cart = load_cartridge(&program(), Clock::Board).unwrap();
    let mut gb = GameBoy::new(cart, DMG_B, None).unwrap();
    gb.run_frames(20);
    let out = &gb.hw.serial.output;
    assert!(
        out.len() > 10,
        "{} bytes, pc {:04x}, frames {}",
        out.len(),
        gb.cpu.pc,
        gb.hw.ppu.frames
    );
    assert!(out.windows(2).all(|w| w[1] == w[0].wrapping_add(1)));
}

#[test]
fn save_state_round_trip() {
    for machine in [DMG_B, CGB] {
        let make = || {
            GameBoy::new(
                load_cartridge(&program(), Clock::Board).unwrap(),
                machine,
                None,
            )
        };
        let mut a = make().unwrap();
        a.run_frames(5);
        let state = a.save_state();
        // a new console loaded from the state goes on exactly as the one that saved it, APU
        // included
        let mut c = make().unwrap();
        c.load_state(&state).unwrap();
        for gb in [&mut a, &mut c] {
            gb.run_frames(5);
        }
        assert_eq!(a.save_state(), c.save_state());
        assert_eq!(a.hw.serial.output, c.hw.serial.output);
        assert_eq!(a.hw.ppu.frame, c.hw.ppu.frame);
        assert_eq!(a.hw.apu.capture_state(), c.hw.apu.capture_state());
    }
}

// -- the board run as a host runs it, and the Color's VRAM DMA ------------------------------

/// `program` at $0100; every 16-byte block of the second ROM bank holds its own number.
fn board(program: &[u8], machine_key: &str) -> GameBoy {
    let mut rom = vec![0u8; 0x8000];
    rom[0x100..0x100 + program.len()].copy_from_slice(program);
    rom[0x143] = 0x80;
    for (i, byte) in rom.iter_mut().enumerate().skip(0x4000) {
        *byte = ((i >> 4) & 0x3F) as u8 + 0x40;
    }
    let cart = load_cartridge(&rom, Clock::Board).unwrap();
    GameBoy::new(cart, machine(machine_key).unwrap(), None).unwrap()
}

/// LD A,value; LDH (register),A
fn ldh(register: u8, value: u8) -> Vec<u8> {
    vec![0x3E, value, 0xE0, register]
}

/// LDH A,(register); LDH (at),A
fn keep(register: u8, at: u8) -> Vec<u8> {
    vec![0xF0, register, 0xE0, at]
}

/// wait for LY
fn line(ly: u8) -> Vec<u8> {
    vec![0xF0, 0x44, 0xFE, ly, 0x20, 0xFA]
}

const END: [u8; 2] = [0x18, 0xFE];

// -- run_frames ------------------------------------------------------------------------------

#[test]
fn a_frame_with_the_lcd_off_is_a_frame_of_time() {
    let ends: [(&str, &[u8]); 4] = [
        ("loop", &END),
        ("halt", &[0xF3, 0x76]),
        ("stop", &[0x10, 0x00]),
        ("locked", &[0xD3]),
    ];
    for machine_key in ["dmg-b", "cgb"] {
        for (name, end) in ends {
            let mut program = line(144);
            program.extend(ldh(0x40, 0x00));
            program.extend_from_slice(end);
            let mut gb = board(&program, machine_key);
            gb.run_frames(2);
            let pictures = gb.hw.ppu.frames;
            assert!(
                !gb.hw.ppu.lcd_on(),
                "{machine_key} {name}: the LCD is still on"
            );
            for count in [1u64, 3] {
                let start = gb.hw.t;
                gb.run_frames(count);
                let elapsed = gb.hw.t - start;
                assert!(
                    count * FRAME <= elapsed && elapsed < count * (FRAME + 32),
                    "{machine_key} {name}: {count} frames took {elapsed} T"
                );
            }
            assert_eq!(gb.hw.ppu.frames, pictures, "{machine_key} {name}");
        }
    }
}

#[test]
fn a_frame_with_the_lcd_on_ends_at_its_vblank() {
    let mut gb = board(&END, "cgb");
    gb.run_frames(1);
    for count in [1u64, 1, 5] {
        let (frames, start) = (gb.hw.ppu.frames, gb.hw.t);
        gb.run_frames(count);
        assert_eq!(gb.hw.ppu.frames, frames + count);
        let ly = gb.hw.ppu.read_ly();
        assert!(ly == 0x90 || ly == 0x8F, "LY {ly:#04x}");
        let elapsed = gb.hw.t - start;
        let want = count * FRAME;
        assert!(
            elapsed.abs_diff(want) < 32,
            "{count} frames took {elapsed} T, want {want}"
        );
    }
    let vblank = gb.hw.t;
    while gb.hw.t < vblank + 30000 {
        gb.step();
    }
    // from the middle of a picture: to its VBlank, not a whole frame on
    gb.run_frames(1);
    let elapsed = gb.hw.t - vblank;
    assert!(elapsed.abs_diff(FRAME) < 32, "{elapsed} T, want {FRAME}");
}

// -- VRAM DMA --------------------------------------------------------------------------------

fn to_vram(destination: u32, control: u8) -> Vec<u8> {
    let mut program = ldh(0x51, 0x40);
    program.extend(ldh(0x52, 0));
    program.extend(ldh(0x53, (destination >> 8) as u8));
    program.extend(ldh(0x54, (destination & 0xFF) as u8));
    program.extend(ldh(0x55, control));
    program
}

/// The number of the ROM block that landed at each address, 0 for none.
fn blocks(gb: &GameBoy, addresses: &[usize]) -> Vec<i32> {
    addresses
        .iter()
        .map(|&a| (gb.hw.ppu.vram[a - 0x8000] as i32 - 0x3F).max(0))
        .collect()
}

fn after(program: &[u8]) -> GameBoy {
    let mut full = program.to_vec();
    full.extend_from_slice(&END);
    let mut gb = board(&full, "cgb");
    gb.hw.ppu.vram.fill(0);
    while gb.hw.t < 3 * FRAME {
        gb.step();
    }
    gb
}

fn off() -> Vec<u8> {
    let mut p = line(144);
    p.extend(ldh(0x40, 0x00));
    p
}

const SEAM: [usize; 5] = [0x9FE0, 0x9FF0, 0x8000, 0x8010, 0x8020];

/// Gambatte's dma_dst_wrap_1 on the Color it was captured on ($DFF0). The other destinations
/// are inferred from the 16-bit counter: no hardware verdict here has them.
#[test]
fn a_destination_past_9fff_goes_on_at_8000() {
    for destination in [0x9FE0u32, 0xDFE0, 0x7FE0, 0x1FE0] {
        let mut program = off();
        program.extend(to_vram(destination, 3));
        program.extend(keep(0x55, 0x80));
        let gb = after(&program);
        assert_eq!(blocks(&gb, &SEAM), [1, 2, 3, 4, 0], "{destination:#06x}");
        assert_eq!(gb.hw.hram[0], 0xFF, "{destination:#06x}");
    }
}

/// Gambatte's dma_dst_wrap_2 ($FFF0). What $FF55 then reads is OBSERVED on SameBoy only.
#[test]
fn a_destination_past_ffff_ends_the_transfer() {
    let mut program = off();
    program.extend(to_vram(0xFFE0, 5));
    program.extend(keep(0x55, 0x80));
    let gb = after(&program);
    assert_eq!(blocks(&gb, &SEAM), [1, 2, 0, 0, 0]);
    assert_eq!(gb.hw.hram[0], 0x83);

    let mut program = off();
    program.extend(to_vram(0xFFE0, 5));
    program.extend(ldh(0x55, 0));
    program.extend(keep(0x55, 0x80));
    let gb = after(&program);
    // a new one goes on at $8000
    assert_eq!(blocks(&gb, &SEAM), [1, 2, 3, 0, 0]);
    assert_eq!(gb.hw.hram[0], 0xFF);

    let mut program = off();
    program.extend(to_vram(0xFFE0, 1));
    program.extend(keep(0x55, 0x80));
    let gb = after(&program);
    // it just fits
    assert_eq!(blocks(&gb, &SEAM), [1, 2, 0, 0, 0]);
    assert_eq!(gb.hw.hram[0], 0xFF);
}

#[test]
fn a_destination_past_ffff_ends_an_hblank_transfer() {
    let mut program = line(145);
    program.extend(to_vram(0xFFE0, 0x84));
    program.extend(line(1));
    program.extend(keep(0x55, 0x80));
    program.extend(line(10));
    program.extend(keep(0x55, 0x81));
    let gb = after(&program);
    assert_eq!(blocks(&gb, &SEAM), [1, 2, 0, 0, 0]);
    assert_eq!((gb.hw.hram[0], gb.hw.hram[1]), (0x03, 0x82));
    assert!(!gb.hw.hdma_hblank);
}

/// OBSERVED on SameBoy; Pan Docs says the blocks that remained (undocumented-behavior.md).
#[test]
fn ff55_after_a_stop_reads_the_length_written() {
    for value in [0x00u8, 0x05, 0x7F] {
        let mut program = line(145);
        program.extend(to_vram(0x8000, 0x8F));
        program.extend(line(5));
        program.extend(keep(0x55, 0x80));
        program.extend(ldh(0x55, value));
        program.extend(keep(0x55, 0x81));
        let gb = after(&program);
        assert_eq!(
            (gb.hw.hram[0], gb.hw.hram[1]),
            (0x0A, 0x80 | value),
            "{value:#04x}"
        );
    }
}

// -- the window undone ------------------------------------------------------------------

/// LCDC.5 off just after the start: that line ends no sooner than a plain one, nor the next.
#[test]
fn an_undone_window_shortens_no_line() {
    let mut undone = 0;
    for double_speed in [false, true] {
        for scx in [0, 3] {
            for wx in [140, 141, 142, 160, 163] {
                for off in 222..262 {
                    let mut ppu = Ppu::new(false, false, true);
                    (ppu.cgb_mode, ppu.double_speed) = (true, double_speed);
                    let (mut cpu, mut irq) = (Sm83::new(), IrqBoard::default());
                    let ctx = &mut IrqCtx {
                        cpu: &mut cpu,
                        b: &mut irq,
                    };
                    (ppu.wx, ppu.wy, ppu.scx) = (wx, 0, scx);
                    ppu.write_lcdc(0xB1, ctx);
                    let (mut ends, mut armed, mut taken_back) = ([0; 4], false, false);
                    while ppu.ly < 4 {
                        if (ppu.ly, ppu.dot) == (1, off) {
                            ppu.write_lcdc(0x91, ctx);
                            armed = ppu.win_undo.is_some();
                        }
                        let drawing = ppu.drawing;
                        ppu.run_dots(1, ctx);
                        if (ppu.ly, ppu.dot) == (1, off + 1) {
                            taken_back = armed && !ppu.window_active;
                        }
                        if drawing && !ppu.drawing {
                            ends[ppu.ly as usize] = ppu.dot;
                        }
                    }
                    let place = format!("SCX {scx}, WX {wx}, off at dot {off}: {ends:?}");
                    assert_eq!(ends[2], ends[3], "{place}");
                    assert!(!taken_back || ends[1] >= ends[3], "{place}");
                    undone += taken_back as i32;
                }
            }
        }
    }
    assert!(undone > 40);
}
