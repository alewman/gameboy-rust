// SPDX-License-Identifier: MIT
//! HuC1, HuC3 and Mani's MMM01 cartridges, on images made here: gameboy-python's
//! `tests/test_huc.py`, its 43 tests under the same names, three of the save state's own and
//! one for a seeded fault the 43 let through.
//!
//! The answers come from documents and from other people's readings of real cartridges
//! (`cartridge/huc.rs` names both), not from a test program: these tests hold the code to them and
//! show nothing about the hardware by themselves. A test named `stand_in` holds a choice of the
//! board that no source gives. `scripts/seeded_faults.py` judges the `chip:` faults with this file.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output};

use gameboy_rust::cartridge::huc::{CLOCK_RANGE, HUC3_TRAILER, MINUTE_T};
use gameboy_rust::cartridge::{Board, Huc1, Huc3, Mapper};
use gameboy_rust::{load_cartridge, Cartridge, Clock, GameBoy, DMG_B};

const LOGO: [u8; 16] = [
    0xCE, 0xED, 0x66, 0x66, 0xCC, 0x0D, 0x00, 0x0B, 0x03, 0x73, 0x00, 0x83, 0x00, 0x0C, 0x00, 0x0D,
];
const FRAME_T: u64 = 70224;

/// One test a parameter set, as pytest counts them.
macro_rules! cases {
    ($body:ident: $($name:ident($($arg:expr),*)),+ $(,)?) => {
        $(#[test] fn $name() { $body($($arg),*) })+
    };
}

/// A ROM whose every bank starts with its own number, with a good header.
fn image(kind: u8, banks: usize, ram: u8) -> Vec<u8> {
    let mut rom = vec![0u8; banks * 0x4000];
    for bank in 0..banks {
        rom[bank * 0x4000] = bank as u8;
    }
    put_header(&mut rom, 0, kind, ram);
    rom
}

fn put_header(rom: &mut [u8], at: usize, kind: u8, ram: u8) {
    rom[at + 0x104..at + 0x114].copy_from_slice(&LOGO);
    rom[at + 0x147] = kind;
    rom[at + 0x149] = ram;
    rom[at + 0x14D] = rom[at + 0x134..at + 0x14D]
        .iter()
        .fold(0u8, |sum, b| sum.wrapping_sub(*b).wrapping_sub(1));
}

fn load(rom: &[u8]) -> Cartridge {
    load_cartridge(rom, Clock::Board).expect("cartridge")
}

fn huc1() -> Cartridge {
    let cart = load(&image(0xFF, 64, 3));
    assert!(matches!(cart.mapper, Mapper::Huc1(_)));
    cart
}

fn huc3() -> Cartridge {
    let cart = load(&image(0xFE, 128, 3));
    assert!(matches!(cart.mapper, Mapper::Huc3(_)));
    cart
}

fn h1(cart: &mut Cartridge) -> &mut Huc1 {
    match &mut cart.mapper {
        Mapper::Huc1(m) => m,
        _ => panic!("not a HuC1"),
    }
}

fn h3(cart: &mut Cartridge) -> &mut Huc3 {
    match &mut cart.mapper {
        Mapper::Huc3(m) => m,
        _ => panic!("not a HuC3"),
    }
}

// -- both chips ----------------------------------------------------------------------

/// $FF and $FE are what an image without a header shows by chance (Sachen's multicarts).
fn a_type_byte_without_a_good_header_is_refused(kind: u8) {
    let mut rom = image(kind, 64, 3);
    rom[0x14D] ^= 1;
    assert!(load_cartridge(&rom, Clock::Board).is_err());
}
cases!(a_type_byte_without_a_good_header_is_refused:
    a_type_byte_without_a_good_header_is_refused_fe(0xFE),
    a_type_byte_without_a_good_header_is_refused_ff(0xFF),
);

fn rom_banks(mut cart: Cartridge, banks: u16) {
    assert_eq!(cart.read(0x4000, 0), Some(1));
    for bank in 0..banks {
        cart.write(0x2000 + bank * 0x40, bank as u8, 0);
        let shown = (cart.read(0x0000, 0), cart.read(0x4000, 0));
        assert_eq!(shown, (Some(0), Some(bank as u8))); // 0 stays 0
    }
    cart.write(0x3FFF, 0x80 | 5, 0);
    assert_eq!(cart.read(0x4000, 0), Some(5));
    cart.write(0x6000, 1, 0); // nothing there
    assert_eq!(cart.read(0x4000, 0), Some(5));
}
cases!(rom_banks: rom_banks_huc1(huc1(), 64), rom_banks_huc3(huc3(), 128));

fn ram_banks(mut cart: Cartridge) {
    cart.write(0x0000, 0x0A, 0);
    for bank in 0..4 {
        cart.write(0x4000, bank, 0);
        cart.write(0xA123, 0x50 + bank, 0);
    }
    for bank in 0..4 {
        cart.write(0x5FFF, bank | 0xF0, 0);
        assert_eq!(cart.read(0xA123, 0), Some(0x50 + bank));
        assert_eq!(cart.ram[bank as usize * 0x2000 + 0x123], 0x50 + bank);
    }
    assert_eq!(cart.read(0xC000, 0), None);
}
cases!(ram_banks: ram_banks_huc1(huc1()), ram_banks_huc3(huc3()));

// -- HuC1 ----------------------------------------------------------------------------

#[test]
fn huc1_ram_cannot_be_switched_off() {
    let mut cart = huc1();
    for select in [0x00, 0x0A, 0x0D, 0x0F, 0xFF] {
        cart.write(0x0000, select, 0);
        cart.write(0xA000, select ^ 0x55, 0);
        assert_eq!(cart.read(0xA000, 0), Some(select ^ 0x55));
    }
}

#[test]
fn huc1_infrared_register_replaces_the_ram() {
    let mut cart = huc1();
    cart.write(0xA000, 0x77, 0);
    cart.write(0xB000, 0x55, 0);
    let before = cart.ram.clone();
    cart.write(0x1FFF, 0x0E, 0);
    assert_eq!(cart.read(0xA000, 0), Some(0xC0));
    assert_eq!(cart.read(0xBFFF, 0), Some(0xC0));
    cart.write(0xB000, 0x01, 0);
    assert_eq!(cart.ram, before); // the write went to the transmitter alone
    assert!(h1(&mut cart).ir_led);
    assert_eq!(cart.read(0xA000, 0), Some(0xC0)); // it does not see its own light
    cart.write(0xB000, 0x00, 0);
    assert!(!h1(&mut cart).ir_led);
    h1(&mut cart).light = true;
    assert_eq!(cart.read(0xA000, 0), Some(0xC1));
    cart.write(0x0000, 0x00, 0);
    assert_eq!(cart.read(0xA000, 0), Some(0x77));
    assert_eq!(cart.read(0xB000, 0), Some(0x55));
}

#[test]
fn huc1_saves_its_ram_alone() {
    let mut cart = huc1();
    cart.write(0xBFFF, 0x12, 0);
    let mut wanted = vec![0u8; 0x8000];
    wanted[0x1FFF] = 0x12;
    assert_eq!(cart.save_ram(0), Some(wanted));
}

// -- HuC3 ----------------------------------------------------------------------------

/// The games' sequence (Pan Docs HuC3.md) at `t`; returns the four response bits.
fn command_at(cart: &mut Cartridge, value: u8, t: u64) -> u8 {
    cart.write(0x0000, 0x0D, t);
    assert_eq!(cart.read(0xA000, t).unwrap() & 1, 1);
    cart.write(0x0000, 0x0B, t);
    cart.write(0xA000, value, t);
    cart.write(0x0000, 0x0D, t);
    cart.write(0xA000, 0xFE, t);
    assert_eq!(cart.read(0xA000, t).unwrap() & 1, 1);
    cart.write(0x0000, 0x0C, t);
    cart.read(0xA000, t).unwrap() & 0x0F
}

/// ... in no time at all.
fn command(cart: &mut Cartridge, value: u8) -> u8 {
    let now = h3(cart).now;
    command_at(cart, value, now)
}

fn seek(cart: &mut Cartridge, index: u8) {
    command(cart, 0x40 | index & 0x0F);
    command(cart, 0x50 | index >> 4);
}

fn put(cart: &mut Cartridge, index: u8, nybbles: &[u8]) {
    seek(cart, index);
    for n in nybbles {
        command(cart, 0x30 | n);
    }
}

fn get(cart: &mut Cartridge, index: u8, count: usize) -> Vec<u8> {
    seek(cart, index);
    (0..count).map(|_| command(cart, 0x10)).collect()
}

fn nybbles(minutes: u16, days: u16) -> Vec<u8> {
    [minutes, days]
        .iter()
        .flat_map(|n| [0, 4, 8].map(|s| (n >> s & 0x0F) as u8))
        .collect()
}

fn set_clock(cart: &mut Cartridge, minutes: u16, days: u16) {
    let mut wanted = nybbles(minutes, days);
    wanted.extend([1, 0]);
    put(cart, 0x00, &wanted);
    command(cart, 0x61);
}

fn clock(cart: &mut Cartridge, t: u64) -> Vec<u8> {
    command_at(cart, 0x60, t);
    get(cart, 0x00, 6)
}

#[test]
fn huc3_ram_is_read_only_in_mode_0_and_gone_in_the_others() {
    let mut cart = huc3();
    cart.write(0x0000, 0xFA, 0); // the high four bits do not count
    cart.write(0xA000, 0x21, 0);
    cart.write(0x0000, 0x00, 0);
    cart.write(0xA000, 0x99, 0);
    assert_eq!(cart.read(0xA000, 0), Some(0x21));
    for mode in (1..10).chain([0x0F]) {
        cart.write(0x0000, mode, 0);
        cart.write(0xA000, 0x99, 0);
        assert_eq!(cart.read(0xA000, 0), Some(0xFF), "mode {mode}");
    }
    for mode in 0x0B..0x0F {
        cart.write(0x0000, mode, 0);
        cart.write(0xA000, 0x99, 0);
    }
    assert_eq!(cart.ram[0], 0x21);
}

/// What each register shows after $62 (forum thread 744; $E1 in $C was read off a cartridge).
#[test]
fn huc3_registers_share_bits() {
    let mut cart = huc3();
    assert_eq!(command(&mut cart, 0x62), 1);
    for (mode, shown) in [(0x0B, 0xE2), (0x0C, 0xE1), (0x0D, 0xE3), (0x0E, 0xE0)] {
        cart.write(0x0000, mode, 0);
        assert_eq!(cart.read(0xBFFF, 0), Some(shown), "mode {mode:X}");
    }
    h3(&mut cart).light = true;
    assert_eq!(cart.read(0xA000, 0), Some(0xE1));
    cart.write(0xA000, 1, 0);
    assert!(h3(&mut cart).ir_led);
    cart.write(0x0000, 0x0C, 0);
    cart.write(0xA000, 0x00, 0); // $C takes no write
    assert_eq!(cart.read(0xA000, 0), Some(0xE1));
    cart.write(0x0000, 0x0B, 0);
    cart.write(0xA000, 0x9C, 0);
    assert_eq!(cart.read(0xA000, 0), Some(0x9C));
    cart.write(0x0000, 0x0D, 0);
    assert_eq!(cart.read(0xA000, 0), Some(0x9F));
}

#[test]
fn huc3_a_command_waits_for_the_semaphore() {
    let mut cart = huc3();
    put(&mut cart, 0x20, &[7]);
    seek(&mut cart, 0x20);
    cart.write(0x0000, 0x0B, 0);
    cart.write(0xA000, 0x10, 0);
    cart.write(0x0000, 0x0D, 0);
    cart.write(0xA000, 0xFF, 0); // bit 0 set: no request
    let m = h3(&mut cart);
    assert_eq!((m.index, m.response), (0x20, 0));
    cart.write(0xA000, 0xFE, 0);
    let m = h3(&mut cart);
    assert_eq!((m.index, m.response), (0x21, 7));
}

#[test]
fn huc3_reads_and_writes_its_memory() {
    let mut cart = huc3();
    put(&mut cart, 0x3E, &[1, 2, 3]);
    assert_eq!(get(&mut cart, 0x3E, 3), [1, 2, 3]);
    seek(&mut cart, 0x40);
    assert_eq!(command(&mut cart, 0x25), 3); // a write leaves the response; no increment
    assert_eq!(command(&mut cart, 0x00), 5);
    assert_eq!(command(&mut cart, 0x00), 5);
    command(&mut cart, 0x70);
    assert_eq!(h3(&mut cart).index, 0x40);
    put(&mut cart, 0xFF, &[9]);
    assert_eq!(h3(&mut cart).index, 0x00);
    assert_eq!(get(&mut cart, 0xFF, 1), [9]);
    command(&mut cart, 0x53);
    command(&mut cart, 0x42); // each half of the address keeps the other
    assert_eq!(h3(&mut cart).index, 0x32);
    command(&mut cart, 0x51);
    assert_eq!(h3(&mut cart).index, 0x12);
}

#[test]
fn huc3_nybbles_08_to_1f_are_read_only_and_07_has_one_bit() {
    let mut cart = huc3();
    let before = h3(&mut cart).memory.clone();
    put(&mut cart, 0x07, &[0xF; 26]);
    let memory = &h3(&mut cart).memory;
    assert_eq!((memory[0x07], memory[0x20]), (1, 0xF));
    assert_eq!(memory[0x08..0x20], before[0x08..0x20]);
    assert_eq!(get(&mut cart, 0x08, 2), [0, 1]);
    assert_eq!(get(&mut cart, 0x1E, 2), [0xE, 1]);
}

#[test]
fn huc3_clock_counts_the_boards_cycles() {
    let mut cart = huc3();
    assert_eq!(MINUTE_T, 251_658_240);
    assert_eq!(clock(&mut cart, MINUTE_T - 1), [0; 6]);
    assert_eq!(clock(&mut cart, MINUTE_T), [1, 0, 0, 0, 0, 0]);
    set_clock(&mut cart, 1439, 0xFFE);
    let now = h3(&mut cart).now;
    assert_eq!(clock(&mut cart, now + MINUTE_T - 1), nybbles(1439, 0xFFE));
    assert_eq!(clock(&mut cart, now + MINUTE_T), nybbles(0, 0xFFF));
    // 4,096 days, then 0
    assert_eq!(clock(&mut cart, now + 1441 * MINUTE_T), nybbles(0, 0));
    assert_eq!(
        clock(&mut cart, now + (1441 + 1500) * MINUTE_T),
        nybbles(60, 1)
    );
}

#[test]
fn huc3_clock_is_copied_only_when_asked() {
    let mut cart = huc3();
    clock(&mut cart, 0);
    put(&mut cart, 0x06, &[5]);
    cart.tick_to(3 * MINUTE_T);
    assert_eq!(get(&mut cart, 0x00, 1), [0]);
    assert_eq!(clock(&mut cart, 3 * MINUTE_T), [3, 0, 0, 0, 0, 0]);
    assert_eq!(get(&mut cart, 0x06, 1), [5]);
}

fn huc3_setting_the_clock_asks_for_06_and_07(flags: [u8; 2], taken: bool) {
    let mut cart = huc3();
    let mut wanted = nybbles(600, 3);
    wanted.extend(flags);
    put(&mut cart, 0x00, &wanted);
    command(&mut cart, 0x61);
    let m = h3(&mut cart);
    assert_eq!(m.clock_minutes() == 3 * 1440 + 600, taken);
    assert_eq!(m.memory[0x06], if taken { 0 } else { flags[0] });
}
cases!(huc3_setting_the_clock_asks_for_06_and_07:
    huc3_setting_the_clock_asks_for_06_and_07_1_0([1, 0], true),
    huc3_setting_the_clock_asks_for_06_and_07_0_0([0, 0], false),
    huc3_setting_the_clock_asks_for_06_and_07_1_1([1, 1], false),
);

#[test]
fn huc3_setting_the_clock_moves_the_event_with_it() {
    let mut cart = huc3();
    set_clock(&mut cart, 100, 2);
    put(&mut cart, 0x58, &nybbles(1430, 2));
    set_clock(&mut cart, 120, 2);
    assert_eq!(get(&mut cart, 0x58, 6), nybbles(10, 3));
    set_clock(&mut cart, 100, 0); // back by two days and twenty minutes
    assert_eq!(get(&mut cart, 0x58, 6), nybbles(1430, 0));
    set_clock(&mut cart, 100, 0xFFF); // past the end of the range: it wraps
    set_clock(&mut cart, 200, 0xFFF);
    assert_eq!(get(&mut cart, 0x58, 6), nybbles((1430 + 100) % 1440, 0));
}

#[test]
fn huc3_stand_in_the_end_of_list_bit_is_not_part_of_the_event() {
    let mut cart = huc3();
    put(&mut cart, 0x58, &nybbles(0x800, 0));
    set_clock(&mut cart, 5, 0);
    assert_eq!(get(&mut cart, 0x58, 6), nybbles(0x805, 0));
}

#[test]
fn huc3_tone_takes_two_commands_and_27() {
    let mut cart = huc3();
    command(&mut cart, 0x6E);
    command(&mut cart, 0x6E);
    assert_eq!(h3(&mut cart).tones, 0); // $27 is 0
    put(&mut cart, 0x26, &[2, 1]);
    put(&mut cart, 0x00, &[3, 4]);
    command(&mut cart, 0x6E);
    assert_eq!(h3(&mut cart).tones, 0);
    command(&mut cart, 0x6E);
    let m = h3(&mut cart);
    assert_eq!((m.tones, m.tone), (1, Some((2, 1))));
    assert_eq!(get(&mut cart, 0x00, 2), [0, 0]);
    command(&mut cart, 0x6E);
    command(&mut cart, 0x62);
    command(&mut cart, 0x6E);
    assert_eq!(h3(&mut cart).tones, 1); // stand-in: the pair was broken
}

#[test]
fn huc3_save_keeps_the_ram_the_clock_and_the_running_minute() {
    let mut cart = huc3();
    cart.write(0x0000, 0x0A, 0);
    cart.write(0xA000, 0x5A, 0);
    set_clock(&mut cart, 77, 5);
    put(&mut cart, 0x28, &[1, 2, 3]);
    let data = cart.save_ram(10 * MINUTE_T + 1234).unwrap(); // it ticks the clock first
    assert_eq!(data.len(), 0x8000 + HUC3_TRAILER);
    assert_eq!(HUC3_TRAILER, 140);
    // the layout, byte by byte: the tag, $29:$28, and the 1,234 cycles into the minute
    assert_eq!(&data[0x8000..0x8008], b"HuC3\x01\0\0\0");
    assert_eq!(data[0x8008 + 0x14], 0x21);
    assert_eq!(data[0x8088..], 1234u32.to_le_bytes());
    let mut other = huc3();
    other.load_ram(&data, 0);
    assert_eq!(other.read(0xA000, 0), Some(0x5A));
    assert_eq!(h3(&mut other).memory, h3(&mut cart).memory);
    assert_eq!(other.save_ram(0).unwrap(), data);
    // stand-in: no time passed while off
    assert_eq!(clock(&mut other, MINUTE_T - 1235), nybbles(87, 5));
    assert_eq!(clock(&mut other, MINUTE_T - 1234), nybbles(88, 5));
}

#[test]
fn huc3_takes_a_save_of_bare_ram() {
    let mut cart = huc3();
    // or another emulator's trailer
    for trailer in [vec![], vec![0x22; 17], vec![0x22; HUC3_TRAILER]] {
        let mut data = vec![0x11u8; 0x8000];
        let bare = trailer.is_empty();
        data.extend(trailer);
        assert_eq!(cart.load_ram(&data, 0), bare);
        assert_eq!(cart.ram, [0x11; 0x8000]);
        assert_eq!(h3(&mut cart).memory, h3(&mut huc3()).memory);
        assert_eq!(h3(&mut cart).phase, 0);
    }
}

#[test]
fn huc3_knows_its_own_save_file() {
    let mut cart = huc3();
    let data = cart.save_ram(0).unwrap();
    assert!(cart.load_ram(&data, 0));
    let mut longer = data.clone();
    longer.push(0);
    for other in [
        &data[1..],
        &longer[..],
        &data[..data.len() - 1],
        &data[..0x2000],
    ] {
        assert!(!cart.load_ram(other, 0));
    }
}

#[test]
fn huc3_moved_to_a_second_board() {
    // The host brings the clock up to the old board's time first; without that the time since
    // the last command is lost, a limit docs/cartridge.md states.
    for (told, minutes) in [(true, 5), (false, 2)] {
        let mut cart = huc3();
        cart.tick_to(0);
        let old_t = 3 * MINUTE_T; // three minutes in which the game gives no command
        if told {
            cart.tick_to(old_t);
        }
        let mut gb = GameBoy::new(cart, DMG_B, None).unwrap();
        assert!(gb.hw.t < MINUTE_T);
        gb.hw.cartridge.tick_to(2 * MINUTE_T);
        assert_eq!(h3(&mut gb.hw.cartridge).clock_minutes(), minutes);
    }
}

#[test]
fn huc3_clock_goes_on_over_a_new_power_on() {
    let mut cart = huc3();
    cart.tick_to(2 * MINUTE_T + 10);
    assert_eq!(clock(&mut cart, MINUTE_T - 11)[0], 2);
    assert_eq!(clock(&mut cart, MINUTE_T - 10)[0], 3);
    assert!(h3(&mut cart).clock_minutes() < CLOCK_RANGE);
}

// -- states --------------------------------------------------------------------------

fn busy_huc1() -> Cartridge {
    let mut cart = huc1();
    for (address, value) in [
        (0x4000, 2),
        (0xA000, 9),
        (0x2000, 7),
        (0x0000, 0x0E),
        (0xA000, 1),
    ] {
        cart.write(address, value, 0);
    }
    h1(&mut cart).light = true;
    cart
}

fn busy_huc3() -> Cartridge {
    let mut cart = huc3();
    cart.write(0x4000, 3, 0);
    cart.write(0x2000, 9, 0);
    cart.write(0x0000, 0x0A, 0);
    cart.write(0xA000, 8, 0);
    cart.write(0x0000, 0x0E, 0);
    cart.write(0xA000, 1, 0);
    h3(&mut cart).light = true;
    put(&mut cart, 0x26, &[3, 1]);
    command(&mut cart, 0x6E);
    command(&mut cart, 0x6E);
    set_clock(&mut cart, 9, 9);
    command(&mut cart, 0x62);
    command_at(&mut cart, 0x6E, 3 * MINUTE_T + 5);
    cart
}

/// The chip's fields by name, the RAM among them; and the chip as `Debug` prints it, since a field
/// that serde skips is missing by name on both sides of a comparison.
fn fields(cart: &Cartridge) -> serde_json::Map<String, serde_json::Value> {
    let (chip, whole) = match &cart.mapper {
        Mapper::Huc1(m) => (serde_json::to_value(m), format!("{m:?}")),
        Mapper::Huc3(m) => (serde_json::to_value(m), format!("{m:?}")),
        _ => panic!("another chip"),
    };
    let mut out = chip.unwrap().as_object().unwrap().clone();
    out.insert("chip".into(), whole.into());
    out.insert("ram".into(), serde_json::to_value(&cart.ram).unwrap());
    out
}

fn board(cart: Cartridge) -> GameBoy {
    GameBoy::new(cart, DMG_B, None).unwrap()
}

/// The reference's chips carry their own `save_state`; here the board's state holds the chip.
fn a_state_carries_every_field(busy: Cartridge, new: fn() -> Cartridge) {
    let (wanted, fresh) = (fields(&busy), fields(&new()));
    for (name, value) in &wanted {
        // every field differs from power-on, so a field left out would show
        assert!(name == "rom_mask" || *value != fresh[name], "{name}");
    }
    let state = board(busy).save_state();
    let mut other = board(new());
    other.load_state(&state).unwrap();
    assert_eq!(fields(&other.hw.cartridge), wanted);
    assert_eq!(other.hw.cartridge.rom, new().rom);
    assert!(board(new()).load_state(&state[..state.len() - 1]).is_err());
}
cases!(a_state_carries_every_field:
    a_state_carries_every_field_huc1(busy_huc1(), huc1),
    a_state_carries_every_field_huc3(busy_huc3(), huc3),
);

/// The reference copies its board; here the copy is a new console loaded from the state.
#[test]
fn a_copied_board_goes_on_the_same() {
    let mut rom = image(0xFE, 64, 3);
    // loop: select $D, run the command in $B again and again; the program reads its answers
    let code = [
        0x3E, 0x0B, 0xEA, 0x00, 0x00, 0x3E, 0x60, 0xEA, 0x00, 0xA0, 0x3E, 0x0D, 0xEA, 0x00, 0x00,
        0x3E, 0xFE, 0xEA, 0x00, 0xA0, 0xFA, 0x00, 0xA0, 0x18, 0xE5,
    ];
    rom[0x100..0x103].copy_from_slice(&[0xC3, 0x50, 0x01]);
    rom[0x150..0x150 + code.len()].copy_from_slice(&code);
    let mut gb = board(load(&rom));
    h3(&mut gb.hw.cartridge).phase = MINUTE_T - FRAME_T; // the minute ends one frame on
    gb.run_frames(1);
    let mut twin = board(load(&rom));
    twin.load_state(&gb.save_state()).unwrap();
    for b in [&mut gb, &mut twin] {
        b.run_frames(3);
    }
    assert_eq!(h3(&mut gb.hw.cartridge).clock_minutes(), 1);
    assert_eq!(fields(&gb.hw.cartridge), fields(&twin.hw.cartridge));
    assert_eq!((gb.hw.t, gb.cpu.pc), (twin.hw.t, twin.cpu.pc));
}

// -- Mani 4 in 1 -----------------------------------------------------------------------

fn mani(first: u8, menu: u8) -> Vec<u8> {
    let mut rom = image(first, 32, 0);
    let at = rom.len() - 0x8000;
    put_header(&mut rom, at, menu, 0);
    rom
}

fn pair(cart: &mut Cartridge) -> (u8, u8) {
    (cart.read(0x0000, 0).unwrap(), cart.read(0x4000, 0).unwrap())
}

#[test]
fn mani_menu_of_type_11_is_an_mmm01() {
    let mut cart = load(&mani(0x01, 0x11));
    assert!(matches!(cart.mapper, Mapper::Mmm01(_)));
    assert_eq!(cart.header.board, Board::Mmm01);
    assert_eq!(pair(&mut cart), (30, 31)); // the menu
}

/// A Mani menu's own four writes, for 128 KiB games: the third game is $68, $30, $70, $40.
fn an_mmm01_maps_the_chosen_game(game: u8) {
    let mut cart = load(&mani(0x01, 0x11));
    let first = game * 8;
    for (address, value) in [(0x2000, 0x60 | first), (0x6000, 0x30), (0x4000, 0x70)] {
        cart.write(address, value, 0);
        assert_eq!(pair(&mut cart), (30, 31)); // the menu until the last write
    }
    cart.write(0x0000, 0x40, 0);
    assert_eq!(pair(&mut cart), (first, first + 1));
    for bank in 0..32u8 {
        cart.write(0x2000, bank, 0); // the game cannot leave its 128 KiB
        assert_eq!(pair(&mut cart), (first, first + (bank % 8).max(1)));
    }
    cart.write(0x6000, 0x3E, 0); // nor change the mask any more
    cart.write(0x2000, 0x1F, 0);
    assert_eq!(pair(&mut cart), (first, first + 7));
}
cases!(an_mmm01_maps_the_chosen_game:
    an_mmm01_maps_the_chosen_game_0(0),
    an_mmm01_maps_the_chosen_game_1(1),
    an_mmm01_maps_the_chosen_game_2(2),
    an_mmm01_maps_the_chosen_game_3(3),
);

fn mmm01_rom_mask_sits_in_bits_1_to_5(mask: u8, kept: u8) {
    let mut cart = load(&mani(0x01, 0x11));
    cart.write(0x2000, 0x1F, 0);
    cart.write(0x6000, mask, 0);
    cart.write(0x0000, 0x40, 0);
    assert_eq!(pair(&mut cart), (kept, 31));
}
cases!(mmm01_rom_mask_sits_in_bits_1_to_5:
    mmm01_rom_mask_sits_in_bits_1_to_5_00(0x00, 0),
    mmm01_rom_mask_sits_in_bits_1_to_5_20(0x20, 0x10),
    mmm01_rom_mask_sits_in_bits_1_to_5_3c(0x3C, 0x1E),
    mmm01_rom_mask_sits_in_bits_1_to_5_3e(0x3E, 0x1E),
);

/// 8 MiB of ROM and 128 KiB of RAM, whose every byte is its bank's number.
fn mmm01_with_ram() -> Cartridge {
    let mut rom = image(0x01, 512, 0);
    let at = rom.len() - 0x8000;
    put_header(&mut rom, at, 0x0D, 4);
    let mut cart = load(&rom);
    for (i, byte) in cart.ram.iter_mut().enumerate() {
        *byte = (i >> 13) as u8;
    }
    cart
}

#[test]
fn mmm01_ram_banks_under_a_mask() {
    let mut cart = mmm01_with_ram();
    cart.write(0x4000, 0x0E, 0); // RAM high 3, low 2
    cart.write(0x0000, 0x2A, 0); // bit 1 of the low part is the game's
    cart.write(0x0000, 0x6A, 0);
    cart.write(0x4000, 0x01, 0);
    assert_eq!(cart.read(0xA000, 0), Some(14)); // mode 0: the game's bank 0
    cart.write(0x6000, 1, 0);
    assert_eq!(cart.read(0xA000, 0), Some(15));
    cart.write(0x4000, 0x00, 0);
    assert_eq!(cart.read(0xA000, 0), Some(14));
}

#[test]
fn mmm01_multiplex_trades_the_ram_bank_for_rom() {
    let mut cart = mmm01_with_ram();
    cart.write(0x2000, 0x60, 0); // ROM mid 3
    cart.write(0x6000, 0x40, 0);
    cart.write(0x4000, 0x12, 0); // ROM high 1, RAM low 2
    cart.write(0x0000, 0x2A, 0);
    cart.write(0x0000, 0x6A, 0);
    cart.write(0x4000, 0x01, 0);
    cart.write(0x2000, 0x05, 0);
    assert_eq!(pair(&mut cart), (0xC0, 0xE5)); // 1:10:00000 and 1:11:00101
    cart.write(0x6000, 1, 0);
    assert_eq!(pair(&mut cart), (0xE0, 0xE5));
    assert_eq!(cart.read(0xA000, 0), Some(3));
}

#[test]
fn type_11_in_the_last_bank_is_an_mmm01_only_beside_an_mbc1() {
    assert!(matches!(load(&mani(0x11, 0x11)).mapper, Mapper::Mbc3(_)));
    assert!(matches!(load(&mani(0x01, 0x13)).mapper, Mapper::Mbc1(_)));
    let mut rom = mani(0x01, 0x11);
    let at = rom.len() - 0x8000 + 0x14D;
    rom[at] ^= 1; // a header that is not whole
    assert!(matches!(load(&rom).mapper, Mapper::Mbc1(_)));
}

// -- images of any size --------------------------------------------------------------------

/// The next power of two decides the mask; past the end is $FF, as SameBoy has it.
fn every_bank_of_an_odd_sized_image_is_reached(kind: u8, size: f64) {
    let len = (size * 0x4000 as f64) as usize;
    let mut rom = vec![0u8; len];
    let mut at = 0;
    while at < len {
        rom[at] = (at / 0x4000) as u8 + 1;
        at += 0x4000;
    }
    rom[0x147] = kind;
    let mut cart = load(&rom);
    let whole = if size < 4.0 { 4 } else { 8 };
    for bank in 1..16u16 {
        cart.write(0x2100, bank as u8, 0);
        let wanted = if ((bank % whole) as f64) < size {
            bank % whole + 1
        } else {
            0xFF
        };
        assert_eq!(
            cart.read(0x4000, 0),
            Some(wanted as u8),
            "{kind:#04x} {size} bank {bank}"
        );
    }
    assert_eq!(
        cart.read(0x7FFF, 0),
        Some(if size == 8.0 { 0 } else { 0xFF }),
        "{kind:#04x} {size}"
    );
}
cases!(every_bank_of_an_odd_sized_image_is_reached:
    every_bank_mbc1_3(0x01, 3.0), every_bank_mbc1_5(0x01, 5.0), every_bank_mbc1_6(0x01, 6.0),
    every_bank_mbc1_8(0x01, 8.0), every_bank_mbc1_2_5(0x01, 2.5),
    every_bank_mbc2_3(0x05, 3.0), every_bank_mbc2_5(0x05, 5.0), every_bank_mbc2_6(0x05, 6.0),
    every_bank_mbc2_8(0x05, 8.0), every_bank_mbc2_2_5(0x05, 2.5),
    every_bank_mbc3_3(0x11, 3.0), every_bank_mbc3_5(0x11, 5.0), every_bank_mbc3_6(0x11, 6.0),
    every_bank_mbc3_8(0x11, 8.0), every_bank_mbc3_2_5(0x11, 2.5),
    every_bank_mbc5_3(0x19, 3.0), every_bank_mbc5_5(0x19, 5.0), every_bank_mbc5_6(0x19, 6.0),
    every_bank_mbc5_8(0x19, 8.0), every_bank_mbc5_2_5(0x19, 2.5),
);

/// Bank $85 is bank 5 of an MBC3's 128, and the 133rd of an MBC30's 256 (DOC gb-ctr, "MBC30":
/// 256 ROM and 8 RAM banks; the header does not name it).
fn mbc30_has_a_bank_register_of_eight_bits(rom_code: u8, ram_code: u8, bank: u8) {
    let mut cart = load(&image(0x10, 2usize << rom_code, ram_code));
    assert!(matches!(cart.mapper, Mapper::Mbc3(_)));
    cart.write(0x2000, 0x85, 0);
    assert_eq!(cart.read(0x4000, 0), Some(bank));
    // $80 keeps its top bit on an MBC30 (bank 0 of a smaller ROM), and is 0, so 1, on an MBC3
    cart.write(0x2000, 0x80, 0);
    assert_eq!(
        cart.read(0x4000, 0),
        Some(match (rom_code, ram_code) {
            (6, 3) => 1,
            (7, 3) => 0x80,
            _ => 0,
        })
    );
}
cases!(mbc30_has_a_bank_register_of_eight_bits:
    mbc30_has_a_bank_register_of_eight_bits_mbc3_2_mib(6, 3, 0x05),
    mbc30_has_a_bank_register_of_eight_bits_4_mib(7, 3, 0x85),
    mbc30_has_a_bank_register_of_eight_bits_2_mib_64_kib_ram(6, 5, 0x05),
    mbc30_has_a_bank_register_of_eight_bits_1_mib_64_kib_ram(5, 5, 0x05),
);

#[test]
fn a_whole_image_is_left_as_it_is() {
    for banks in [2usize, 4, 8, 512] {
        let rom = vec![0u8; banks * 0x4000];
        assert_eq!(load(&rom).rom, rom);
    }
}

#[test]
fn mmm01_the_menu_ends_the_image_whatever_its_size() {
    let mut rom = vec![0u8; 0x60000]; // 24 banks
    let menu = rom.len() - 0x8000;
    rom[menu + 0x104..menu + 0x114].copy_from_slice(&LOGO);
    rom[menu + 0x147] = 0x0B;
    rom[menu] = 0x22;
    rom[menu + 0x4000] = 0x33;
    let mut cart = load(&rom);
    assert_eq!(
        (cart.read(0x0000, 0), cart.read(0x4000, 0)),
        (Some(0x22), Some(0x33))
    );
}

// -- the MBC3 clock's save and registers ----------------------------------------------------

const CLOCK_SECOND: u64 = 4_194_304;

fn mbc3(clock: Clock) -> Cartridge {
    let mut rom = vec![0u8; 0x8000];
    rom[0x147] = 0x10; // MBC3+TIMER+RAM+BATTERY
    rom[0x148] = 0;
    rom[0x149] = 3;
    load_cartridge(&rom, clock).expect("mbc3")
}

fn read_clock(cart: &mut Cartridge, register: u8, t: u64) -> i64 {
    cart.write(0x6000, 0, t);
    cart.write(0x6000, 1, t);
    cart.write(0x4000, register, t);
    cart.read(0xA000, t).unwrap() as i64
}

const CLOCK: [u32; 10] = [1, 2, 3, 4, 0, 5, 6, 7, 8, 1]; // live, then latched

fn trailer(words: [u32; 10], saved_at: u64, length: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for w in words {
        out.extend_from_slice(&w.to_le_bytes());
    }
    let bytes = saved_at.to_le_bytes();
    out.extend_from_slice(&bytes[..length - 40]);
    out
}

/// The latched registers, then the running ones.
fn clocks(cart: &mut Cartridge, t: u64) -> Vec<i64> {
    cart.write(0x0000, 0x0A, t);
    let mut shown = Vec::new();
    for _ in 0..2 {
        for register in 0x08..=0x0C {
            cart.write(0x4000, register, t);
            shown.push(cart.read(0xA000, t).unwrap() as i64);
        }
        cart.write(0x6000, 1, t);
    }
    shown
}

/// 0.9 s into a second when halted: a write of the seconds alone forgets it.
fn mbc3_seconds_written_while_halted_start_a_whole_second(register: u16, first: i64) {
    let mut cart = mbc3(Clock::Board);
    assert!(matches!(cart.mapper, Mapper::Mbc3(_)));
    cart.write(0x0000, 0x0A, 0);
    let mut t = 0u64; // the clock starts at 0.0 s on the board's time
    t += 3_774_874; // 0.9 s
    for (select, value, wait) in [
        (0x0Cu16, 0x40u8, 5 * CLOCK_SECOND),
        (register, 0, 5 * CLOCK_SECOND),
        (0x0C, 0x00, 838_861),
    ] {
        cart.write(0x4000, select as u8, t);
        cart.write(0xA000, value, t);
        t += wait;
    }
    assert_eq!(read_clock(&mut cart, 0x08, t), first);
    t += 3_145_728; // 0.75 s: 0.95 s after the release
    assert_eq!(read_clock(&mut cart, 0x08, t), first);
    t += 419_430;
    assert_eq!(read_clock(&mut cart, 0x08, t), 1);
}
cases!(mbc3_seconds_written_while_halted_start_a_whole_second:
    mbc3_seconds_written_while_halted_start_a_whole_second_seconds(0x08, 0),
    mbc3_seconds_written_while_halted_start_a_whole_second_minutes(0x09, 1),
);

/// RAM with or without a clock trailer of any size: the trailer is found by the file's size.
fn mbc3_takes_the_clock_of_a_file_of_any_ram_size(ram: usize, length: usize) {
    let mut cart = mbc3(Clock::Board);
    let t = 160 * CLOCK_SECOND;
    let mut data = vec![0x07u8; ram];
    data.extend(trailer(CLOCK, 100, length));
    let fits = cart.load_ram(&data, t);
    assert_eq!(fits, ram == 0x8000);
    let mut wanted = vec![0x07u8; ram.min(0x8000)];
    wanted.resize(0x8000, 0);
    assert_eq!(cart.ram, wanted);
    assert_eq!(clocks(&mut cart, t), [5, 6, 7, 8, 1, 1, 3, 3, 4, 0]); // and a minute on
}
cases!(mbc3_takes_the_clock_of_a_file_of_any_ram_size:
    mbc3_clock_its_ram_48(0x8000, 48), mbc3_clock_its_ram_44(0x8000, 44),
    mbc3_clock_less_ram_48(0x2000, 48), mbc3_clock_less_ram_44(0x2000, 44),
    mbc3_clock_more_ram_48(0x10000, 48), mbc3_clock_more_ram_44(0x10000, 44),
);

fn mbc3_with_2_kib_knows_its_own_save(length: usize) {
    let mut rom = vec![0u8; 0x8000];
    rom[0x147] = 0x10;
    rom[0x149] = 1;
    let mut cart = load_cartridge(&rom, Clock::Board).unwrap();
    let t = 160 * CLOCK_SECOND;
    let mut data = vec![0x07u8; 0x800];
    data.extend(trailer(CLOCK, 100, length));
    assert!(cart.load_ram(&data, t));
    assert_eq!(cart.ram, [0x07; 0x800]);
    assert_eq!(clocks(&mut cart, t)[..5], [5, 6, 7, 8, 1]);
}
cases!(mbc3_with_2_kib_knows_its_own_save:
    mbc3_with_2_kib_knows_its_own_save_48(48), mbc3_with_2_kib_knows_its_own_save_44(44),
);

#[test]
fn mbc3_a_damaged_clock_has_only_the_bits_there_are() {
    let mut cart = mbc3(Clock::Board);
    let mut data = vec![0u8; 0x8000];
    data.extend(trailer([0xFFFFFFFF; 10], 100, 48));
    assert!(cart.load_ram(&data, 100 * CLOCK_SECOND));
    assert_eq!(
        clocks(&mut cart, 100 * CLOCK_SECOND),
        [0x3F, 0x3F, 0x1F, 0xFF, 0xC1, 0x3F, 0x3F, 0x1F, 0xFF, 0xC1]
    );
}

#[test]
fn mbc3_files_that_are_not_its_save() {
    let mut cart = mbc3(Clock::Board);
    let t = 0;
    assert!(cart.load_ram(&vec![0x01u8; 0x8000], t)); // bare RAM: nothing would be lost
    for size in [
        0usize,
        0x2000,
        0x7FFF,
        0x8001,
        0x8000 + 47,
        0x8000 + 49,
        0x10000,
    ] {
        assert!(!cart.load_ram(&vec![0x02u8; size], t), "{size}");
        assert_eq!(cart.ram.len(), 0x8000);
    }
    assert_eq!(clocks(&mut cart, t), [0i64; 10]);
    let mut rom = vec![0u8; 0x8000];
    rom[0x147] = 0x13; // no clock: a trailer means nothing to it
    rom[0x149] = 3;
    let mut plain = load_cartridge(&rom, Clock::Board).unwrap();
    let mut data = vec![0u8; 0x8000];
    data.extend(trailer(CLOCK, 100, 48));
    assert!(!plain.load_ram(&data, t));
}

// -- the command line, and what a host saves ---------------------------------------------

fn temporary(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("huc-{}-{name}", std::process::id()))
}

