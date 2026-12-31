// SPDX-License-Identifier: MIT
//! MBC1, MBC1M, MBC2, MBC3, MBC5 and the header, against Pan Docs, on images made here
//! (gameboy-python `tests/test_mappers.py`).
//!
//! Pages: MBC1.md, MBC2.md, MBC3.md, MBC5.md, The_Cartridge_Header.md. The other chips have a
//! file each.

mod common;

use common::Rng;
use gameboy_rust::cartridge::{parse_header, Mapper};
use gameboy_rust::{load_cartridge, Cartridge, Clock};

/// "RAM size"
const RAM_BYTES: [(u8, usize); 5] = [(0, 0), (2, 0x2000), (3, 0x8000), (4, 0x20000), (5, 0x10000)];
/// the first bytes of the logo, which mark an MBC1M's games
const LOGO: [u8; 16] = [
    0xCE, 0xED, 0x66, 0x66, 0xCC, 0x0D, 0x00, 0x0B, 0x03, 0x73, 0x00, 0x83, 0x00, 0x0C, 0x00, 0x0D,
];
const SECOND: u64 = 4194304;

fn ram_bytes(code: u8) -> usize {
    RAM_BYTES.iter().find(|row| row.0 == code).unwrap().1
}

/// Every bank starts and ends with its own number, in two bytes.
fn image(kind: u8, banks: usize, ram: u8) -> Vec<u8> {
    let mut rom = vec![0u8; banks * 0x4000];
    for (number, bank) in rom.chunks_mut(0x4000).enumerate() {
        for at in [0x0000, 0x3FFE] {
            bank[at..at + 2].copy_from_slice(&(number as u16).to_le_bytes());
        }
    }
    rom[0x104..0x114].copy_from_slice(&LOGO);
    (rom[0x147], rom[0x149]) = (kind, ram);
    rom
}

fn load(rom: &[u8]) -> Cartridge {
    load_cartridge(rom, Clock::Board).unwrap()
}

fn chip(cart: &Cartridge) -> &'static str {
    match cart.mapper {
        Mapper::Rom => "ROM",
        Mapper::Mbc1(_) => "MBC1",
        Mapper::Mbc2(_) => "MBC2",
        Mapper::Mbc3(_) => "MBC3",
        Mapper::Mbc5(_) => "MBC5",
        _ => "another",
    }
}

/// The bank at $0000-$3FFF and the one at $4000-$7FFF, by both ends of each.
fn banks_seen(cart: &mut Cartridge) -> [usize; 2] {
    [0x0000, 0x4000].map(|base| {
        let mut word = |at: u16| {
            let bytes = [at, at + 1].map(|a| cart.read(a, 0).unwrap());
            u16::from_le_bytes(bytes) as usize
        };
        let first = word(base);
        assert_eq!(first, word(base + 0x3FFE));
        first
    })
}

/// Which byte of the RAM chip a write to `address` changes; the read must agree.
fn ram_place(cart: &mut Cartridge, address: u16) -> Option<usize> {
    cart.ram.fill(0x11);
    cart.write(address, 0xA6, 0);
    let hits: Vec<usize> = (0..cart.ram.len())
        .filter(|&i| cart.ram[i] != 0x11)
        .collect();
    assert!(hits.len() <= 1);
    let expected = if hits.is_empty() { 0xFF } else { 0xA6 };
    assert_eq!(cart.read(address, 0), Some(expected));
    hits.first().copied()
}

/// The banks that RAM has: `bank` at each end of $A000-$BFFF and between, and over the chip's end.
fn hold_ram_bank(cart: &mut Cartridge, bank: usize) {
    for address in [0xA000u16, 0xB357, 0xBFFF] {
        let expected = (bank * 0x2000 + address as usize - 0xA000) % cart.ram.len();
        assert_eq!(ram_place(cart, address), Some(expected), "{bank}");
    }
}

