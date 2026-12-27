// SPDX-License-Identifier: MIT
//! MBC7, on images made here: gameboy-python's `tests/test_mbc7.py`, its 26 tests under the
//! same names.
//!
//! The answers come from documents and from other people's readings of real cartridges
//! (`cartridge/mbc7.rs` names them), not from a test program: these tests hold the code to them
//! and show nothing about the hardware by themselves. A test named `assumed` holds a choice of
//! this board that no source gives. `scripts/seeded_faults.py` judges the `chip:` faults with
//! this file.

use gameboy_rust::cartridge::mbc7::Eeprom;
use gameboy_rust::cartridge::{Mapper, Mbc7};
use gameboy_rust::{load_cartridge, Cartridge, Clock, GameBoy, DMG_B};

const LOGO: [u8; 16] = [
    0xCE, 0xED, 0x66, 0x66, 0xCC, 0x0D, 0x00, 0x0B, 0x03, 0x73, 0x00, 0x83, 0x00, 0x0C, 0x00, 0x0D,
];

const EWEN: u64 = 0b00_1100_0000;
const EWDS: u64 = 0b00_0000_0000;
const ERAL: u64 = 0b00_1000_0000;
const WRAL: u64 = 0b00_0100_0000;
const READ: u64 = 0b10_0000_0000;
const WRITE: u64 = 0b01_0000_0000;
const ERASE: u64 = 0b11_0000_0000;
const MS: f64 = 4194.304;