fn gameboy(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gameboy"))
        .args(args)
        .output()
        .expect("the command runs")
}

#[test]
fn the_command_line_reads_a_zip() {
    let path = temporary("game.zip");
    let mut archive = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in [
        ("readme.txt", b"not this".to_vec()),
        ("game.gb", image(0xFF, 2, 3)),
    ] {
        archive.start_file(name, stored).unwrap();
        archive.write_all(&data).unwrap();
    }
    archive.finish().unwrap();
    let out = gameboy(&[path.to_str().unwrap(), "--frames", "1"]);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stderr).contains("huc1"));
}

#[test]
fn the_command_line_refuses_a_zip_without_an_image() {
    let (empty, broken) = (temporary("empty.zip"), temporary("broken.zip"));
    let archive = zip::ZipWriter::new(std::fs::File::create(&empty).unwrap());
    archive.finish().unwrap();
    std::fs::write(&broken, b"not a zip").unwrap();
    for path in [empty, broken] {
        let out = gameboy(&[path.to_str().unwrap()]);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&out.stderr).contains("no image in"));
    }
}

/// The reference's window calls `tick_to` before it saves; a host here gives `save_ram` the time.
#[test]
fn the_console_saves_the_clock_up_to_now() {
    let rom = image(0xFE, 64, 3);
    let mut gb = board(load(&rom));
    h3(&mut gb.hw.cartridge).phase = MINUTE_T - FRAME_T;
    gb.run_frames(1);
    gb.run_frames(1);
    let t = gb.hw.t;
    let data = gb.hw.cartridge.save_ram(t).unwrap();
    let mut again = load(&rom);
    again.load_ram(&data, 0);
    let m = h3(&mut again);
    assert_eq!(m.clock_minutes(), 1);
    assert!(0 < m.phase && m.phase < 2 * FRAME_T);
}