/// Which values written to $0000-$1FFF enable the RAM; it starts disabled and ends enabled.
fn hold_ram_enable(cart: &mut Cartridge, enables: fn(u8) -> bool) {
    assert_eq!(ram_place(cart, 0xA000), None);
    for value in 0..=255 {
        cart.write(if value & 1 != 0 { 0x1FFF } else { 0 }, value, 0);
        assert_eq!(ram_place(cart, 0xA000).is_some(), enables(value), "{value}");
    }
    cart.write(0, 0x0A, 0);
}

// -- MBC1 ----------------------------------------------------------------------------

/// The $4000 and $0000 areas for each register value: BANK1 has five bits (four wired on an
/// MBC1M), 0 of all five gives 1, and bits past the ROM's size are masked off afterwards.
#[test]
fn mbc1_rom_banks() {
    for (banks, multicart) in [
        (2, false),
        (8, false),
        (32, false),
        (64, false),
        (128, false),
        (64, true), // "MBC1M: 1 MiB multi-game compilation carts"
    ] {
        let mut rom = image(1, banks, 0);
        if multicart {
            for game in [0x10, 0x20, 0x30] {
                rom[game * 0x4000 + 0x104..][..16].copy_from_slice(&LOGO);
            }
        }
        let mut cart = load(&rom);
        assert!(matches!(&cart.mapper, Mapper::Mbc1(m) if m.multicart == multicart));
        assert_eq!(banks_seen(&mut cart), [0, 1]);
        let mut rng = Rng::new(banks as u32);
        for _ in 0..400 {
            let [low, high, mode] = [(); 3].map(|_| rng.byte());
            cart.write(rng.choice(&[0x2000, 0x3FFF, 0x2ABC]), low, 0);
            cart.write(rng.choice(&[0x4000, 0x5FFF, 0x4ABC]), high, 0);
            cart.write(rng.choice(&[0x6000, 0x7FFF, 0x6ABC]), mode, 0);
            let bank = (low as usize & 0x1F).max(1);
            let (bank, upper) = if multicart {
                (bank & 0x0F, (high as usize & 3) << 4)
            } else {
                (bank, (high as usize & 3) << 5)
            };
            let expected = [upper * (mode as usize & 1) % banks, (upper | bank) % banks];
            assert_eq!(banks_seen(&mut cart), expected, "{low} {high} {mode}");
        }
    }
}

/// The bank counts in mode 1 only; $xA in $0000-$1FFF enables, anything else disables.
#[test]
fn mbc1_ram_banks() {
    for ram in [2, 3] {
        let mut cart = load(&image(3, 4, ram));
        assert_eq!(cart.ram.len(), ram_bytes(ram));
        hold_ram_enable(&mut cart, |value| value & 0x0F == 0x0A);
        for (mode, bank) in [
            (0, 0),
            (0, 1),
            (0, 2),
            (0, 3),
            (1, 0),
            (1, 1),
            (1, 2),
            (1, 3),
        ] {
            cart.write(0x4000, bank, 0);
            cart.write(0x6000, mode, 0);
            hold_ram_bank(&mut cart, (bank * mode) as usize);
        }
    }
}

// -- MBC2 ----------------------------------------------------------------------------

/// Address bit 8 tells the RAM enable from the ROM bank, both in $0000-$3FFF; 512 half-bytes of
/// RAM, echoed up to $BFFF.
#[test]
fn mbc2() {
    for banks in [2, 4, 16] {
        let mut cart = load(&image(6, banks, 0));
        assert_eq!((chip(&cart), cart.ram.len()), ("MBC2", 512));
        let mut rng = Rng::new(banks as u32);
        let (mut enabled, mut bank) = (false, 1);
        for _ in 0..600 {
            let (address, mut value) = (rng.below(0x8000) as u16, rng.byte());
            if rng.below(3) == 0 {
                value = value & 0xF0 | 0x0A;
            }
            cart.write(address, value, 0);
            if address < 0x4000 && address & 0x100 != 0 {
                bank = (value as usize & 0x0F).max(1);
            } else if address < 0x4000 {
                enabled = value & 0x0F == 0x0A;
            }
            assert_eq!(banks_seen(&mut cart), [0, bank % banks]);
            let (at, data) = (rng.range(0xA000, 0xC000) as u16, rng.byte());
            let place = at as usize & 0x1FF;
            cart.ram[place] = 0x03;
            cart.write(at, data, 0);
            assert_eq!(cart.ram[place], if enabled { data & 0x0F } else { 0x03 });
            let read = cart.read(at, 0).unwrap();
            if enabled {
                assert_eq!(read & 0x0F, data & 0x0F);
            } else {
                assert_eq!(read, 0xFF);
            }
        }
        cart.ram[5] = 0x07;
        assert_eq!(cart.save_ram(0), Some(cart.ram.clone()));
    }
    assert_eq!(load(&image(5, 2, 0)).save_ram(0), None);
}

