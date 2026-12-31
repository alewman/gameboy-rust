// SPDX-License-Identifier: MIT
//! Bandai's TAMA5 cartridge, on images made here: gameboy-python's `tests/test_tama5.py`, its 33
//! tests under the same names.
//!
//! The answers come from other people's readings of real cartridges (`cartridge/tama5.rs` names
//! them), not from a test program: these tests hold the code to them and show nothing about the
//! hardware by themselves. A test named `assumed` holds a choice of this board that no source
//! gives. `scripts/seeded_faults.py` judges the `chip:` faults with this file.

use gameboy_rust::cartridge::tama5::{Clock, TAMA5_TAG, TAMA5_TRAILER};
use gameboy_rust::cartridge::{Mapper, Tama5};
use gameboy_rust::{load_cartridge, Cartridge, Clock as Time, GameBoy, DMG_B};

const LOGO: [u8; 16] = [
    0xCE, 0xED, 0x66, 0x66, 0xCC, 0x0D, 0x00, 0x0B, 0x03, 0x73, 0x00, 0x83, 0x00, 0x0C, 0x00, 0x0D,
];
const SECOND: u64 = 4_194_304;
const MINUTE: u64 = 60 * SECOND;

/// One test a parameter set, as pytest counts them.
macro_rules! cases {
    ($body:ident: $($name:ident($($arg:expr),*)),+ $(,)?) => {
        $(#[test] fn $name() { $body($($arg),*) })+
    };
}

fn image() -> Vec<u8> {
    let mut rom = vec![0u8; 0x80000];
    for bank in 0..32 {
        rom[bank * 0x4000] = bank as u8;
    }
    rom[0x104..0x114].copy_from_slice(&LOGO);
    rom[0x147] = 0xFD;
    let mut sum: i32 = -0x19;
    for &b in &rom[0x134..0x14D] {
        sum -= b as i32;
    }
    rom[0x14D] = (sum & 0xFF) as u8;
    rom
}

fn locked() -> Cartridge {
    let cart = load_cartridge(&image(), Time::Board).unwrap();
    assert!(matches!(cart.mapper, Mapper::Tama5(_)));
    cart
}

fn tama5() -> Cartridge {
    let mut cart = locked();
    cart.write(0xA001, 0x0A, 0);
    cart
}

fn t5(cart: &mut Cartridge) -> &mut Tama5 {
    match &mut cart.mapper {
        Mapper::Tama5(m) => m,
        _ => panic!("not a TAMA5"),
    }
}

fn clock(cart: &Cartridge) -> Clock {
    match &cart.mapper {
        Mapper::Tama5(m) => m.clock.clone(),
        _ => panic!("not a TAMA5"),
    }
}

fn board(cart: Cartridge) -> GameBoy {
    GameBoy::new(cart, DMG_B, None).unwrap()
}

fn put(cart: &mut Cartridge, register: u8, value: u8, t: Option<u64>) {
    let t = t.unwrap_or_else(|| clock(cart).now);
    cart.write(0xA001, register, t);
    cart.write(0xA000, value, t);
}

/// A command as the readings give it; returns the byte that comes out.
fn run(cart: &mut Cartridge, command: u8, data: Option<u8>, t: Option<u64>) -> u8 {
    let t = t.unwrap_or_else(|| clock(cart).now);
    if let Some(d) = data {
        put(cart, 4, d & 0x0F, Some(t));
        put(cart, 5, d >> 4, Some(t));
    }
    put(cart, 6, command >> 4, Some(t));
    put(cart, 7, command & 0x0F, Some(t));
    let mut out = 0u8;
    for register in [0xDu8, 0xC] {
        cart.write(0xA001, register, 0);
        let nybble = cart.read(0xA000, 0).unwrap();
        assert_eq!(nybble & 0xF0, 0xF0);
        out = out << 4 | nybble & 0x0F;
    }
    out
}

fn rtc_put(cart: &mut Cartridge, page: u8, register: u8, value: u8) {
    run(cart, 0x80 | page << 1, Some((value << 4) | register), None);
}

fn rtc_get(cart: &mut Cartridge, page: u8, register: u8, t: Option<u64>) -> u8 {
    run(cart, 0x81 | page << 1, Some(register), t)
}

/// `digits`: year, month, day, day of the week, hours, minutes, seconds, high first.
fn set_time(cart: &mut Cartridge, digits: &str) {
    let digits: String = digits.chars().filter(|c| *c != ' ').collect();
    for (register, ch) in digits.chars().rev().enumerate() {
        rtc_put(cart, 0, register as u8, ch.to_digit(16).unwrap() as u8);
    }
}

fn time(cart: &mut Cartridge, t: u64) -> String {
    let mut d = String::new();
    for r in (0..13u8).rev() {
        d.push_str(&format!("{:X}", rtc_get(cart, 0, r, Some(t))));
    }
    format!(
        "{} {} {} {} {} {} {}",
        &d[0..2],
        &d[2..4],
        &d[4..6],
        &d[6..7],
        &d[7..9],
        &d[9..11],
        &d[11..]
    )
}

// -- the connector -------------------------------------------------------------------

#[test]
fn nothing_answers_before_register_a_is_chosen() {
    let mut cart = locked();
    put(&mut cart, 0, 5, Some(0));
    assert_eq!(cart.read(0xA000, 0), Some(0xF0));
    assert_eq!(cart.read(0xA001, 0), Some(0xF0));
    assert_eq!(cart.read(0x4000, 0), Some(0));
    cart.write(0xA001, 0x0A, 0);
    assert_eq!(cart.read(0xA000, 0), Some(0xF1));
    cart.write(0xA001, 0xFA, 0); // only the low nybble is the register
    assert_eq!(cart.read(0xA000, 0), Some(0xF1));
}

#[test]
fn rom_banks() {
    let mut cart = tama5();
    assert_eq!(cart.read(0x4000, 0), Some(0)); // assumed
    for bank in 0..32u8 {
        put(&mut cart, 0, 0xF0 | bank & 0x0F, None);
        put(&mut cart, 1, 0xFE | bank >> 4, None);
        assert_eq!(
            (cart.read(0x0000, 0), cart.read(0x4000, 0)),
            (Some(0), Some(bank))
        );
    }
    cart.write(0x2000, 3, 0); // nothing is there
    assert_eq!(cart.read(0x4000, 0), Some(31));
    assert_eq!(cart.read(0xC000, 0), None);
}

#[test]
fn ram_bytes() {
    let mut cart = tama5();
    for i in 0..32u8 {
        run(&mut cart, i, Some(0xE0 - i), None);
    }
    assert_eq!(cart.ram, (0..32u8).map(|i| 0xE0 - i).collect::<Vec<u8>>());
    let got: Vec<u8> = (0..32u8)
        .map(|i| run(&mut cart, 0x20 + i, None, None))
        .collect();
    assert_eq!(got, (0..32u8).map(|i| 0xE0 - i).collect::<Vec<u8>>());
}

#[test]
fn only_a_write_to_register_7_runs_a_command() {
    let mut cart = tama5();
    run(&mut cart, 0x13, Some(0x55), None);
    put(&mut cart, 4, 1, None);
    put(&mut cart, 6, 0, None);
    assert_eq!(cart.ram[3], 0);
    assert_eq!(cart.ram[0x13], 0x55);
    put(&mut cart, 7, 3, None);
    assert_eq!(cart.ram[3], 0x51);
}

#[test]
fn commands_70_to_7f_come_back() {
    let mut cart = tama5();
    let a = run(&mut cart, 0x70, None, None);
    let b = run(&mut cart, 0x7A, None, None);
    assert_eq!([a, b], [0x70, 0x7A]);
}

// -- the clock -----------------------------------------------------------------------

#[test]
fn only_the_wired_bits_are_kept() {
    let mut cart = tama5();
    run(&mut cart, 0x40, None, None);
    let mut got = Vec::new();
    for page in 0..4u8 {
        for register in 0..16u8 {
            rtc_put(&mut cart, page, register, 0xF);
        }
        let row: Vec<u8> = (0..16u8)
            .map(|register| rtc_get(&mut cart, page, register, None))
            .collect();
        got.push(row);
    }
    assert_eq!(
        got[0],
        [15, 7, 15, 7, 15, 3, 7, 15, 3, 15, 1, 15, 15, 0, 0, 0]
    );
    assert_eq!(got[1], [0, 0, 15, 7, 15, 3, 7, 15, 3, 0, 1, 3, 0, 0, 0, 0]);
    let mut want = vec![15u8; 13];
    want.extend_from_slice(&[0, 0, 0]);
    assert_eq!(got[2], want);
    assert_eq!(got[3], want);
    assert!(!t5(&mut cart).clock.counting); // $D, the page register, takes no direct write
}

fn the_time_goes_on(leap: u8, before: &str, after: &str) {
    let mut cart = tama5();
    rtc_put(&mut cart, 1, 0xB, leap);
    set_time(&mut cart, before);
    assert_eq!(time(&mut cart, SECOND - 1), before);
    assert_eq!(time(&mut cart, SECOND), after);
    let rolled = if &before[3..8] == "12 31" { 1 } else { 0 };
    assert_eq!(rtc_get(&mut cart, 1, 0xB, None), (leap + rolled) % 4);
}
cases!(the_time_goes_on:
    the_time_goes_on_0(1, "97 01 31 6 23 59 59", "97 02 01 0 00 00 00"),
    the_time_goes_on_1(1, "97 02 28 0 23 59 59", "97 03 01 1 00 00 00"),
    the_time_goes_on_2(0, "96 02 28 0 23 59 59", "96 02 29 1 00 00 00"),
    the_time_goes_on_3(0, "96 02 29 0 23 59 59", "96 03 01 1 00 00 00"),
    the_time_goes_on_4(1, "97 04 30 0 09 59 59", "97 04 30 0 10 00 00"),
    the_time_goes_on_5(1, "97 04 30 0 23 59 59", "97 05 01 1 00 00 00"),
    the_time_goes_on_6(1, "97 11 30 0 23 59 59", "97 12 01 1 00 00 00"),
    the_time_goes_on_7(1, "99 12 31 5 23 59 59", "00 01 01 6 00 00 00"),
    the_time_goes_on_8(1, "F9 12 31 5 23 59 59", "20 01 01 6 00 00 00"),
    the_time_goes_on_9(1, "97 04 30 0 19 09 08", "97 04 30 0 19 09 09"),
    the_time_goes_on_10(1, "97 02 27 0 23 59 59", "97 02 28 1 00 00 00"),
);

/// endrift's readings of a cartridge, 2022.
fn minutes_that_no_clock_shows(before: &str, after: &str) {
    let mut cart = tama5();
    set_time(&mut cart, &format!("97 04 10 0 00 {before} 59"));
    let hour = if before == "59" || before == "79" {
        "01"
    } else {
        "00"
    };
    assert_eq!(
        time(&mut cart, SECOND),
        format!("97 04 10 0 {hour} {after} 00")
    );
}
cases!(minutes_that_no_clock_shows:
    minutes_that_no_clock_shows_0("09", "10"),
    minutes_that_no_clock_shows_1("0A", "0B"),
    minutes_that_no_clock_shows_2("0B", "16"),
    minutes_that_no_clock_shows_3("0C", "0D"),
    minutes_that_no_clock_shows_4("0D", "14"),
    minutes_that_no_clock_shows_5("0E", "0F"),
    minutes_that_no_clock_shows_6("0F", "12"),
    minutes_that_no_clock_shows_7("59", "00"),
    minutes_that_no_clock_shows_8("69", "70"),
    minutes_that_no_clock_shows_9("79", "20"),
);

#[test]
fn twelve_hour_mode() {
    let mut cart = tama5();
    rtc_put(&mut cart, 1, 0xA, 0);
    set_time(&mut cart, "97 04 10 0 31 59 59"); // 11 PM: tens digit 0b11
    assert_eq!(run(&mut cart, 0x47, None, None), 0x23);
    assert_eq!(time(&mut cart, SECOND), "97 04 11 1 12 00 00");
    set_time(&mut cart, "97 04 10 0 11 59 59");
    assert_eq!(time(&mut cart, 2 * SECOND), "97 04 10 0 32 00 00"); // 12 PM
    assert_eq!(run(&mut cart, 0x47, None, None), 0x12);
    run(&mut cart, 0x45, Some(0x21), None); // assumed: this command takes 0-23 in either mode
    assert_eq!(time(&mut cart, 2 * SECOND), "97 04 10 0 29 00 00");
    assert_eq!(run(&mut cart, 0x47, None, None), 0x21);
}

#[test]
fn the_processors_own_commands() {
    let mut cart = tama5();
    run(&mut cart, 0x44, Some(0x37), None);
    run(&mut cart, 0x45, Some(0x21), None);
    assert_eq!(
        (
            run(&mut cart, 0x46, None, None),
            run(&mut cart, 0x47, None, None)
        ),
        (0x37, 0x21)
    );
    assert_eq!(time(&mut cart, 5 * SECOND), "00 01 01 0 21 37 05");
    run(&mut cart, 0x41, None, None); // seconds to 0
    assert_eq!(time(&mut cart, 6 * SECOND - 1), "00 01 01 0 21 37 00");
    run(&mut cart, 0x40, None, None);
    assert_eq!(time(&mut cart, 60 * SECOND), "00 01 01 0 21 37 00");
    run(&mut cart, 0x41, None, None);
    assert_eq!(time(&mut cart, 61 * SECOND), "00 01 01 0 21 37 01");
    run(&mut cart, 0x51, None, None);
    assert!(t5(&mut cart).clock.alarm_on);
    run(&mut cart, 0x50, None, None);
    assert!(!t5(&mut cart).clock.alarm_on);
    run(&mut cart, 0x20, Some(0), None);
    let out = run(&mut cart, 0x43, Some(0x99), None);
    assert_eq!(out, 0); // assumed: the answer stays as it was
    assert_eq!(run(&mut cart, 0x4F, None, None), 0);
}

/// Rust-only (a seeded fault the reference's test let through): $41 also clears the part of a
/// second (HYPOTHESIS in `tama5.rs`).
#[test]
fn a_restart_clears_the_part_of_a_second() {
    let mut cart = tama5();
    set_time(&mut cart, "00 01 01 0 00 00 00");
    cart.tick_to(5 * SECOND + SECOND / 2); // half a second into a second
    run(&mut cart, 0x41, None, None);
    assert_eq!(time(&mut cart, 6 * SECOND), "00 01 01 0 00 00 00");
}

// -- persistence ---------------------------------------------------------------------

fn used() -> Cartridge {
    let mut cart = tama5();
    put(&mut cart, 0, 9, None);
    run(&mut cart, 0x1F, Some(0xAB), None);
    set_time(&mut cart, "97 04 10 3 21 37 58");
    rtc_put(&mut cart, 2, 12, 7);
    run(&mut cart, 0x51, None, None);
    run(&mut cart, 0x3F, None, None);
    cart.tick_to(SECOND + 5);
    cart
}

#[test]
fn a_state_goes_on_where_it_was() {
    let a = board(used());
    let state = a.save_state();
    let mut other = board(locked());
    other.load_state(&state).unwrap();
    assert_eq!(other.save_state(), state);
    assert_eq!(clock(&other.hw.cartridge), clock(&a.hw.cartridge));
    assert_eq!(
        (
            other.hw.cartridge.read(0x4000, 0),
            other.hw.cartridge.read(0xA000, 0)
        ),
        (Some(9), Some(0xFB))
    );
    assert_eq!(
        time(&mut other.hw.cartridge, 2 * SECOND),
        "97 04 10 3 21 38 00"
    );
    assert!(other.load_state(&state[..state.len() - 1]).is_err());
}

#[test]
fn a_save_survives_a_restart() {
    let mut cart = used();
    let data = cart.save_ram(clock(&cart).now).unwrap();
    assert!(cart.header.has_battery);
    assert_eq!(data.len(), 32 + TAMA5_TRAILER);
    let mut after = tama5();
    assert!(after.load_ram(&data, 0));
    assert_eq!(run(&mut after, 0x3F, None, None), 0xAB);
    assert_eq!(rtc_get(&mut after, 2, 12, None), 7);
    assert!(t5(&mut after).clock.alarm_on);
    assert_eq!(time(&mut after, SECOND - 6), "97 04 10 3 21 37 59"); // the part of a second is kept
    assert_eq!(time(&mut after, SECOND - 5), "97 04 10 3 21 38 00");
    let mut after = tama5();
    let mut other = vec![0u8; 32];
    other.extend_from_slice(&[b'x'; TAMA5_TRAILER]);
    assert!(!after.load_ram(&other, 0)); // somebody else's trailer
    assert!(!after.load_ram(&data[..data.len() - 1], 0)); // cut short
    assert!(after.load_ram(&data[..32], 0));
    assert!(!after.load_ram(&data[..31], 0));
    assert_eq!(time(&mut after, 0), "00 01 01 0 00 00 00");
    run(&mut cart, 0x40, None, None);
    let now = clock(&cart).now;
    assert!(after.load_ram(&cart.save_ram(now).unwrap(), 0));
    assert!(!t5(&mut after).clock.counting);
}

#[test]
fn the_clock_goes_on_after_a_power_cycle() {
    let mut cart = used();
    cart.tick_to(SECOND - 5); // a new board counts from 0
    assert_eq!(time(&mut cart, SECOND - 5), "97 04 10 3 21 38 00");
}

/// The host brings the clock up to the old board's time first; without that the time since the
/// last command is lost, a limit docs/cartridge.md states.
#[test]
fn moved_to_a_second_board() {
    for (told, after) in [(true, "05"), (false, "02")] {
        let mut cart = tama5();
        set_time(&mut cart, "97 04 10 3 21 37 00");
        let old_t = 3 * SECOND; // three seconds in which the game gives no command
        if told {
            cart.tick_to(old_t);
        }
        let mut gb = board(cart);
        assert!(gb.hw.t < SECOND);
        assert_eq!(
            time(&mut gb.hw.cartridge, 2 * SECOND),
            format!("97 04 10 3 21 37 {after}")
        );
    }
}

/// The reference copies its board; here the copy is a new console loaded from the state.
#[test]
fn a_copy_of_the_board_carries_the_chip() {
    let gb = board(used());
    let state = gb.save_state();
    let mut twin = board(locked());
    twin.load_state(&state).unwrap();
    assert_eq!(twin.save_state(), state);
    twin.hw.cartridge.tick_to(MINUTE);
    assert_ne!(twin.save_state(), state);
    assert_eq!(state, board(used()).save_state());
}

/// Every field away from its power-on value (the clock is counting at power-on: stopped here).
fn every_field_cart() -> Cartridge {
    let mut cart = used();
    run(&mut cart, 0x40, None, None);
    cart
}

/// The reference's chips carry their own `save_state`; here the board's state holds the chip.
#[test]
fn a_state_carries_every_field() {
    let busy = every_field_cart();
    let fresh = locked();
    assert_ne!(format!("{:?}", busy.mapper), format!("{:?}", fresh.mapper));
    let wanted = format!("{:?}", busy.mapper);
    let wanted_ram = busy.ram.clone();
    let state = board(busy).save_state();
    let mut other = board(fresh);
    other.load_state(&state).unwrap();
    assert_eq!(format!("{:?}", other.hw.cartridge.mapper), wanted);
    assert_eq!(other.hw.cartridge.ram, wanted_ram);
    let st = other.save_state();
    assert!(other.load_state(&st[..st.len() - 1]).is_err());
    // the clock counting (true at power-on, false in the stopped cart above) is carried too
    let running = used();
    let wanted = format!("{:?}", running.mapper);
    let state = board(running).save_state();
    let mut twin = board(locked());
    twin.load_state(&state).unwrap();
    assert_eq!(format!("{:?}", twin.hw.cartridge.mapper), wanted);
}

/// Rust-only, for the load rules the reference's tests do not reach: a saved clock is masked by
/// WIRED as a written one is, its two switches each their bit, and its phase wraps in a second.
#[test]
fn a_saved_clock_is_masked_and_its_bytes_are_where_the_layout_says() {
    for (switches, counting, alarm_on) in [(0b01u8, true, false), (0b10, false, true)] {
        let mut cart = tama5();
        let mut trailer = TAMA5_TAG.to_vec();
        trailer.push(switches);
        let mut pages = vec![0xFFu8; 4 * 13];
        pages[13 + 0xA] = 0xFE; // WIRED[1][$A] is bit 0: 0xFE & 1 = 0
        trailer.extend_from_slice(&pages);
        trailer.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        let mut data = vec![0u8; 32];
        data.extend_from_slice(&trailer);
        assert!(cart.load_ram(&data, 0));
        let c = clock(&cart);
        assert_eq!(c.counting, counting);
        assert_eq!(c.alarm_on, alarm_on);
        assert_eq!(c.read(0, 0), 15);
        assert_eq!(c.read(1, 0xA), 0);
        assert_eq!(c.phase, 4_194_304 - 1); // 0xFFFFFFFF % SECOND_T
    }
}

// -- of the reference's tests/test_edges.py -------------------------------------------

/// No document: the readings behind the class name none of them.
#[test]
fn a_command_from_c0_on_does_nothing() {
    let mut cart = tama5();
    rtc_put(&mut cart, 0, 2, 5);
    let before = cart.ram.clone();
    for command in 0xC0..=0xFF {
        run(&mut cart, command, Some(0x32), None);
        assert_eq!((rtc_get(&mut cart, 0, 2, None), &cart.ram), (5, &before));
    }
}

#[test]
fn its_minutes_and_its_place_on_the_connector() {
    let mut cart = tama5();
    for minute in 0..59 {
        set_time(&mut cart, &format!("97 04 10 0 00 {minute:02} 59"));
        let after = format!("97 04 10 0 00 {:02} 00", minute + 1);
        assert_eq!(time(&mut cart, (minute + 1) * SECOND), after);
    }
    cart.write(0xA001, 7, 0); // the register that runs a command
    let state = |cart: &mut Cartridge| (t5(cart).register, t5(cart).command);
    let before = state(&mut cart);
    for address in [0x9FFE, 0x9FFF, 0xC000, 0xC001] {
        cart.write(address, !before.1 & 0x0F, 0);
        assert_eq!(state(&mut cart), before);
    }
}

/// No document: a program can write such a month.
#[test]
fn a_month_that_no_calendar_shows_has_31_days() {
    for month in ["00", "13", "19"] {
        let mut cart = tama5();
        set_time(&mut cart, &format!("97 {month} 30 0 23 59 59"));
        let after = format!("97 {month} 31 1 00 00 00");
        assert_eq!(time(&mut cart, SECOND), after);
        assert_eq!(time(&mut cart, 86_401 * SECOND)[6..8], *"01");
    }
}