// -- the state file (this board's own; the reference has none) ----------------------------

#[test]
fn a_state_of_the_old_format_is_refused_and_changes_nothing() {
    let mut state = board(busy_huc3()).save_state();
    assert_eq!(&state[..8], b"GBRUST10");
    state[..8].copy_from_slice(b"GBRUST09");
    let mut gb = board(huc3());
    let before = gb.save_state();
    assert!(gb.load_state(&state).is_err());
    assert_eq!(gb.save_state(), before);
}

#[test]
fn a_state_of_another_chip_is_refused_and_changes_nothing() {
    let state = board(busy_huc1()).save_state(); // the same 32 KiB of RAM
    let mut gb = board(huc3());
    let before = gb.save_state();
    assert!(gb.load_state(&state).is_err());
    assert_eq!(gb.save_state(), before);
}

/// The MMM01's masks and banks, with a game chosen.
#[test]
fn a_state_carries_a_chosen_game() {
    let rom = mani(0x01, 0x11);
    let mut cart = load(&rom);
    for (address, value) in [(0x2000, 0x68), (0x6000, 0x30), (0x4000, 0x70), (0, 0x40)] {
        cart.write(address, value, 0);
    }
    cart.write(0x2000, 5, 0);
    let state = board(cart).save_state();
    let mut other = board(load(&rom));
    other.load_state(&state).unwrap();
    let cart = &mut other.hw.cartridge;
    assert_eq!(pair(cart), (8, 13));
    cart.write(0x2000, 0x1F, 0);
    assert_eq!(pair(cart), (8, 15)); // the mask still holds
}