// -- MBC3 ----------------------------------------------------------------------------

/// All seven bits go into $2000-$3FFF, so that $20, $40 and $60 are banks like any other; RAM
/// banks $00-$03, or $00-$07 on an MBC30.
#[test]
fn mbc3_banks() {
    for (banks, ram) in [(4, 2), (128, 3), (128, 5)] {
        let mut cart = load(&image(0x13, banks, ram));
        assert_eq!(chip(&cart), "MBC3");
        assert_eq!(banks_seen(&mut cart), [0, 1]);
        for value in 0..128u8 {
            let address = if value & 1 != 0 { 0x2000 } else { 0x3FFF };
            cart.write(address, value, 0);
            let expected = (value as usize).max(1) % banks;
            assert_eq!(banks_seen(&mut cart), [0, expected]);
        }
        hold_ram_enable(&mut cart, |value| value & 0x0F == 0x0A);
        for bank in 0..if ram == 5 { 8 } else { 4 } {
            cart.write(if bank & 1 != 0 { 0x4000 } else { 0x5FFF }, bank, 0);
            hold_ram_bank(&mut cart, bank as usize);
        }
    }
}

/// An MBC3 with a clock and 32 KiB of RAM, all of it enabled, at time 0.
fn with_clock() -> Cartridge {
    let mut cart = load(&image(0x10, 2, 3));
    cart.write(0x0000, 0x0A, 0);
    cart
}

fn set_clock(cart: &mut Cartridge, register: u8, value: u8, t: u64) {
    cart.write(0x4000, register, t);
    cart.write(0xA000, value, t);
}

fn latched(cart: &mut Cartridge, register: u8, t: u64) -> Option<u8> {
    cart.write(0x6000, 0, t);
    cart.write(0x6000, 1, t);
    cart.write(0x4000, register, t);
    cart.read(0xA000, t)
}

/// MBC3.md, through the chip's own addresses (this and the next two: the reference's
/// `tests/test_cartridges.py`).
#[test]
fn mbc3_clock_counts_latches_and_halts() {
    let mut cart = with_clock();
    set_clock(&mut cart, 0x08, 58, SECOND / 2); // this starts the second afresh
    let t = 3 * SECOND + SECOND / 2;
    assert_eq!(latched(&mut cart, 0x08, t), Some(1));
    assert_eq!(latched(&mut cart, 0x09, t), Some(1));
    set_clock(&mut cart, 0x0C, 0x40, t); // halt
    let t = t + 500 * SECOND;
    assert_eq!(latched(&mut cart, 0x08, t), Some(1));
    set_clock(&mut cart, 0x0C, 0x00, t);
    assert_eq!(latched(&mut cart, 0x09, t + 60 * SECOND), Some(2));
}

/// CasualPokePlayer's rtc-invalid-banks-test, as the Emulator Shootout expects it.
#[test]
fn mbc3_select_is_four_bits_with_holes() {
    let mut cart = with_clock();
    for select in [0, 1, 2, 3, 8, 9, 10, 11, 12] {
        set_clock(&mut cart, select, select, 0);
    }
    cart.write(0x6000, 0, 0);
    // $0C & $C1 is 0
    let row = [
        0, 1, 2, 3, 0xFF, 0xFF, 0xFF, 0xFF, 8, 9, 10, 11, 0, 0xFF, 0xFF, 0xFF,
    ];
    for select in 0..=255 {
        cart.write(0x4000, select, 0);
        let expected = row[select as usize & 15];
        assert_eq!(cart.read(0xA000, 0), Some(expected), "{select:02X}");
    }
    set_clock(&mut cart, 0x05, 0x77, 0); // a hole takes no write
    assert_eq!([0, 1, 2, 3].map(|bank| cart.ram[bank << 13]), [0, 1, 2, 3]);
}

