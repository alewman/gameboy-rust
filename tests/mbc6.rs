// SPDX-License-Identifier: MIT
//! MBC6 and its flash, on images made here: gameboy-python's `tests/test_mbc6.py`, its 23 tests
//! under the same names.
//!
//! The answers come from documents and from another person's readings of a real cartridge
//! (`cartridge/mbc6.rs` names them), not from a test program: these tests hold the code to them
//! and show nothing about the hardware by themselves. A test named `assumed` holds a choice of
//! this board that no source gives. `scripts/seeded_faults.py` judges the `chip:` faults with
//! this file.

use gameboy_rust::cartridge::mbc6::MBC6_TRAILER;
use gameboy_rust::cartridge::{Mapper, Mbc6};
use gameboy_rust::{load_cartridge, Cartridge, Clock, GameBoy, DMG_B};

const LOGO: [u8; 16] = [
    0xCE, 0xED, 0x66, 0x66, 0xCC, 0x0D, 0x00, 0x0B, 0x03, 0x73, 0x00, 0x83, 0x00, 0x0C, 0x00, 0x0D,
];
const SECTOR: usize = 128 * 1024;

/// One test a parameter set, as pytest counts them.
macro_rules! cases {
    ($body:ident: $($name:ident($($arg:expr),*)),+ $(,)?) => {
        $(#[test] fn $name() { $body($($arg),*) })+
    };
}

/// 1 MiB whose every 8 KiB bank starts with its own number, with a good header.
fn image() -> Vec<u8> {
    let mut rom = vec![0u8; 0x100000];
    for bank in 0..128 {
        rom[bank * 0x2000] = bank as u8;
    }
    rom[0x104..0x114].copy_from_slice(&LOGO);
    rom[0x147] = 0x20;
    rom[0x149] = 3;
    let mut sum: i32 = -0x19;
    for &b in &rom[0x134..0x14D] {
        sum -= b as i32;
    }
    rom[0x14D] = (sum & 0xFF) as u8;
    rom
}

fn mbc6() -> Cartridge {
    let cart = load_cartridge(&image(), Clock::Board).unwrap();
    assert!(matches!(cart.mapper, Mapper::Mbc6(_)));
    cart
}

/// A cartridge with the flash enabled and shown in both windows.
fn flash(write_enable: bool) -> Cartridge {
    let mut cart = mbc6();
    cart.write(0x0C00, 1, 0);
    cart.write(0x1000, write_enable as u8, 0);
    cart.write(0x2800, 8, 0);
    cart.write(0x3800, 8, 0);
    cart
}

fn m6(cart: &mut Cartridge) -> &mut Mbc6 {
    match &mut cart.mapper {
        Mapper::Mbc6(m) => m,
        _ => panic!("not an MBC6"),
    }
}

/// Write a flash address through window A (0) or B (1).
fn poke(cart: &mut Cartridge, address: usize, value: u8, window: usize) {
    cart.write((0x2000 + 0x1000 * window) as u16, (address >> 13) as u8, 0);
    cart.write(
        ((0x4000 + 0x2000 * window) | (address & 0x1FFF)) as u16,
        value,
        0,
    );
}

fn peek(cart: &mut Cartridge, address: usize, window: usize) -> u8 {
    cart.write((0x2000 + 0x1000 * window) as u16, (address >> 13) as u8, 0);
    cart.read(((0x4000 + 0x2000 * window) | (address & 0x1FFF)) as u16, 0)
        .unwrap()
}

fn command_at(cart: &mut Cartridge, values: &[u8], window: usize, last: usize) {
    for (i, &value) in values.iter().enumerate() {
        poke(cart, 0x5555, 0xAA, window);
        poke(cart, 0x2AAA, 0x55, window);
        poke(cart, if i == 0 { 0x5555 } else { last }, value, window);
    }
}

fn command(cart: &mut Cartridge, values: &[u8]) {
    command_at(cart, values, 0, 0x5555);
}

fn program(cart: &mut Cartridge, base: usize, data: &[u8], hidden: bool) {
    if hidden {
        command(cart, &[0x60, 0xE0]);
    } else {
        command(cart, &[0xA0]);
    }
    for (i, &value) in data.iter().enumerate() {
        poke(cart, base + i, value, 0);
    }
    poke(cart, base + 127, 0, 0);
}

/// $F0 is data until the block is full.
fn block() -> Vec<u8> {
    (0x7Fu8..=0xFE).collect()
}

fn board(cart: Cartridge) -> GameBoy {
    GameBoy::new(cart, DMG_B, None).unwrap()
}

// -- banks ---------------------------------------------------------------------------

#[test]
fn the_two_rom_windows_move_apart() {
    let mut cart = mbc6();
    assert_eq!(
        (cart.read(0x4000, 0), cart.read(0x6000, 0)),
        (Some(2), Some(3))
    ); // assumed
    for bank in 0..128usize {
        cart.write((0x2000 + bank * 16) as u16, bank as u8, 0);
        cart.write((0x3000 + bank * 16) as u16, (127 - bank) as u8, 0);
        assert_eq!(
            [
                cart.read(0, 0).unwrap(),
                cart.read(0x4000, 0).unwrap(),
                cart.read(0x6000, 0).unwrap()
            ],
            [0, bank as u8, (127 - bank) as u8]
        );
    }
    assert_eq!(cart.read(0xC000, 0), None);
}

#[test]
fn a_rom_bank_with_bit_7_reads_nothing() {
    let mut cart = mbc6();
    cart.write(0x2000, 0x85, 0);
    cart.write(0x3000, 5, 0);
    assert_eq!(
        (cart.read(0x4000, 0), cart.read(0x6000, 0)),
        (Some(0xFF), Some(5))
    );
}

#[test]
fn the_two_ram_windows() {
    let mut cart = mbc6();
    cart.write(0xA000, 1, 0);
    assert_eq!(cart.read(0xA000, 0), Some(0xFF));
    assert!(cart.ram.iter().all(|&b| b == 0));
    cart.write(0x03FF, 0x0A, 0);
    for bank in 0..8usize {
        cart.write(0x07FF, bank as u8, 0);
        cart.write(0xA123, 0x10 + bank as u8, 0);
        cart.write(0x0BFF, (bank | 0xF8) as u8, 0);
        assert_eq!(cart.read(0xB123, 0), Some(0x10 + bank as u8));
        assert_eq!(cart.ram[bank * 0x1000 + 0x123], 0x10 + bank as u8);
    }
    cart.write(0x0800, 2, 0);
    cart.write(0xB000, 0x77, 0);
    assert_eq!(
        (cart.read(0xA123, 0), cart.read(0xB123, 0)),
        (Some(0x17), Some(0x12))
    );
    assert_eq!(cart.ram[0x2000], 0x77);
    cart.write(0x0000, 0, 0);
    assert_eq!(cart.read(0xB000, 0), Some(0xFF));
    assert_eq!(cart.save_ram(0).unwrap(), cart.ram);
}

fn assumed_only_bit_3_selects_the_flash(value: u8, shown: u8) {
    let mut cart = mbc6();
    cart.write(0x0C00, 1, 0);
    for window in [0usize, 0x1000] {
        cart.write((0x2000 + window) as u16, 5, 0);
        cart.write((0x2800 + window) as u16, value, 0);
        assert_eq!(cart.read((0x4000 + 2 * window) as u16, 0), Some(shown));
    }
}
cases!(assumed_only_bit_3_selects_the_flash:
    assumed_only_bit_3_selects_the_flash_00(0x00, 5),
    assumed_only_bit_3_selects_the_flash_08(0x08, 0xFF),
    assumed_only_bit_3_selects_the_flash_c6(0xC6, 5),
);

#[test]
fn the_flash_needs_its_enable() {
    let mut cart = flash(true);
    cart.write(0x0C00, 0xFE, 0);
    command(&mut cart, &[0x90]);
    m6(&mut cart).flash.data[0] = 0x12;
    assert_eq!(peek(&mut cart, 0, 0), 0xFF);
    cart.write(0x0C00, 0x01, 0);
    assert_eq!(peek(&mut cart, 0, 0), 0x12); // the command was not heard
}

// -- commands ------------------------------------------------------------------------

fn identity(window: usize) {
    let mut cart = flash(false);
    command_at(&mut cart, &[0x90], window, 0x5555);
    assert_eq!(peek(&mut cart, 0x30, window), 0xC2);
    assert_eq!(peek(&mut cart, 0x31, window), 0x81);
    poke(&mut cart, 0x1234, 0xF0, window);
    assert_eq!(peek(&mut cart, 0, window), 0xFF);
}
cases!(identity: identity_a(0), identity_b(1));

fn a_broken_sequence_is_no_command(steps: &[(usize, u8)]) {
    let mut cart = flash(true);
    for &(address, value) in steps {
        poke(&mut cart, address, value, 0);
    }
    assert_eq!(peek(&mut cart, 0, 0), 0xFF);
    assert_eq!(m6(&mut cart).flash.mode, 0);
}
cases!(a_broken_sequence_is_no_command:
    a_broken_sequence_no_aa_55(
        &[(0x5555, 0xAA), (0x5555, 0x90)]
    ),
    a_broken_sequence_no_aa(
        &[(0x5554, 0xAA), (0x2AAA, 0x55), (0x5555, 0x90)]
    ),
    a_broken_sequence_no_55(
        &[(0x5555, 0xAA), (0x2AAB, 0x55), (0x5555, 0x90)]
    ),
    a_broken_sequence_wrong_address(
        &[(0x5555, 0xAA), (0x2AAA, 0x55), (0x5556, 0x90)]
    ),
    a_broken_sequence_reset(
        &[(0x5555, 0xAA), (0x2AAA, 0x55), (0x0000, 0xF0), (0x5555, 0x90)]
    ),
);

#[test]
fn a_wrong_second_byte_ends_the_pair() {
    let mut cart = flash(true);
    m6(&mut cart).flash.data.fill(0);
    command(&mut cart, &[0x80, 0x90]);
    command(&mut cart, &[0x10]);
    let flash = &m6(&mut cart).flash;
    assert!(flash.data.iter().all(|&b| b == 0));
    assert_eq!(flash.mode, 0);
}

#[test]
fn programming_a_block() {
    let mut cart = flash(true);
    let block = block();
    program(&mut cart, 0x4_0080, &block, false);
    assert_eq!(peek(&mut cart, 0, 0), 0x80); // finished
    poke(&mut cart, 0, 0xF0, 0);
    assert_eq!(peek(&mut cart, 0x4_0080, 0), block[0]); // read back through the bank
    {
        let data = &m6(&mut cart).flash.data;
        assert_eq!(&data[0x4_0080..0x4_0100], &block[..]);
        assert_eq!(data.iter().filter(|&&b| b == 0xFF).count(), 0x100000 - 128);
    }
    program(&mut cart, 0x4_0080, &[0x0F; 128], false);
    poke(&mut cart, 0, 0xF0, 0);
    let want: Vec<u8> = block.iter().map(|&b| b & 0x0F).collect(); // bits only clear
    assert_eq!(&m6(&mut cart).flash.data[0x4_0080..0x4_0100], &want[..]);
}

#[test]
fn a_block_is_stored_by_the_write_after_its_last_byte() {
    let mut cart = flash(true);
    command(&mut cart, &[0xA0]);
    for i in 0..128usize {
        poke(&mut cart, 0x4_0000 + i, 0, 0);
    }
    assert!(m6(&mut cart).flash.data.iter().all(|&b| b == 0xFF));
    poke(&mut cart, 0x4_0000, 0, 0); // not the last address
    assert!(m6(&mut cart).flash.data.iter().all(|&b| b == 0xFF));
    poke(&mut cart, 0x4_007F, 0xF0, 0); // $F0 leaves instead
    let flash = &m6(&mut cart).flash;
    assert!(flash.data.iter().all(|&b| b == 0xFF));
    assert_eq!(flash.mode, 0);
}

#[test]
fn erasing_a_sector_and_the_chip() {
    let mut cart = flash(true);
    {
        let flash = &mut m6(&mut cart).flash;
        flash.data.fill(0);
        flash.hidden.fill(0);
    }
    command_at(&mut cart, &[0x80, 0x30], 0, 2 * SECTOR + 0x123);
    assert_eq!(peek(&mut cart, 5, 0), 0x80);
    poke(&mut cart, 0, 0xF0, 0);
    {
        let data = &m6(&mut cart).flash.data;
        let hit: Vec<usize> = (0..8).filter(|&i| data[i * SECTOR] != 0).collect();
        assert_eq!(hit, vec![2]);
        assert_eq!(data.iter().filter(|&&b| b == 0xFF).count(), SECTOR);
    }
    command(&mut cart, &[0x80, 0x10]);
    poke(&mut cart, 0, 0xF0, 0);
    let flash = &m6(&mut cart).flash;
    assert_eq!(flash.data.iter().filter(|&&b| b == 0xFF).count(), 0x100000);
    assert!(flash.hidden.iter().all(|&b| b == 0));
}

fn erased(cart: &mut Cartridge, values: &[u8], last: usize) -> Vec<usize> {
    command_at(cart, values, 0, last);
    poke(cart, 0, 0xF0, 0);
    let got = {
        let data = &m6(cart).flash.data;
        (0..8).filter(|&i| data[i * SECTOR] != 0).collect()
    };
    m6(cart).flash.data.fill(0);
    got
}

/// The write enable and the chip's own lasting protection; the other sectors have none.
#[test]
fn sector_0_has_two_locks() {
    let mut cart = flash(false);
    m6(&mut cart).flash.data.fill(0);
    assert_eq!(erased(&mut cart, &[0x80, 0x30], 0), Vec::<usize>::new());
    assert_eq!(erased(&mut cart, &[0x80, 0x30], SECTOR), vec![1]);
    assert_eq!(
        erased(&mut cart, &[0x80, 0x10], 0x5555),
        vec![1, 2, 3, 4, 5, 6, 7]
    );
    command(&mut cart, &[0x60, 0x20]); // protecting needs the write enable too
    poke(&mut cart, 0, 0xF0, 0);
    assert!(!m6(&mut cart).flash.protected);
    cart.write(0x1FFF, 1, 0);
    assert_eq!(erased(&mut cart, &[0x80, 0x30], 0), vec![0]);
    command(&mut cart, &[0x60, 0x20]);
    assert_eq!(peek(&mut cart, 0, 0), 0x82);
    poke(&mut cart, 0, 0xF0, 0);
    assert_eq!(erased(&mut cart, &[0x80, 0x30], 0), Vec::<usize>::new());
    m6(&mut cart).flash.data.fill(0xFF);
    let block = block();
    program(&mut cart, 0, &block, false);
    poke(&mut cart, 0, 0xF0, 0);
    assert_eq!(m6(&mut cart).flash.data[0], 0xFF);
    command(&mut cart, &[0x60, 0x40]);
    assert_eq!(peek(&mut cart, 0, 0), 0x80);
    poke(&mut cart, 0, 0xF0, 0);
    program(&mut cart, 0, &block, false);
    assert_eq!(&m6(&mut cart).flash.data[..128], &block[..]);
}

#[test]
fn the_hidden_bytes() {
    let mut cart = flash(true);
    let block = block();
    program(&mut cart, 0x80, &block, true);
    poke(&mut cart, 0, 0xF0, 0);
    assert!(m6(&mut cart).flash.data.iter().all(|&b| b == 0xFF));
    command(&mut cart, &[0x77, 0x77]);
    let shown: Vec<u8> = (0..256).map(|i| peek(&mut cart, i, 0)).collect();
    let mut want = vec![0xFFu8; 128];
    want.extend_from_slice(&block);
    assert_eq!(shown, want);
    poke(&mut cart, 0, 0xF0, 0);
    assert_eq!(peek(&mut cart, 0x80, 0), 0xFF);
    cart.write(0x1000, 0, 0);
    for change in [Some([0x60u8, 0x04]), None] {
        if let Some(c) = change {
            command(&mut cart, &c);
        } else {
            program(&mut cart, 0, &block, true);
        }
        poke(&mut cart, 0, 0xF0, 0);
        let mut want = vec![0xFFu8; 128];
        want.extend_from_slice(&block);
        assert_eq!(m6(&mut cart).flash.hidden, want);
    }
    cart.write(0x1000, 1, 0);
    command(&mut cart, &[0x60, 0x04]);
    assert!(m6(&mut cart).flash.hidden.iter().all(|&b| b == 0xFF));
}

// -- persistence ---------------------------------------------------------------------

/// Every register away from its power-on value, in the middle of a block.
fn half_way() -> Cartridge {
    let mut cart = flash(true);
    cart.write(0x0000, 0x0A, 0);
    cart.write(0x0400, 5, 0);
    cart.write(0x0800, 6, 0);
    cart.write(0xB000, 0x99, 0);
    command(&mut cart, &[0x60, 0x20]);
    poke(&mut cart, 0, 0xF0, 0);
    let block = block();
    program(&mut cart, 0x80, &block, true);
    poke(&mut cart, 0, 0xF0, 0);
    command(&mut cart, &[0x60, 0xE0]);
    for i in 0..127usize {
        poke(&mut cart, i, i as u8, 0);
    }
    cart
}

#[test]
fn a_state_goes_on_where_it_was() {
    let mut a = board(half_way());
    let state = a.save_state();
    let mut b = board(mbc6());
    b.load_state(&state).unwrap();
    assert_eq!(b.save_state(), state);
    let fa = m6(&mut a.hw.cartridge).flash.clone();
    let fb = m6(&mut b.hw.cartridge).flash.clone();
    assert_eq!(fa, fb);
    assert_eq!(b.hw.cartridge.read(0xB000, 0), Some(0x99));
    poke(&mut b.hw.cartridge, 0x7F, 127, 0);
    poke(&mut b.hw.cartridge, 0x7F, 0, 0);
    {
        let flash = &m6(&mut b.hw.cartridge).flash;
        let mut want: Vec<u8> = (0..128u8).collect();
        want.extend_from_slice(&block());
        assert_eq!(flash.hidden, want);
        assert!(flash.data.iter().all(|&x| x == 0xFF));
    }
    assert!(b.load_state(&state[..state.len() - 1]).is_err());
}

#[test]
fn a_save_survives_a_restart() {
    let mut cart = half_way();
    m6(&mut cart).flash.data[0x123] = 0x34; // a byte of array data, away from erased
    let data = cart.save_ram(0).unwrap();
    assert_eq!(data.len(), 0x8000 + MBC6_TRAILER);
    let mut after = mbc6();
    assert!(after.load_ram(&data, 0));
    assert_eq!(after.ram, cart.ram);
    let (after_flash, cart_flash) = (m6(&mut after).flash.clone(), m6(&mut cart).flash.clone());
    assert!(after_flash.protected);
    assert_eq!(after_flash.data, cart_flash.data);
    assert_eq!(after_flash.data[0x123], 0x34);
    assert_eq!(after_flash.hidden, cart_flash.hidden);
    // somebody else's trailer
    let mut other_trailer = vec![0u8; 0x8000];
    other_trailer.extend_from_slice(&vec![b'x'; MBC6_TRAILER]);
    assert!(!after.load_ram(&other_trailer, 0));
    assert!(after.ram.iter().all(|&b| b == 0));
    assert_eq!(m6(&mut after).flash.hidden, cart_flash.hidden);
    assert!(after.load_ram(&vec![0u8; 0x8000], 0));
    assert!(!after.load_ram(&vec![0u8; 0x7FFF], 0));
    assert!(!after.load_ram(&data[..data.len() - 1], 0));
}

/// The reference copies its board; here the copy is a new console loaded from the state.
#[test]
fn a_copy_of_the_board_carries_the_chip() {
    let mut gb = board(half_way());
    let state = gb.save_state();
    let mut twin = board(mbc6());
    twin.load_state(&state).unwrap();
    assert_eq!(
        bincode::serialize(&twin.hw.cartridge.mapper).unwrap(),
        bincode::serialize(&gb.hw.cartridge.mapper).unwrap()
    );
    m6(&mut twin.hw.cartridge).flash.data[0] = 0;
    assert_eq!(m6(&mut gb.hw.cartridge).flash.data[0], 0xFF);
}

/// Every field away from its power-on value: the hidden block stored (mode STATUS, hidden_target
/// still true), a byte in the flash data, and a pair begun ($60 first, $AA given: step 1).
fn every_field_cart() -> Cartridge {
    let mut cart = half_way();
    poke(&mut cart, 0x7F, 0, 0);
    poke(&mut cart, 0x7F, 0, 0);
    m6(&mut cart).flash.data[0] = 0x12; // data away from erased
    poke(&mut cart, 0x5555, 0xAA, 0);
    poke(&mut cart, 0x2AAA, 0x55, 0);
    poke(&mut cart, 0x5555, 0x60, 0);
    poke(&mut cart, 0x5555, 0xAA, 0);
    cart
}

/// The reference's chips carry their own `save_state`; here the board's state holds the chip.
#[test]
fn a_state_carries_every_field() {
    let busy = every_field_cart();
    let fresh = mbc6();
    assert_ne!(format!("{:?}", busy.mapper), format!("{:?}", fresh.mapper));
    let wanted = format!("{:?}", busy.mapper);
    let state = board(busy).save_state();
    let mut other = board(fresh);
    other.load_state(&state).unwrap();
    assert_eq!(format!("{:?}", other.hw.cartridge.mapper), wanted);
    let st = other.save_state();
    assert!(other.load_state(&st[..st.len() - 1]).is_err());
}

// -- of the reference's tests/test_edges.py -------------------------------------------

/// No document: after a command that is none, the next one counts as if there had been none.
#[test]
fn an_unknown_flash_command_is_forgotten() {
    let identity = |commands: &[u8]| {
        let mut cart = flash(false);
        for &value in commands {
            command(&mut cart, &[value]);
        }
        [0, 1].map(|address| peek(&mut cart, address, 0))
    };
    assert_ne!(identity(&[]), identity(&[0x90]));
    assert_eq!(identity(&[0x12, 0x90]), identity(&[0x90]));
}

/// No document for the start; MBC6.md, "Flash Enable": off, the chip does not see the bus.
#[test]
fn the_flash_is_off_at_power_on() {
    let mut cart = mbc6();
    cart.write(0x2800, 8, 0);
    let shown = |cart: &mut Cartridge| [0, 1].map(|address| peek(cart, address, 0));
    command(&mut cart, &[0x90]);
    assert_eq!(shown(&mut cart), [0xFF, 0xFF]);
    cart.write(0x0C00, 1, 0);
    assert_eq!(shown(&mut cart), [0xFF, 0xFF]);
    command(&mut cart, &[0x90]);
    assert_ne!(shown(&mut cart), [0xFF, 0xFF]);
}

/// No document for the other bits.
#[test]
fn only_bit_3_shows_the_flash_in_both_windows() {
    let mut cart = flash(true);
    for value in 0..=255 {
        cart.write(0x2800, value, 0);
        cart.write(0x3800, !value, 0);
        let shown = (m6(&mut cart).flash_a, m6(&mut cart).flash_b);
        assert_eq!(shown, (value & 8 != 0, value & 8 == 0));
    }
}