// -- of the reference's tests/test_edges.py -------------------------------------------

#[test]
fn huc3_has_one_bit_at_07_when_it_is_written_alone() {
    let mut cart = huc3();
    for value in 0..16 {
        put(&mut cart, 0x07, &[value]);
        assert_eq!(get(&mut cart, 0x07, 1), [value & 1]);
    }
}

/// HuC3.md: there is no register from $6000 on.
#[test]
fn huc3_leaves_6000_and_the_clocks_neighbour_alone() {
    let mut cart = huc3();
    cart.write(0x4000, 2, 0);
    for address in [0x6000, 0x7FFF] {
        cart.write(address, 1, 0);
        assert_eq!(h3(&mut cart).ramb, 2);
    }
    h3(&mut cart).memory[0x16] = 5;
    set_clock(&mut cart, 77, 5);
    assert_eq!(h3(&mut cart).memory[0x16], 5);
}

/// rtc3test's "Invalid rollovers": also when the clock is read hours later.
#[test]
fn mbc3_a_field_out_of_range_wraps_without_a_carry() {
    for (register, value, wait) in [(8, 61, 3), (9, 62, 120), (10, 30, 7200)] {
        for more in [0, 7200, 40_000] {
            let mut cart = mbc3(Clock::Board);
            cart.write(0x0000, 0x0A, 0);
            cart.write(0x4000, register, 0);
            cart.write(0xA000, value, 0);
            let t = (wait + more) * CLOCK_SECOND;
            let shown = [8, 9, 10, 11].map(|register| read_clock(&mut cart, register, t) as u64);
            assert_eq!(shown, [more % 60, more / 60 % 60, more / 3600, 0]);
        }
    }
}