/// CasualPokePlayer's latch-rtc-test: one write to $6000-$7FFF latches, whatever its value.
#[test]
fn mbc3_latches_on_any_write() {
    let mut cart = with_clock();
    set_clock(&mut cart, 0x09, 0x2A, 0);
    assert_eq!(cart.read(0xA000, 0), Some(0)); // not latched yet
    cart.write(0x7FFF, 0x55, 0);
    assert_eq!(cart.read(0xA000, 0), Some(0x2A));
}

/// The clock's five registers `seconds` after they were `live`: at once, or a second at a time.
fn clock_after(live: [i64; 5], seconds: u64, at_once: bool) -> [i64; 5] {
    let mut cart = load(&image(0x0F, 2, 0));
    let Mapper::Mbc3(m) = &mut cart.mapper else {
        panic!("no MBC3")
    };
    m.live = live;
    let mut saved = Vec::new();
    for second in if at_once { seconds } else { 1 }..=seconds {
        saved = cart.save_ram(second * SECOND).unwrap();
    }
    [0, 4, 8, 12, 16].map(|at| u32::from_le_bytes(saved[at..at + 4].try_into().unwrap()) as i64)
}

/// A long time at once comes to the same as one second after another, and both to what a calendar
/// says, from any valid time, the day's ninth bit and the sticky carry included.
#[test]
fn the_mbc3_clock_leaps_as_it_ticks() {
    let mut rng = Rng::new(7);
    for _ in 0..30 {
        let near = |rng: &mut Rng, last: u32| rng.choice(&[last, last, 0, last / 3]) as i64;
        let live = [
            near(&mut rng, 59),
            near(&mut rng, 59),
            near(&mut rng, 23),
            near(&mut rng, 255),
            rng.below(2) as i64,
        ];
        let seconds = rng.choice(&[1u64, 3601, 3700, 90000]);
        let days = live[4] << 8 | live[3];
        let total = ((days * 24 + live[2]) * 60 + live[1]) * 60 + live[0] + seconds as i64;
        let day = total / 86400;
        let expected = [
            total % 60,
            total / 60 % 60,
            total / 3600 % 24,
            day & 0xFF,
            day >> 8 & 1 | if day > 511 { 0x80 } else { 0 },
        ];
        for at_once in [true, false] {
            let got = clock_after(live, seconds, at_once);
            assert_eq!(got, expected, "{live:?} {seconds} {at_once}");
        }
    }
}

/// rtc3test's "Invalid rollovers", as `cartridge/mod.rs` cites it, not Pan Docs: past the last
/// valid value a register counts on to the end of its six bits (hours: five) and wraps without a
/// carry.
#[test]
fn the_mbc3_clock_from_values_no_clock_shows() {
    for (register, valid, end) in [(0, 60, 64), (1, 60, 64), (2, 24, 32)] {
        for start in valid..end {
            let mut live = [59, 59, 0, 7, 0];
            live[register..3].fill(0);
            live[register] = start;
            let mut expected = live;
            expected[..register].fill(0);
            expected[register] = (start + 1) % end;
            assert_eq!(clock_after(live, 1, true), expected, "{register} {start}");
        }
    }
}

/// Nothing without a battery, nothing with one that has neither RAM nor clock to keep.
#[test]
fn what_an_mbc3_saves() {
    for (kind, ram, length) in [
        (0x0F, 0, Some(48)),
        (0x10, 3, Some(0x8000 + 48)),
        (0x11, 0, None),
        (0x12, 3, None),
        (0x13, 0, None),
    ] {
        let saved = load(&image(kind, 2, ram)).save_ram(0);
        assert_eq!(saved.map(|data| data.len()), length, "{kind:02X}");
    }
}