/// One test a parameter set, as pytest counts them.
macro_rules! cases {
    ($body:ident: $($name:ident($($arg:expr),*)),+ $(,)?) => {
        $(#[test] fn $name() { $body($($arg),*) })+
    };
}

/// A ROM whose every bank starts with its own number, with a good header.
fn image(banks: usize) -> Vec<u8> {
    let mut rom = vec![0u8; banks * 0x4000];
    for bank in 0..banks {
        rom[bank * 0x4000] = bank as u8;
    }
    rom[0x104..0x114].copy_from_slice(&LOGO);
    rom[0x147] = 0x22;
    let mut sum: i32 = -0x19;
    for &b in &rom[0x134..0x14D] {
        sum -= b as i32;
    }
    rom[0x14D] = (sum & 0xFF) as u8;
    rom
}

fn closed(banks: usize) -> Cartridge {
    let cart = load_cartridge(&image(banks), Clock::Board).unwrap();
    assert!(matches!(cart.mapper, Mapper::Mbc7(_)));
    cart
}

fn mbc7(banks: usize) -> Cartridge {
    let mut cart = closed(banks);
    cart.write(0x0000, 0x0A, 0);
    cart.write(0x4000, 0x40, 0);
    cart
}

fn m7(cart: &mut Cartridge) -> &mut Mbc7 {
    match &mut cart.mapper {
        Mapper::Mbc7(m) => m,
        _ => panic!("not an MBC7"),
    }
}

fn eeprom(cart: &mut Cartridge) -> Eeprom {
    m7(cart).eeprom.clone()
}

/// Clock `bits` of `value` in, high one first; returns what DO gave after each clock.
fn shift(cart: &mut Cartridge, value: u64, bits: u32, t: u64) -> u64 {
    let mut out = 0u64;
    for i in (0..bits).rev() {
        let di = ((value >> i) & 1) << 1;
        cart.write(0xA080, (0x80 | di) as u8, t);
        cart.write(0xA080, (0xC0 | di) as u8, t);
        out = out << 1 | (cart.read(0xA080, t).unwrap() & 1) as u64;
    }
    out
}

/// One instruction as the games send it: CS up, a 0, the start bit, ten bits, then the data;
/// CS down at the end.
fn send(cart: &mut Cartridge, command: u64, data: Option<u64>, t: u64) {
    cart.write(0xA080, 0x00, t);
    cart.write(0xA080, 0x80, t);
    shift(cart, command | 0x400, 12, t);
    if let Some(d) = data {
        shift(cart, d, 16, t);
    }
    cart.write(0xA080, 0x00, t);
}

fn fetch(cart: &mut Cartridge, address: u64, t: u64, words: u32) -> u64 {
    cart.write(0xA080, 0x00, t);
    cart.write(0xA080, 0x80, t);
    shift(cart, 0x400 | READ | address, 12, t);
    assert_eq!(cart.read(0xA080, t).unwrap() & 1, 0); // the dummy bit
    let value = shift(cart, 0, 16 * words, t);
    cart.write(0xA080, 0x00, t);
    value
}

fn sample(cart: &mut Cartridge) -> (u16, u16) {
    let x0 = cart.read(0xA020, 0).unwrap() as u16;
    let x1 = cart.read(0xA030, 0).unwrap() as u16;
    let y0 = cart.read(0xA040, 0).unwrap() as u16;
    let y1 = cart.read(0xA050, 0).unwrap() as u16;
    (x0 | x1 << 8, y0 | y1 << 8)
}

fn board(cart: Cartridge) -> GameBoy {
    GameBoy::new(cart, DMG_B, None).unwrap()
}

// -- banks and the two locks ---------------------------------------------------------

#[test]
fn rom_banks() {
    let mut cart = closed(128);
    assert_eq!(cart.read(0x4000, 0), Some(1));
    for bank in 0..128u16 {
        cart.write(0x2000 + bank * 0x40, bank as u8, 0);
        assert_eq!(
            (cart.read(0x0000, 0), cart.read(0x4000, 0)),
            (Some(0), Some(bank as u8))
        ); // 0 stays 0: assumed
    }
    cart.write(0x3FFF, 0x85, 0);
    assert_eq!(cart.read(0x4000, 0), Some(5));
    cart.write(0x6000, 9, 0);
    assert_eq!(cart.read(0x4000, 0), Some(5));
    assert_eq!(cart.read(0xC000, 0), None);
}

fn the_registers_need_both_enables(first: u8, second: u8, open: bool) {
    let mut cart = closed(64);
    assert_eq!(cart.read(0xA060, 0), Some(0xFF));
    cart.write(0x1FFF, first, 0);
    cart.write(0x5FFF, second, 0);
    cart.write(0xA000, 0x55, 0);
    cart.write(0xA010, 0xAA, 0);
    assert_eq!(cart.read(0xA060, 0), Some(if open { 0x00 } else { 0xFF }));
    assert_eq!(m7(&mut cart).latched, open);
    cart.write(0xA080, 0x80, 0);
    assert_eq!(m7(&mut cart).eeprom.cs, open);
}
cases!(the_registers_need_both_enables:
    the_registers_need_both_enables_0a_40(0x0A, 0x40, true),
    the_registers_need_both_enables_0a_00(0x0A, 0x00, false),
    the_registers_need_both_enables_00_40(0x00, 0x40, false),
    the_registers_need_both_enables_0b_40(0x0B, 0x40, false),
    the_registers_need_both_enables_0a_41(0x0A, 0x41, false),
);

#[test]
fn only_address_bits_4_to_7_choose_a_register() {
    let mut cart = mbc7(64);
    let got: Vec<u8> = [0u16, 1, 6, 7, 9, 15]
        .iter()
        .map(|&r| cart.read(0xAF0F | r << 4, 0).unwrap())
        .collect();
    assert_eq!(got, [255, 255, 0, 255, 255, 255]);
    for r in 0..16u16 {
        assert_eq!(cart.read(0xB000 | r << 4, 0), Some(0xFF));
    }
    cart.write(0xB080, 0x80, 0);
    assert!(!m7(&mut cart).eeprom.cs);
    cart.write(0xAF8F, 0x80, 0);
    assert!(m7(&mut cart).eeprom.cs);
}

// -- the tilt sensor -----------------------------------------------------------------

#[test]
fn the_sensor_is_latched_once_for_each_erase() {
    let mut cart = mbc7(64);
    assert_eq!(sample(&mut cart), (0x8000, 0x8000));
    cart.write(0xA010, 0xAA, 0);
    assert_eq!(sample(&mut cart), (0x81D0, 0x81D0)); // lying flat: the neutral default
    {
        let m = m7(&mut cart);
        m.tilt_x = 0x70;
        m.tilt_y = 0x38;
    }
    cart.write(0xA010, 0xAA, 0);
    assert_eq!(sample(&mut cart), (0x81D0, 0x81D0));
    cart.write(0xA000, 0x54, 0);
    assert_eq!(sample(&mut cart), (0x81D0, 0x81D0));
    cart.write(0xA000, 0x55, 0);
    assert_eq!(sample(&mut cart), (0x8000, 0x8000));
    cart.write(0xA010, 0xAB, 0);
    assert_eq!(sample(&mut cart), (0x8000, 0x8000));
    cart.write(0xA010, 0xAA, 0);
    assert_eq!(sample(&mut cart), (0x8160, 0x8208)); // X falls to the right, Y rises to the top
}

#[test]
fn the_sensor_wraps_at_16_bits() {
    let mut cart = mbc7(64);
    {
        let m = m7(&mut cart);
        m.tilt_x = 0x81D1;
        m.tilt_y = 0x7E30;
    }
    cart.write(0xA010, 0xAA, 0);
    assert_eq!(sample(&mut cart), (0xFFFF, 0x0000));
}

// -- the EEPROM ----------------------------------------------------------------------

#[test]
fn the_pins_read_back() {
    let mut cart = mbc7(64);
    for pins in [0x00u8, 0x80, 0x82, 0xC2, 0x02, 0x40] {
        cart.write(0xA080, pins | 0x3D, 0);
        assert_eq!(cart.read(0xA080, 0).unwrap() & 0xFE, pins);
        cart.write(0xA080, 0, 0);
    }
}

#[test]
fn assumed_an_idle_do_reads_1() {
    let mut cart = mbc7(64);
    assert_eq!(cart.read(0xA080, 0), Some(0x01));
    cart.write(0xA080, 0x80, 0);
    assert_eq!(cart.read(0xA080, 0), Some(0x81));
}

#[test]
fn write_then_read_a_word() {
    let mut cart = mbc7(64);
    assert_eq!(fetch(&mut cart, 5, 0, 1), 0xFFFF);
    send(&mut cart, EWEN, None, 0);
    send(&mut cart, WRITE | 5, Some(0xA35C), 0);
    let late = (5.0 * MS) as u64;
    assert_eq!(fetch(&mut cart, 5, late, 1), 0xA35C);
    assert_eq!(fetch(&mut cart, 4, late, 1), 0xFFFF);
    assert_eq!(fetch(&mut cart, 6, late, 1), 0xFFFF);
    assert_eq!(
        &cart.save_ram(0).unwrap()[8..14],
        &[0xFF, 0xFF, 0x5C, 0xA3, 0xFF, 0xFF]
    );
}

#[test]
fn a_read_goes_on_with_the_next_word_and_wraps() {
    let mut cart = mbc7(64);
    cart.ram[0..2].copy_from_slice(&[0x34, 0x12]);
    cart.ram[252..256].copy_from_slice(&[0xBC, 0x9A, 0xF0, 0xDE]);
    assert_eq!(fetch(&mut cart, 126, 0, 3), 0x9ABC_DEF0_1234);
}

#[test]
fn the_start_bit_may_follow_any_number_of_zeros() {
    let mut cart = mbc7(64);
    cart.ram[6..8].copy_from_slice(&[0x22, 0x11]);
    for zeros in [0u32, 1, 5] {
        cart.write(0xA080, 0x80, 0);
        shift(&mut cart, 0x400 | READ | 3, 11 + zeros, 0);
        assert_eq!(shift(&mut cart, 0, 16, 0), 0x1122);
        cart.write(0xA080, 0x00, 0);
    }
}

#[test]
fn nothing_is_written_until_enabled() {
    let mut cart = mbc7(64);
    cart.ram.fill(0);
    for disable in [None, Some(EWDS)] {
        if let Some(d) = disable {
            send(&mut cart, EWEN, None, 0);
            send(&mut cart, d, None, 0);
        }
        send(&mut cart, WRITE | 1, Some(0x1234), 0);
        send(&mut cart, ERASE | 1, None, 0);
        send(&mut cart, ERAL, None, 0);
        send(&mut cart, WRAL, Some(0x1234), 0);
        assert_eq!(cart.ram, vec![0u8; 256]);
        assert!(!m7(&mut cart).eeprom.busy(0));
    }
}

/// What it changes, that CS's fall starts it, and that DO tells when it is done.
fn programming(command: u64, data: Option<u64>, ms: f64, changed: &[usize], word: u16) {
    let mut cart = mbc7(64);
    cart.ram.fill(0);
    send(&mut cart, EWEN, None, 0);
    cart.write(0xA080, 0x80, 0);
    shift(&mut cart, command | 0x400, 11, 0);
    if let Some(d) = data {
        shift(&mut cart, d, 16, 0);
    }
    assert_eq!(cart.ram, vec![0u8; 256]);
    let start = 1000u64;
    cart.write(0xA080, 0x00, start);
    let got: Vec<u16> = (0..128)
        .map(|i| cart.ram[2 * i] as u16 | (cart.ram[2 * i + 1] as u16) << 8)
        .collect();
    let want: Vec<u16> = (0..128)
        .map(|i| if changed.contains(&i) { word } else { 0 })
        .collect();
    assert_eq!(got, want);
    cart.write(0xA080, 0x80, start);
    let early = (start as f64 + (ms - 0.1) * MS) as u64;
    let late = (start as f64 + (ms + 0.1) * MS) as u64;
    assert_eq!(cart.read(0xA080, early), Some(0x80));
    assert_eq!(cart.read(0xA080, late), Some(0x81));
}
const ALL_WORDS: [usize; 128] = {
    let mut a = [0usize; 128];
    let mut i = 0;
    while i < 128 {
        a[i] = i;
        i += 1;
    }
    a
};
cases!(programming:
    programming_write(WRITE | 2, Some(0xBEEF), 4.0, &[2], 0xBEEF),
    programming_erase(ERASE | 2, None, 4.0, &[2], 0xFFFF),
    programming_eral(ERAL, None, 8.0, &ALL_WORDS, 0xFFFF),
    programming_wral(WRAL, Some(0xBEEF), 16.0, &ALL_WORDS, 0xBEEF),
);

#[test]
fn an_instruction_cut_short_does_nothing() {
    let mut cart = mbc7(64);
    send(&mut cart, EWEN, None, 0);
    cart.write(0xA080, 0x80, 0);
    shift(&mut cart, 0x400 | WRITE | 2, 11, 0);
    shift(&mut cart, 0, 15, 0);
    cart.write(0xA080, 0x00, 0);
    assert!(cart.ram.iter().all(|&b| b == 0xFF));
    assert!(!m7(&mut cart).eeprom.busy(0));
}

#[test]
fn assumed_a_busy_chip_loses_the_clocks() {
    let mut cart = mbc7(64);
    send(&mut cart, EWEN, None, 0);
    send(&mut cart, WRITE | 1, Some(0x1111), 0);
    send(&mut cart, WRITE | 2, Some(0x2222), 100);
    let late = (5.0 * MS) as u64;
    assert_eq!(fetch(&mut cart, 1, late, 1), 0x1111);
    assert_eq!(fetch(&mut cart, 2, late, 1), 0xFFFF);
}

#[test]
fn di_counts_only_as_the_clock_rises_with_cs_high() {
    let mut cart = mbc7(64);
    cart.write(0xA080, 0xC2, 0); // CS and CLK together: no edge for the chip (assumed)
    cart.write(0xA080, 0xC0, 0);
    cart.write(0xA080, 0xC2, 0);
    cart.write(0xA080, 0x82, 0);
    assert_eq!(m7(&mut cart).eeprom.phase, 0);
    cart.write(0xA080, 0xC2, 0);
    assert_eq!(m7(&mut cart).eeprom.phase, 1);
}

/// The Kirbys' 93LC56 ignores the top address bit; Command Master (16 Mbit) has a 93LC66.
#[test]
fn the_two_sizes() {
    let (mut small, mut large) = (mbc7(64), mbc7(128));
    assert_eq!(small.save_ram(0).unwrap().len(), 256);
    assert_eq!(large.save_ram(0).unwrap().len(), 512);
    for cart in [&mut small, &mut large] {
        send(cart, EWEN, None, 0);
        send(cart, WRITE | 0x83, Some(0x4567), 0);
    }
    let late = (5.0 * MS) as u64;
    assert_eq!(fetch(&mut small, 3, late, 1), 0x4567);
    assert_eq!(fetch(&mut large, 3, late, 1), 0xFFFF);
    assert_eq!(fetch(&mut large, 0x83, late, 1), 0x4567);
}

// -- persistence ---------------------------------------------------------------------

/// Every register away from its power-on value, in the middle of a word.
fn busy_cart() -> Cartridge {
    let mut cart = mbc7(64);
    cart.write(0x2000, 7, 0);
    {
        let m = m7(&mut cart);
        m.tilt_x = -5;
        m.tilt_y = 9;
    }
    cart.write(0xA010, 0xAA, 0);
    send(&mut cart, EWEN, None, 0);
    send(&mut cart, WRITE | 9, Some(0x1357), 0);
    let late = (5.0 * MS) as u64;
    cart.write(0xA080, 0x80, late);
    shift(&mut cart, 0x400 | READ | 9, 11, late);
    shift(&mut cart, 1, 6, late);
    cart
}

#[test]
fn a_state_goes_on_where_it_was() {
    let mut gb = board(busy_cart());
    let state = gb.save_state();
    let mut other = board(closed(64));
    other.load_state(&state).unwrap();
    assert_eq!(other.save_state(), state);
    assert_eq!(
        eeprom(&mut other.hw.cartridge),
        eeprom(&mut gb.hw.cartridge)
    );
    let late = (6.0 * MS) as u64;
    for c in [&mut gb, &mut other] {
        let cart = &mut c.hw.cartridge;
        assert_eq!(cart.read(0x4000, late), Some(7));
        assert_eq!(sample(cart), (0x81D5, 0x81D9));
        assert_eq!(m7(cart).tilt_x, -5);
        m7(cart).tilt_x = 50;
        cart.write(0xA010, 0xAA, late);
        assert_eq!(sample(cart), (0x81D5, 0x81D9)); // still latched
        assert_eq!(shift(cart, 0, 10, late), 0x1357 & 0x3FF);
    }
    // other.ram is other.eeprom.data in the reference: here one buffer by construction
    assert!(other.load_state(&state[..state.len() - 1]).is_err());
}

#[test]
fn a_save_survives_a_restart() {
    let mut cart = busy_cart();
    let save = cart.save_ram(0).unwrap();
    let mut after = mbc7(64);
    assert!(after.load_ram(&save, 0));
    assert_eq!(fetch(&mut after, 9, 0, 1), 0x1357);
    send(&mut after, WRITE | 9, Some(0), 0); // the write enable is off again
    assert_eq!(fetch(&mut after, 9, 0, 1), 0x1357);
}

/// The reference copies its board; here the copy is a new console loaded from the state.
#[test]
fn a_copy_of_the_board_carries_the_chip() {
    let gb = board(busy_cart());
    let state = gb.save_state();
    let mut twin = board(closed(64));
    twin.load_state(&state).unwrap();
    assert_eq!(
        serde_json::to_value(&twin.hw.cartridge.mapper).unwrap(),
        serde_json::to_value(&gb.hw.cartridge.mapper).unwrap()
    );
    let before = gb.hw.cartridge.ram.clone();
    twin.hw.cartridge.ram[0] ^= 1;
    assert_eq!(gb.hw.cartridge.ram, before);
}

/// Every field away from its power-on value; the EEPROM's programming started at t = 1000.
fn every_field_cart() -> Cartridge {
    let mut cart = mbc7(64);
    cart.write(0x2000, 7, 0);
    {
        let m = m7(&mut cart);
        m.tilt_x = -5;
        m.tilt_y = 9;
    }
    cart.write(0xA010, 0xAA, 0);
    send(&mut cart, EWEN, None, 0);
    send(&mut cart, WRITE | 9, Some(0x1357), 1000);
    let late = (5.0 * MS) as u64;
    cart.write(0xA080, 0x80, late);
    shift(&mut cart, 0x400 | READ | 9, 11, late);
    shift(&mut cart, 1, 6, late);
    cart
}

/// The reference's chips carry their own `save_state`; here the board's state holds the chip.
/// Every field of the chip and its EEPROM differs from power-on, so a field left out would show.
#[test]
fn a_state_carries_every_field() {
    let busy = every_field_cart();
    let fresh = closed(64);
    assert_ne!(format!("{:?}", busy.mapper), format!("{:?}", fresh.mapper));
    let wanted = format!("{:?}", busy.mapper);
    let state = board(busy).save_state();
    let mut other = board(fresh);
    other.load_state(&state).unwrap();
    assert_eq!(format!("{:?}", other.hw.cartridge.mapper), wanted);
    let st = other.save_state();
    assert!(other.load_state(&st[..st.len() - 1]).is_err());
}