#[test]
fn mbc3_a_halted_clock_goes_on_within_its_second() {
    let mut cart = mbc3(Clock::Board);
    cart.write(0x0000, 0x0A, 0);
    let quarter = CLOCK_SECOND / 4;
    for (at, control) in [(9, 0x40), (29, 0x00)] {
        read_clock(&mut cart, 0x0C, at * quarter);
        cart.write(0xA000, control, at * quarter);
    }
    let shown = [29, 31, 32, 35, 36].map(|at| read_clock(&mut cart, 8, at * quarter));
    assert_eq!(shown, [2, 2, 3, 3, 4]);
}

/// As the clock does.
#[test]
fn huc3_an_event_moves_by_an_odd_minute_too() {
    let mut cart = huc3();
    put(&mut cart, 0x58, &nybbles(5, 0));
    set_clock(&mut cart, 1, 0);
    assert_eq!(get(&mut cart, 0x58, 6), nybbles(6, 0));
}

/// MBC3.md: $00-$03 and $08-$0C are all there is.
#[test]
fn mbc3_a_hole_takes_no_write() {
    let mut cart = mbc3(Clock::Board);
    cart.write(0x0000, 0x0A, 0);
    for select in [4, 5, 6, 7, 13, 14, 15] {
        cart.write(0x4000, select, 0);
        cart.write(0xA000, 0xFF, 0);
    }
    let shown = [8, 9, 10, 11, 12].map(|at| read_clock(&mut cart, at, CLOCK_SECOND));
    assert_eq!(shown, [1, 0, 0, 0, 0]);
    assert!(cart.ram.iter().all(|&byte| byte != 0xFF));
}