// -- MBC5 ----------------------------------------------------------------------------

/// Nine bits in two registers, and 0 is bank 0.
#[test]
fn mbc5_rom_banks() {
    for banks in [2, 64, 256, 512] {
        let mut cart = load(&image(0x19, banks, 0));
        assert_eq!(chip(&cart), "MBC5");
        assert_eq!(banks_seen(&mut cart), [0, 1]);
        let mut rng = Rng::new(banks as u32);
        let mut bank = 1;
        for _ in 0..300 {
            let any = rng.byte();
            let value = rng.choice(&[0, 1, 0xFF, any]);
            if rng.flag() {
                cart.write(rng.choice(&[0x2000, 0x2FFF]), value, 0);
                bank = bank & 0x100 | value as usize;
            } else {
                cart.write(rng.choice(&[0x3000, 0x3FFF]), value, 0);
                bank = bank & 0xFF | (value as usize & 1) << 8;
            }
            assert_eq!(banks_seen(&mut cart), [0, bank % banks]);
        }
    }
}

/// Sixteen banks; with a motor bit 3 drives it and chooses no bank. (The page enables RAM by the
/// low nibble; Mooneye mbc5/bits_ramg wants the whole byte, on the real chip.)
#[test]
fn mbc5_ram_banks_and_the_motor() {
    for (kind, ram) in [(0x1B, 2), (0x1B, 3), (0x1B, 4), (0x1E, 3)] {
        let mut cart = load(&image(kind, 2, ram));
        assert_eq!(cart.ram.len(), ram_bytes(ram));
        hold_ram_enable(&mut cart, |value| value == 0x0A);
        let motor = kind == 0x1E;
        for value in 0..32 {
            cart.write(if value & 1 != 0 { 0x4000 } else { 0x5FFF }, value, 0);
            let runs = matches!(&cart.mapper, Mapper::Mbc5(m) if m.rumble);
            assert_eq!(runs, motor && value & 8 != 0);
            hold_ram_bank(&mut cart, value as usize & if motor { 7 } else { 15 });
        }
    }
}

// -- no controller -------------------------------------------------------------------

#[test]
fn a_plain_cartridge_has_two_banks_and_maybe_ram() {
    let mut cart = load(&image(0, 2, 0));
    for address in (0..0x8000).step_by(0x7FF) {
        cart.write(address, 0x0A, 0);
    }
    assert_eq!(banks_seen(&mut cart), [0, 1]);
    assert_eq!((cart.read(0xA000, 0), cart.save_ram(0)), (None, None));
    let mut cart = load(&image(9, 2, 2));
    assert_eq!(ram_place(&mut cart, 0xA000), Some(0));
    assert_eq!(ram_place(&mut cart, 0xBFFF), Some(0x1FFF));
    assert_eq!(cart.save_ram(0), Some(cart.ram.clone()));
}

/// The_Cartridge_Header.md, Memory_Map.md: $0000-$7FFF and $A000-$BFFF.
#[test]
fn a_cartridge_answers_at_its_own_addresses_only() {
    for kind in [0x00, 0x03, 0x06, 0x13, 0x1B] {
        let mut cart = load(&image(kind, 4, if kind != 0 { 2 } else { 0 }));
        cart.write(0x0000, 0x0A, 0);
        for address in [0x8000, 0x9FFF, 0xC000, 0xFFFF] {
            let before = cart.ram.clone();
            cart.write(address, 0x5A, 0);
            assert_eq!(cart.read(address, 0), None, "{kind:02X} {address:04X}");
            assert_eq!(cart.ram, before);
        }
        assert!(cart.read(0x7FFF, 0).is_some());
    }
}

// -- the header ----------------------------------------------------------------------

/// "Cartridge type": the byte, and what the page's name says of it.
#[test]
fn cartridge_types() {
    for (kind, name) in [
        (0x00, "ROM"),
        (0x01, "MBC1"),
        (0x02, "MBC1+RAM"),
        (0x03, "MBC1+RAM+BATTERY"),
        (0x05, "MBC2"),
        (0x06, "MBC2+BATTERY"),
        (0x08, "ROM+RAM"),
        (0x09, "ROM+RAM+BATTERY"),
        (0x0F, "MBC3+TIMER+BATTERY"),
        (0x10, "MBC3+TIMER+RAM+BATTERY"),
        (0x11, "MBC3"),
        (0x12, "MBC3+RAM"),
        (0x13, "MBC3+RAM+BATTERY"),
        (0x19, "MBC5"),
        (0x1A, "MBC5+RAM"),
        (0x1B, "MBC5+RAM+BATTERY"),
        (0x1C, "MBC5+RUMBLE"),
        (0x1D, "MBC5+RUMBLE+RAM"),
        (0x1E, "MBC5+RUMBLE+RAM+BATTERY"),
    ] {
        let rom = image(kind, 2, 3);
        let header = parse_header(&rom);
        assert_eq!(header.has_battery, name.contains("BATTERY"), "{name}");
        assert_eq!(header.has_timer, name.contains("TIMER"), "{name}");
        assert_eq!(header.has_rumble, name.contains("RUMBLE"), "{name}");
        assert_eq!(Some(chip(&load(&rom))), name.split('+').next());
    }
}

#[test]
fn ram_sizes() {
    for (code, size) in RAM_BYTES {
        assert_eq!(parse_header(&image(3, 2, code)).ram_bytes, size);
    }
}

#[test]
fn a_title_can_fill_sixteen_bytes() {
    let mut rom = image(0, 2, 0);
    rom[0x133..0x145].copy_from_slice(b"xSIXTEEN LETTERS!x");
    assert_eq!(parse_header(&rom).title, "SIXTEEN LETTERS!");
}

/// The page has "reducing the actual title size to 15" on later cartridges.
#[test]
#[ignore = "waits for the carry of patch 14: the CGB flag shows as the title's sixteenth letter"]
fn the_cgb_flag_is_no_part_of_the_title() {
    for (flag, shown) in [(0x80, 15), (0xC0, 15), (0x41, 16), (0x00, 15)] {
        let mut rom = image(0, 2, 0);
        rom[0x134..0x143].copy_from_slice(b"FIFTEEN LETTERS");
        rom[0x143] = flag;
        assert_eq!(parse_header(&rom).title, "FIFTEEN LETTERSA"[..shown]);
    }
}

/// The page's own loop, over random headers; one off is not good.
#[test]
fn header_checksum() {
    let mut rng = Rng::new(1);
    for _ in 0..50 {
        let mut rom = image(0, 2, 0);
        rom[0x134..0x14D].copy_from_slice(&rng.bytes(25));
        let mut checksum = 0u8;
        for &byte in &rom[0x134..=0x14C] {
            checksum = checksum.wrapping_sub(byte).wrapping_sub(1);
        }
        rom[0x14D] = checksum;
        assert!(parse_header(&rom).checksum_ok);
        rom[0x14D] = checksum.wrapping_add(1);
        assert!(!parse_header(&rom).checksum_ok);
    }
}

/// The title up to its first zero, the ROM size as 32 KiB << value, the Color and SGB flags.
#[test]
fn the_other_header_bytes() {
    for code in 0..9 {
        let mut rom = image(0, 2, 0);
        rom[0x134..0x13B].copy_from_slice(b"A TITLE");
        (rom[0x143], rom[0x146], rom[0x148]) = ([0x00, 0x80, 0xC0][code % 3], 0x03, code as u8);
        let header = parse_header(&rom);
        assert_eq!(header.title, "A TITLE");
        assert_eq!((header.sgb_flag, header.logo_ok), (0x03, true));
        assert_eq!(header.rom_banks, 2 << code);
        assert_eq!(header.cgb_enhanced(), code % 3 > 0);
        assert_eq!(header.cgb_only(), code % 3 == 2);
        assert_eq!((header.cartridge_type, header.cgb_flag), (0, rom[0x143]));
    }
}
