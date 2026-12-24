// SPDX-License-Identifier: MIT
//! The Game Boy Camera's cartridge, on images and light made here: gameboy-python's
//! `tests/test_camera.py` at `561297f`, its 149 tests under the same names, and the state
//! tests of this board's own.
//!
//! The answers come from documents (`cartridge/camera.rs` names them), not from a test program
//! and not from a cartridge: these tests hold the code to them and show nothing about the
//! hardware by themselves. A test named `assumed` holds a choice of this board that no source
//! gives, or one fitted to what the game does. The expected numbers are worked out here from the
//! documents' own figures (volts, decibels, clocks), not taken from the code.
//! `scripts/seeded_faults.py` judges the `camera:` faults with this file.

use std::collections::BTreeSet;

use gameboy_rust::cartridge::camera::built_in_picture;
use gameboy_rust::cartridge::{Mapper, PocketCamera};
use gameboy_rust::{load_cartridge, Cartridge, Clock, GameBoy, CGB, DMG_B};

const LOGO: [u8; 16] = [
    0xCE, 0xED, 0x66, 0x66, 0xCC, 0x0D, 0x00, 0x0B, 0x03, 0x73, 0x00, 0x83, 0x00, 0x0C, 0x00, 0x0D,
];

const M: u64 = 4; // T-cycles in an M-cycle, one cycle of PHI at normal speed
/// M-cycles of a capture without its exposure: one clock of reset, eight registers of 11 bits, one
/// of START, then 128 x 128 pixels (data sheet p. 16-17), two M-cycles a clock (Pan Docs)
const FIXED: u64 = 2 * (1 + 8 * 11 + 1 + 128 * 128);

const PIXELS: usize = 128 * 128;
const A000: usize = 0;
const GAIN: usize = 1;
const EXPOSURE_HIGH: usize = 2;
const EXPOSURE_LOW: usize = 3;
const LEVEL: usize = 4;
const OFFSET: usize = 5;
const HORIZONTAL: u8 = 0x20;
const VERTICAL: u8 = 0x40;
const BOTH: u8 = 0x60; // VH, in A001
const N: u8 = 0x80;
const EXTRACT: u8 = 0x80;
const INVERT: u8 = 0x08; // E3 and I, in A004
const POSITIVE: u8 = 0b011; // to A000: start, with the positive picture's 1-D filter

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
    rom[0x147] = 0xFC;
    rom[0x149] = 0x04;
    let mut sum: i32 = -0x19;
    for &b in &rom[0x134..0x14D] {
        sum -= b as i32;
    }
    rom[0x14D] = (sum & 0xFF) as u8;
    rom
}

fn camera() -> Cartridge {
    let cart = load_cartridge(&image(64), Clock::Board).unwrap();
    assert!(matches!(cart.mapper, Mapper::Camera(_)));
    cart
}

fn cam(cart: &mut Cartridge) -> &mut PocketCamera {
    match &mut cart.mapper {
        Mapper::Camera(c) => c,
        _ => panic!("not a camera"),
    }
}

fn cam_ref(cart: &Cartridge) -> &PocketCamera {
    match &cart.mapper {
        Mapper::Camera(c) => c,
        _ => panic!("not a camera"),
    }
}

fn set_light(cart: &mut Cartridge, values: &[u8]) {
    cam(cart).set_light(values).unwrap();
}

fn poke(cart: &mut Cartridge, register: usize, values: &[u8], t: u64) {
    cart.write(0x4000, 0x10, t);
    for (i, &value) in values.iter().enumerate() {
        cart.write((0xA000 + register + i) as u16, value, t);
    }
}

fn peek(cart: &mut Cartridge, bank: u8, address: usize, t: u64) -> u8 {
    cart.write(0x4000, bank, t);
    cart.read(address as u16, t).unwrap()
}

fn busy(cart: &mut Cartridge, t: u64) -> u8 {
    peek(cart, 0x10, 0xA000, t) & 1
}

#[derive(Clone)]
struct Settings {
    gain: u8,
    steps: u16,
    level: u8,
    offset: u8,
    matrix: Vec<u8>,
    t: u64,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            gain: 0,
            steps: 0x800,
            level: 0,
            offset: 0x20,
            matrix: vec![0x40, 0x80, 0xC0],
            t: 0,
        }
    }
}

/// Vref 0 V and an offset of +0 V unless told otherwise; the same three limits in all 16
/// places when `matrix` has three.
fn setup(cart: &mut Cartridge, s: &Settings) {
    let limits: Vec<u8> = s.matrix.iter().cycle().take(48).copied().collect();
    let mut values = vec![
        s.gain,
        (s.steps >> 8) as u8,
        (s.steps & 0xFF) as u8,
        s.level,
        s.offset,
    ];
    values.extend_from_slice(&limits);
    poke(cart, GAIN, &values, s.t);
}

fn length(steps: u16) -> u64 {
    (FIXED + 16 * steps as u64) * M
}

/// One whole capture; returns the time it is over.
fn shoot(cart: &mut Cartridge, trigger: u8, t: u64, steps: u16) -> u64 {
    poke(cart, A000, &[trigger], t);
    let end = t + length(steps);
    cart.tick_to(end);
    assert_eq!(busy(cart, end), 0);
    end
}

/// The picture in RAM bank 0 by sensor row, unpacked as the Game Boy's tiles, 16 across.
fn shades_rows(cart: &mut Cartridge, rows: std::ops::Range<usize>, t: u64) -> Vec<Vec<u8>> {
    cart.write(0x4000, 0, t);
    let ram: Vec<u8> = (0..0x1000u16)
        .map(|i| cart.read(0xA000 + i, t).unwrap())
        .collect();
    let mut out = Vec::new();
    for y in rows {
        let mut line = Vec::with_capacity(128);
        for x in 0..128 {
            let at = (y / 8 * 16 + x / 8) * 16 + y % 8 * 2;
            let bit = 7 - x % 8;
            line.push((ram[at] >> bit & 1) | (ram[at + 1] >> bit & 1) << 1);
        }
        out.push(line);
    }
    out
}

fn shades(cart: &mut Cartridge) -> Vec<Vec<u8>> {
    shades_rows(cart, 8..120, 1 << 40)
}

/// The shades of an evenly lit picture.
fn flat(cart: &mut Cartridge, light: u8, s: &Settings) -> BTreeSet<u8> {
    set_light(cart, &vec![light; PIXELS]);
    setup(cart, s);
    shoot(cart, POSITIVE, 0, s.steps);
    shades(cart).into_iter().flatten().collect()
}

/// The controller's 8-bit reading of one pixel, found by halving with the matrix: a limit
/// above it darkens the pixel.
#[allow(clippy::too_many_arguments)]
fn level(
    cart: &mut Cartridge,
    light: u8,
    trigger: u8,
    at: (usize, usize),
    scene: Option<&[u8]>,
    s: &Settings,
) -> u8 {
    match scene {
        Some(scene) => set_light(cart, scene),
        None => set_light(cart, &vec![light; PIXELS]),
    }
    let (mut low, mut high) = (0u16, 256u16);
    while high - low > 1 {
        let middle = ((low + high) / 2) as u8;
        let mut s2 = s.clone();
        s2.matrix = vec![middle, middle, middle];
        setup(cart, &s2);
        shoot(cart, trigger, 0, s2.steps);
        if shades_rows(cart, at.1..at.1 + 1, 1 << 40)[0][at.0] != 0 {
            high = middle as u16;
        } else {
            low = middle as u16;
        }
    }
    low as u8
}

/// assumed: the volts that read as 256 (FITTED), and the volts one unit of light gives a pixel in
/// one step of exposure, so that full light fills the output's 2 V at 14 dB in $0800 steps
const FULL_SCALE_V: f64 = 3.15;

fn unit() -> f64 {
    2.0 / (255.0 * 0x800 as f64 * 10f64.powf(14.0 / 20.0))
}

fn reading(volts: f64) -> f64 {
    (volts / FULL_SCALE_V * 256.0).clamp(0.0, 255.0)
}

fn near(got: u8, volts: f64) -> bool {
    ((got as f64) - (reading(volts) - 0.5)).abs() <= 1.5
}

// -- banks ---------------------------------------------------------------------------

#[test]
fn rom_banks() {
    let mut cart = camera();
    assert_eq!(cart.read(0x4000, 0), Some(1));
    for bank in 0..64u16 {
        cart.write(0x2000 + bank * 0x40, bank as u8, 0);
        assert_eq!(
            (cart.read(0x0000, 0), cart.read(0x4000, 0)),
            (Some(0), Some(bank as u8))
        );
    }
    cart.write(0x3FFF, 0xC5, 0); // assumed: the top two bits are not there
    assert_eq!(cart.read(0x4000, 0), Some(5));
    cart.write(0x6000, 9, 0);
    assert_eq!(cart.read(0x4000, 0), Some(5));
    assert_eq!(cart.read(0xC000, 0), None);
}

#[test]
fn ram_banks() {
    let mut cart = camera();
    assert_eq!(cart.save_ram(0).unwrap().len(), 0x20000);
    cart.write(0x1FFF, 0x0A, 0);
    for bank in 0..16u8 {
        cart.write(0x5FFF, bank, 0);
        cart.write(0xA000, 0x30 + bank, 0);
        cart.write(0xBFFF, 0x50 + bank, 0);
    }
    for bank in 0..16u8 {
        assert_eq!(
            (
                peek(&mut cart, bank, 0xA000, 0),
                peek(&mut cart, bank, 0xBFFF, 0)
            ),
            (0x30 + bank, 0x50 + bank)
        );
        assert_eq!(
            cart.save_ram(0).unwrap()[bank as usize * 0x2000],
            0x30 + bank
        );
    }
}

#[test]
fn ram_is_locked_for_writing_only() {
    let mut cart = camera();
    cart.write(0xA123, 1, 0);
    assert_eq!(cart.read(0xA123, 0), Some(0)); // locked at power-on, and bank 0
    cart.write(0x0000, 0x0A, 0);
    cart.write(0xA123, 2, 0);
    cart.write(0x0000, 0x00, 0);
    cart.write(0xA123, 3, 0);
    assert_eq!(cart.read(0xA123, 0), Some(2)); // reading needs no key
    cart.write(0x0000, 0x0B, 0); // assumed: only $0A opens it
    cart.write(0xA123, 4, 0);
    assert_eq!(cart.read(0xA123, 0), Some(2));
}

#[test]
fn assumed_only_0a_opens_the_ram() {
    // Not even another value whose low four bits are $A; and any of them shuts it again.
    let mut cart = camera();
    for value in 0..=255u8 {
        cart.write(0x0000, 0x0A, 0);
        cart.write(0xA000, 1, 0);
        cart.write(0x0000, value, 0);
        cart.write(0xA000, 2, 0);
        assert_eq!(
            cart.read(0xA000, 0),
            Some(if value == 0x0A { 2 } else { 1 }),
            "{value:#x}"
        );
    }
}

// -- registers -----------------------------------------------------------------------

fn register_reads(cart: &mut Cartridge) -> BTreeSet<u8> {
    (0..0x2000u16)
        .map(|i| cart.read(0xA000 + i, 0).unwrap())
        .collect()
}

#[test]
fn only_a000_reads_back_and_only_its_low_three_bits() {
    let mut cart = camera();
    cart.write(0x4000, 0x10, 0);
    assert_eq!(register_reads(&mut cart), BTreeSet::from([0]));
    for i in 1..0x80u16 {
        cart.write(0xA000 + i, 0xFF, 0);
    }
    assert_eq!(register_reads(&mut cart), BTreeSet::from([0]));
    cart.write(0xA000, 0xFE, 0);
    assert_eq!(cart.read(0xA000, 0), Some(0x06));
    cart.write(0xA000, 0xFF, 0);
    assert_eq!(cart.read(0xA000, 0), Some(0x07));
    assert_eq!(cart.ram, vec![0u8; 0x20000]);
}

#[test]
fn bit_4_selects_the_registers_whatever_the_others_are() {
    let mut cart = camera();
    poke(&mut cart, A000, &[0x04], 0);
    for bank in 0..0x100u16 {
        assert_eq!(
            peek(&mut cart, bank as u8, 0xA000, 0),
            if bank & 0x10 != 0 { 0x04 } else { 0 }
        );
    }
}

#[test]
fn the_registers_repeat_every_128_bytes_and_need_no_key() {
    let mut cart = camera();
    cart.write(0x4000, 0x10, 0);
    cart.write(0xBF80, 0x02, 0);
    let got: Vec<u8> = (0..64u16)
        .map(|i| cart.read(0xA000 + i * 0x80, 0).unwrap())
        .collect();
    assert_eq!(got, vec![0x02; 64]);
    cart.write(0xB385, 0x3F, 0); // A005: an offset of about a volt
    cart.write(0xA006, 0x01, 0);
    cart.write(0xA081, 0x00, 0);
    set_light(&mut cart, &vec![0u8; PIXELS]);
    cart.write(0xA002, 0, 0);
    shoot(&mut cart, POSITIVE, 0, 0);
    let first: BTreeSet<u8> = shades(&mut cart)[0].iter().copied().collect();
    assert_eq!(first, BTreeSet::from([0])); // a volt is above every limit but none is above 1
}

// -- a capture's time ----------------------------------------------------------------

fn a_capture_takes_the_setup_the_exposure_and_the_reading(steps: u16) {
    // A step of exposure is 16 PHI clocks (Pan Docs), the rest the data sheet's clocks.
    let mut cart = camera();
    setup(
        &mut cart,
        &Settings {
            steps,
            ..Default::default()
        },
    );
    let start = 1000u64;
    poke(&mut cart, A000, &[1], start);
    let end = start + length(steps);
    assert!(busy(&mut cart, start) != 0 && busy(&mut cart, end - 1) != 0);
    assert!(busy(&mut cart, end) == 0 && busy(&mut cart, end + 100) == 0);
}

cases!(a_capture_takes_the_setup_the_exposure_and_the_reading:
    steps_0(0),
    steps_1(1),
    steps_0x30(0x30),
    steps_0x100(0x100),
    steps_0x1234(0x1234),
    steps_0xffff(0xFFFF),
);

#[test]
fn ram_is_shut_during_a_capture() {
    let mut cart = camera();
    cart.write(0x0000, 0x0A, 0);
    cart.write(0x4000, 3, 0);
    cart.write(0xA000, 0x77, 0);
    setup(
        &mut cart,
        &Settings {
            steps: 0x10,
            ..Default::default()
        },
    );
    poke(&mut cart, A000, &[1], 0);
    let (during, after) = (length(0x10) - 1, length(0x10));
    assert_eq!(peek(&mut cart, 3, 0xA000, during), 0);
    cart.write(0xA000, 0x55, during);
    assert_eq!(busy(&mut cart, during), 1);
    assert_eq!(peek(&mut cart, 3, 0xA000, after), 0x77);
}

#[test]
fn a_write_with_bit_0_clear_stops_it_and_ram_opens() {
    let mut cart = camera();
    cart.write(0x0000, 0x0A, 0);
    cart.write(0x4000, 3, 0);
    cart.write(0xA000, 0x77, 0);
    setup(
        &mut cart,
        &Settings {
            steps: 0x10,
            ..Default::default()
        },
    );
    poke(&mut cart, A000, &[0x07], 0);
    poke(&mut cart, A000, &[0x04], 5000);
    assert_eq!(peek(&mut cart, 0x10, 0xA000, 5000), 0x04);
    assert_eq!(peek(&mut cart, 3, 0xA000, 5000), 0x77);
    cart.write(0xA000, 0x78, 5000);
    assert_eq!(peek(&mut cart, 3, 0xA000, 5000), 0x78);
}

#[test]
fn a_stopped_capture_goes_on_where_it_was() {
    // With the exposure it had, and (assumed) with the clocks it still owed.
    let mut cart = camera();
    setup(
        &mut cart,
        &Settings {
            steps: 0x100,
            ..Default::default()
        },
    );
    poke(&mut cart, A000, &[1], 0);
    let (stop, again) = (8 * 1000u64, 1_000_000u64);
    poke(&mut cart, A000, &[0], stop);
    assert_eq!(busy(&mut cart, again), 0);
    poke(&mut cart, EXPOSURE_HIGH, &[0xFF, 0xFF], again);
    poke(&mut cart, A000, &[1], again);
    let end = again + length(0x100) - stop;
    assert!(busy(&mut cart, end - 1) != 0 && busy(&mut cart, end) == 0);
    poke(&mut cart, A000, &[1], end); // that one is over: the next is new, with the new exposure
    assert!(
        busy(&mut cart, end + length(0xFFFF) - 1) != 0
            && busy(&mut cart, end + length(0xFFFF)) == 0
    );
}

#[test]
fn a_stopped_capture_goes_on_with_the_old_settings() {
    let mut cart = camera();
    set_light(&mut cart, &vec![255u8; PIXELS]);
    setup(
        &mut cart,
        &Settings {
            matrix: vec![1, 2, 3],
            ..Default::default()
        },
    );
    poke(&mut cart, A000, &[POSITIVE], 0);
    poke(&mut cart, A000, &[0], 100);
    setup(
        &mut cart,
        &Settings {
            gain: N | BOTH,
            level: EXTRACT,
            matrix: vec![0xFF, 0xFF, 0xFF],
            t: 200,
            ..Default::default()
        },
    );
    poke(&mut cart, A000, &[0b101], 800);
    cart.tick_to(10_000_000);
    let got: BTreeSet<u8> = shades(&mut cart).into_iter().flatten().collect();
    assert_eq!(got, BTreeSet::from([0]));
}

#[test]
fn settings_written_during_a_capture_wait_for_the_next() {
    let mut cart = camera();
    set_light(&mut cart, &vec![255u8; PIXELS]);
    setup(
        &mut cart,
        &Settings {
            matrix: vec![1, 2, 3],
            ..Default::default()
        },
    );
    poke(&mut cart, A000, &[POSITIVE], 0);
    setup(
        &mut cart,
        &Settings {
            steps: 0,
            matrix: vec![0xFF, 0xFF, 0xFF],
            t: 100,
            ..Default::default()
        },
    );
    assert!(busy(&mut cart, length(0x800) - 1) != 0 && busy(&mut cart, length(0x800)) == 0);
    let got: BTreeSet<u8> = shades(&mut cart).into_iter().flatten().collect();
    assert_eq!(got, BTreeSet::from([0]));
    shoot(&mut cart, POSITIVE, 10_000_000, 0);
    let got: BTreeSet<u8> = shades(&mut cart).into_iter().flatten().collect();
    assert_eq!(got, BTreeSet::from([3]));
}

#[test]
fn assumed_a_second_start_changes_nothing_but_the_two_bits() {
    let mut cart = camera();
    setup(
        &mut cart,
        &Settings {
            steps: 0x100,
            ..Default::default()
        },
    );
    poke(&mut cart, A000, &[POSITIVE], 0);
    poke(&mut cart, A000, &[0b101], 5003); // in the middle of a clock
    assert_eq!(peek(&mut cart, 0x10, 0xA000, 5003), 0b101);
    assert!(busy(&mut cart, length(0x100) - 1) != 0 && busy(&mut cart, length(0x100)) == 0);
}

#[test]
fn phi_runs_twice_as_fast_at_double_speed() {
    // The same clocks in half the time, so half the light too: Pan Docs asks for the double.
    let (mut slow, mut fast) = (camera(), camera());
    fast.set_phi(2, 0);
    for cart in [&mut slow, &mut fast] {
        set_light(cart, &vec![128u8; PIXELS]);
        setup(
            cart,
            &Settings {
                steps: 0x400,
                matrix: vec![1, 2, 3],
                ..Default::default()
            },
        );
        poke(cart, A000, &[POSITIVE], 0);
    }
    assert!(busy(&mut slow, length(0x400) - 1) != 0 && busy(&mut slow, length(0x400)) == 0);
    assert!(busy(&mut fast, length(0x400) / 2 - 1) != 0 && busy(&mut fast, length(0x400) / 2) == 0);
    let fast_level = level(
        &mut fast,
        128,
        POSITIVE,
        (64, 64),
        None,
        &Settings {
            steps: 0x800,
            ..Default::default()
        },
    );
    let slow_level = level(
        &mut slow,
        128,
        POSITIVE,
        (64, 64),
        None,
        &Settings {
            steps: 0x400,
            ..Default::default()
        },
    );
    assert_eq!(fast_level, slow_level);
    let mut later = camera(); // assumed: a change in the middle of a capture counts from there on
    setup(
        &mut later,
        &Settings {
            steps: 0x400,
            ..Default::default()
        },
    );
    poke(&mut later, A000, &[POSITIVE], 0);
    later.set_phi(2, 8000);
    let end = 8000 + (length(0x400) - 8000) / 2;
    assert!(busy(&mut later, end - 1) != 0 && busy(&mut later, end) == 0);
}

#[test]
fn the_board_tells_the_cartridge_its_speed() {
    // A Color board at double speed: LD A,1; LDH ($4D),A; STOP, on a cartridge marked for it.
    let mut rom = image(64);
    rom[0x143] = 0x80;
    rom[0x100..0x103].copy_from_slice(&[0xC3, 0x50, 0x01]);
    rom[0x150..0x158].copy_from_slice(&[0x3E, 0x01, 0xE0, 0x4D, 0x10, 0x00, 0x18, 0xFE]);
    let cart = load_cartridge(&rom, Clock::Board).unwrap();
    let mut gb = GameBoy::new(cart, CGB, None).unwrap();
    assert_eq!(cam_ref(&gb.hw.cartridge).phi_t, 4);
    gb.run_frames(3);
    assert!(gb.hw.double_speed);
    assert_eq!(cam_ref(&gb.hw.cartridge).phi_t, 2);
}

// -- where the picture goes ----------------------------------------------------------

#[test]
fn the_picture_is_112_rows_of_tiles_from_a100() {
    // Sensor rows 8 to 119, in the first RAM bank.
    let mut cart = camera();
    cart.ram.fill(0x5A);
    let got = flat(
        &mut cart,
        0,
        &Settings {
            matrix: vec![1, 1, 1],
            ..Default::default()
        },
    );
    assert_eq!(got, BTreeSet::from([3]));
    assert_eq!(&cart.ram[0x100..0xF00], &vec![0xFFu8; 0xE00][..]);
    assert!(cart.ram[0xF00..].iter().all(|&b| b == 0x5A)); // the last eight rows are dropped
}

#[test]
fn assumed_the_first_eight_rows_land_at_a000() {
    // OBSERVED: the game sets its black level by the bytes at $A002-$A008, which it never wrote.
    let mut cart = camera();
    cart.ram.fill(0x5A);
    flat(
        &mut cart,
        0,
        &Settings {
            matrix: vec![1, 1, 1],
            ..Default::default()
        },
    );
    assert_eq!(&cart.ram[..0x100], &vec![0xFFu8; 0x100][..]);
}

#[test]
fn every_pixel_has_its_place() {
    // One lit pixel at a time: x runs right from bit 7, y down, the first pixel top left.
    for (x, y) in [
        (0usize, 8usize),
        (1, 8),
        (7, 9),
        (8, 8),
        (127, 8),
        (0, 15),
        (0, 16),
        (77, 50),
        (127, 119),
    ] {
        let mut cart = camera();
        let mut light = vec![0u8; PIXELS];
        light[y * 128 + x] = 255;
        set_light(&mut cart, &light);
        setup(
            &mut cart,
            &Settings {
                matrix: vec![0x10, 0x10, 0x10],
                ..Default::default()
            },
        );
        shoot(&mut cart, POSITIVE, 0, 0x800);
        let rows = shades(&mut cart);
        let mut lit = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            for (c, &shade) in row.iter().enumerate() {
                if shade == 0 {
                    lit.push((c, r + 8));
                }
            }
        }
        assert_eq!(lit, vec![(x, y)]);
    }
}

#[test]
fn pixels_reach_ram_as_they_are_read() {
    // A capture stopped half way leaves the old picture below; then it is finished.
    let mut cart = camera();
    flat(
        &mut cart,
        0,
        &Settings {
            matrix: vec![1, 1, 1],
            ..Default::default()
        },
    );
    set_light(&mut cart, &vec![255u8; PIXELS]);
    setup(
        &mut cart,
        &Settings {
            steps: 0x800,
            matrix: vec![1, 1, 1],
            ..Default::default()
        },
    );
    let start = 10u64.pow(8);
    poke(&mut cart, A000, &[POSITIVE], start);
    let read: u64 = 50 * 128 + 13; // pixels: 50 rows and 13
    let at = start + 2 * M * (1 + 88 + 1 + 8 * 0x800 + read);
    poke(&mut cart, A000, &[0], at - 1);
    poke(&mut cart, A000, &[1], at - 1 + 100);
    poke(&mut cart, A000, &[0], at + 7 + 100); // assumed: the clock begun when it stopped is lost
    let rows = shades_rows(&mut cart, 8..120, at + 200);
    assert_eq!(&rows[..42], &vec![vec![0u8; 128]; 42][..]);
    let mut row42 = vec![0u8; 128];
    row42[13..].fill(3);
    assert_eq!(rows[42], row42);
    assert_eq!(&rows[43..], &vec![vec![3u8; 128]; 69][..]);
    cart.write(0x0000, 0x0A, at + 300);
    cart.write(0x4000, 0, at + 300);
    cart.write(0xA100, 0xFF, at + 300); // the game's own write over a pixel already read stays
    poke(&mut cart, A000, &[1], at + 1000);
    cart.tick_to(at + 10_000_000);
    let mut first = vec![1u8; 8];
    first.extend(vec![0u8; 120]);
    let mut want = vec![first];
    want.extend(vec![vec![0u8; 128]; 111]);
    assert_eq!(shades(&mut cart), want);
}

// -- the dither matrix ---------------------------------------------------------------

#[test]
fn three_limits_make_four_shades() {
    // Below all three is shade 3, the darkest; a reading equal to a limit is not below it
    // (assumed).
    let mut cart = camera();
    let value = level(
        &mut cart,
        100,
        POSITIVE,
        (64, 64),
        None,
        &Settings::default(),
    );
    assert!(0x20 < value && value < 0xE0);
    let with = |a: u8, b: u8, c: u8| Settings {
        matrix: vec![a, b, c],
        ..Default::default()
    };
    assert_eq!(
        flat(&mut cart, 100, &with(value + 1, value + 2, value + 3)),
        BTreeSet::from([3])
    );
    assert_eq!(
        flat(&mut cart, 100, &with(value, value + 1, value + 2)),
        BTreeSet::from([2])
    );
    assert_eq!(
        flat(&mut cart, 100, &with(value - 1, value, value + 1)),
        BTreeSet::from([1])
    );
    assert_eq!(
        flat(&mut cart, 100, &with(value - 2, value - 1, value)),
        BTreeSet::from([0])
    );
}

#[test]
fn the_matrix_is_sorted_by_rows() {
    // Place (x, y) of the 4 x 4 has its three bytes at $A006 + 3 * (4 * y + x).
    for place in 0..16usize {
        let mut cart = camera();
        let mut limits = vec![0u8; 48];
        limits[3 * place..3 * place + 3].copy_from_slice(&[0xFF, 0xFF, 0xFF]);
        set_light(&mut cart, &vec![100u8; PIXELS]);
        setup(
            &mut cart,
            &Settings {
                matrix: limits,
                ..Default::default()
            },
        );
        shoot(&mut cart, POSITIVE, 0, 0x800);
        let rows = shades(&mut cart);
        let mut lit = BTreeSet::new();
        let mut count = 0;
        for (y, row) in rows.iter().enumerate() {
            for (x, &s) in row.iter().enumerate() {
                if s != 0 {
                    lit.insert((x % 4, y % 4));
                    count += 1;
                }
            }
        }
        assert_eq!(lit, BTreeSet::from([(place % 4, place / 4)]));
        assert_eq!(count, 128 * 112 / 16);
    }
}

// -- the sensor: exposure, gain, level -----------------------------------------------

#[test]
fn light_times_exposure() {
    let mut cart = camera();
    assert_eq!(
        level(
            &mut cart,
            200,
            POSITIVE,
            (64, 64),
            None,
            &Settings {
                steps: 0,
                ..Default::default()
            }
        ),
        0
    );
    for (light, steps) in [
        (100u8, 0x800u16),
        (200, 0x400),
        (50, 0x1000),
        (255, 0x800),
        (255, 0x100),
    ] {
        let got = level(
            &mut cart,
            light,
            POSITIVE,
            (64, 64),
            None,
            &Settings {
                steps,
                ..Default::default()
            },
        );
        assert!(
            near(
                got,
                light as f64 * steps as f64 * unit() * 10f64.powf(14.0 / 20.0)
            ),
            "{light} {steps} {got}"
        );
    }
}

/// the data sheet's 16 decibel figures (p. 13-14); bit 4 is worth 6 dB
const GAIN_DB: [f64; 16] = [
    14.0, 15.5, 17.0, 18.5, 20.0, 21.5, 23.0, 24.5, 26.0, 29.0, 32.0, 35.0, 38.0, 41.0, 45.5, 51.5,
];

fn gain(code: u8) {
    let factor =
        10f64.powf((GAIN_DB[(code & 15) as usize] + if code & 16 != 0 { 6.0 } else { 0.0 }) / 20.0);
    let steps: u16 = if code & 15 < 10 { 0x800 } else { 0x100 };
    let light = (1.0 / (steps as f64 * unit() * factor)).round().max(1.0) as u8;
    let got = level(
        &mut camera(),
        light,
        POSITIVE,
        (64, 64),
        None,
        &Settings {
            gain: code,
            steps,
            ..Default::default()
        },
    );
    assert!(
        near(got, light as f64 * steps as f64 * unit() * factor),
        "{got}"
    );
}

cases!(gain:
    gain_0(0), gain_1(1), gain_2(2), gain_3(3), gain_4(4), gain_5(5), gain_6(6), gain_7(7),
    gain_8(8), gain_9(9), gain_10(10), gain_11(11), gain_12(12), gain_13(13), gain_14(14),
    gain_15(15), gain_16(16), gain_17(17), gain_18(18), gain_19(19), gain_20(20), gain_21(21),
    gain_22(22), gain_23(23), gain_24(24), gain_25(25), gain_26(26), gain_27(27), gain_28(28),
    gain_29(29), gain_30(30), gain_31(31),
);

fn the_output_voltage(vref: u8) {
    // Half a volt a step (p. 13).
    let got = level(
        &mut camera(),
        0,
        POSITIVE,
        (64, 64),
        None,
        &Settings {
            level: vref,
            steps: 0,
            ..Default::default()
        },
    );
    assert!(near(got, 0.5 * vref as f64), "{got}");
}

cases!(the_output_voltage:
    the_output_voltage_0(0), the_output_voltage_1(1), the_output_voltage_2(2),
    the_output_voltage_3(3), the_output_voltage_4(4), the_output_voltage_5(5),
    the_output_voltage_6(6), the_output_voltage_7(7),
);

fn the_offset(offset: u8, volts: f64) {
    // 32 mV a step, up with bit 5 and down without (p. 12-13).
    let got = level(
        &mut camera(),
        0,
        POSITIVE,
        (64, 64),
        None,
        &Settings {
            level: 3,
            offset,
            steps: 0,
            ..Default::default()
        },
    );
    assert!(near(got, 1.5 + volts), "{got}");
}

cases!(the_offset:
    the_offset_0x20(0x20, 0.0),
    the_offset_0x21(0x21, 0.032),
    the_offset_0x3f(0x3F, 0.992),
    the_offset_0x30(0x30, 0.512),
    the_offset_0x00(0x00, 0.0),
    the_offset_0x1f(0x1F, -0.992),
    the_offset_0x10(0x10, -0.512),
);

fn assumed_the_zero_calibration_has_nothing_to_correct(z: u8) {
    let mut cart = camera();
    let got = level(
        &mut cart,
        90,
        POSITIVE,
        (64, 64),
        None,
        &Settings {
            level: 3,
            offset: 0x25 | z,
            ..Default::default()
        },
    );
    let plain = level(
        &mut cart,
        90,
        POSITIVE,
        (64, 64),
        None,
        &Settings {
            level: 3,
            offset: 0x25,
            ..Default::default()
        },
    );
    assert_eq!(got, plain);
}

cases!(assumed_the_zero_calibration_has_nothing_to_correct:
    assumed_the_zero_calibration_has_nothing_to_correct_40(0x40),
    assumed_the_zero_calibration_has_nothing_to_correct_80(0x80),
    assumed_the_zero_calibration_has_nothing_to_correct_c0(0xC0),
);

#[test]
fn the_output_swings_two_volts() {
    // Full light stops at 2 V over the dark level (p. 3), however much more there is.
    let mut cart = camera();
    assert!(near(
        level(
            &mut cart,
            255,
            POSITIVE,
            (64, 64),
            None,
            &Settings {
                steps: 0xFFFF,
                gain: 0x08,
                ..Default::default()
            }
        ),
        2.0
    ));
    assert!(near(
        level(
            &mut cart,
            255,
            POSITIVE,
            (64, 64),
            None,
            &Settings {
                steps: 0xFFFF,
                gain: 0x08,
                level: INVERT | 6,
                ..Default::default()
            }
        ),
        1.0
    ));
}

#[test]
fn inverted() {
    let mut cart = camera();
    let swing = 100.0 * 0x800 as f64 * unit() * 10f64.powf(14.0 / 20.0);
    let with_level = |v: u8| Settings {
        level: v,
        ..Default::default()
    };
    assert!(near(
        level(&mut cart, 100, POSITIVE, (64, 64), None, &with_level(4)),
        2.0 + swing
    ));
    assert!(near(
        level(
            &mut cart,
            100,
            POSITIVE,
            (64, 64),
            None,
            &with_level(INVERT | 4)
        ),
        2.0 - swing
    ));
    assert_eq!(
        level(
            &mut cart,
            100,
            POSITIVE,
            (64, 64),
            None,
            &with_level(INVERT)
        ),
        0
    ); // nothing below 0 V
}

fn inverted_with_n_set(mode: u8) {
    // N makes the chip ignore P and M, not I: "V Enh. Inv." and "2D Enh. Inv." (p. 14). Without an
    // edge mode: assumed.
    let swing = 100.0 * 0x800 as f64 * unit() * 10f64.powf(14.0 / 20.0);
    for trigger in [0b001u8, POSITIVE, 0b101] {
        let got = level(
            &mut camera(),
            100,
            trigger,
            (64, 64),
            None,
            &Settings {
                gain: N | mode,
                level: INVERT | 4,
                ..Default::default()
            },
        );
        assert!(near(got, 2.0 - swing), "{mode:#x} {trigger:#x} {got}");
    }
}

cases!(inverted_with_n_set:
    inverted_with_n_set_0(0),
    inverted_with_n_set_vertical(VERTICAL),
    inverted_with_n_set_both(BOTH),
);

#[test]
fn assumed_what_bits_1_and_2_of_a000_mean() {
    // Bit 1 weighs the pixel +1 (register P), bit 2 -1 (M): the data sheet's positive picture is
    // P 01, M 00 and its negative P 00, M 01 (p. 15); neither, or both, leave the dark level.
    let mut cart = camera();
    let swing = 100.0 * 0x800 as f64 * unit() * 10f64.powf(14.0 / 20.0);
    for (trigger, sign) in [(0b001u8, 0.0), (0b011, 1.0), (0b101, -1.0), (0b111, 0.0)] {
        assert!(
            near(
                level(
                    &mut cart,
                    100,
                    trigger,
                    (64, 64),
                    None,
                    &Settings {
                        level: 4,
                        ..Default::default()
                    }
                ),
                2.0 + sign * swing
            ),
            "{trigger:#x}"
        );
        // N makes the chip ignore P and M (p. 10)
        assert!(
            near(
                level(
                    &mut cart,
                    100,
                    trigger,
                    (64, 64),
                    None,
                    &Settings {
                        gain: N,
                        level: 4,
                        ..Default::default()
                    }
                ),
                2.0 + swing
            ),
            "{trigger:#x}"
        );
    }
}

#[test]
fn the_first_five_rows_are_dark() {
    // 128 x 123 pixels see (p. 3); the game's black level needs rows 1-4 dark (assumed: which).
    let mut cart = camera();
    set_light(&mut cart, &vec![255u8; PIXELS]);
    setup(
        &mut cart,
        &Settings {
            matrix: vec![1, 1, 1],
            ..Default::default()
        },
    );
    shoot(&mut cart, POSITIVE, 0, 0x800);
    let rows = shades_rows(&mut cart, 0..8, 1 << 40);
    let want: Vec<Vec<u8>> = (0..8)
        .map(|y| vec![if y < 5 { 3 } else { 0 }; 128])
        .collect();
    assert_eq!(rows, want);
}

// -- the sensor: edges ---------------------------------------------------------------

/// E2-E0 and the ratio they stand for (p. 11)
const RATIOS: [f64; 8] = [0.5, 0.75, 1.0, 1.25, 2.0, 3.0, 4.0, 5.0];
const CENTRE: u8 = 60;
const NORTH: u8 = 50;
const SOUTH: u8 = 45;
const WEST: u8 = 40;
const EAST: u8 = 52;

/// Five different pixels around (64, 64) on black.
fn cross() -> Vec<u8> {
    let mut light = vec![0u8; PIXELS];
    for (x, y, value) in [
        (64usize, 64usize, CENTRE),
        (64, 63, NORTH),
        (64, 65, SOUTH),
        (63, 64, WEST),
        (65, 64, EAST),
    ] {
        light[y * 128 + x] = value;
    }
    light
}

fn edge_value(mode: u8) -> f64 {
    match mode {
        HORIZONTAL => (2 * CENTRE as i32 - WEST as i32 - EAST as i32) as f64,
        VERTICAL => (2 * CENTRE as i32 - NORTH as i32 - SOUTH as i32) as f64,
        BOTH => {
            (4 * CENTRE as i32 - NORTH as i32 - SOUTH as i32 - WEST as i32 - EAST as i32) as f64
        }
        _ => panic!("no edge mode"),
    }
}

fn edges(mode: u8, ratio: usize, extract: u8) {
    // The six formulas of p. 10: extraction gives the edge alone, enhancement adds the pixel.
    let signal = edge_value(mode) * RATIOS[ratio] + if extract == 0 { CENTRE as f64 } else { 0.0 };
    let steps: u16 = 0x200;
    let volts = 0.5 + signal * steps as f64 * unit() * 10f64.powf(14.0 / 20.0);
    let got = level(
        &mut camera(),
        0,
        POSITIVE,
        (64, 64),
        Some(&cross()),
        &Settings {
            gain: N | mode,
            steps,
            level: extract | ((ratio as u8) << 4) | 1,
            ..Default::default()
        },
    );
    assert!(near(got, volts.min(2.5)), "{got}");
}

cases!(edges:
    edges_horizontal_0_plain(HORIZONTAL, 0, 0),
    edges_horizontal_0_extract(HORIZONTAL, 0, EXTRACT),
    edges_horizontal_1_plain(HORIZONTAL, 1, 0),
    edges_horizontal_1_extract(HORIZONTAL, 1, EXTRACT),
    edges_horizontal_2_plain(HORIZONTAL, 2, 0),
    edges_horizontal_2_extract(HORIZONTAL, 2, EXTRACT),
    edges_horizontal_3_plain(HORIZONTAL, 3, 0),
    edges_horizontal_3_extract(HORIZONTAL, 3, EXTRACT),
    edges_horizontal_4_plain(HORIZONTAL, 4, 0),
    edges_horizontal_4_extract(HORIZONTAL, 4, EXTRACT),
    edges_horizontal_5_plain(HORIZONTAL, 5, 0),
    edges_horizontal_5_extract(HORIZONTAL, 5, EXTRACT),
    edges_horizontal_6_plain(HORIZONTAL, 6, 0),
    edges_horizontal_6_extract(HORIZONTAL, 6, EXTRACT),
    edges_horizontal_7_plain(HORIZONTAL, 7, 0),
    edges_horizontal_7_extract(HORIZONTAL, 7, EXTRACT),
    edges_vertical_0_plain(VERTICAL, 0, 0),
    edges_vertical_0_extract(VERTICAL, 0, EXTRACT),
    edges_vertical_1_plain(VERTICAL, 1, 0),
    edges_vertical_1_extract(VERTICAL, 1, EXTRACT),
    edges_vertical_2_plain(VERTICAL, 2, 0),
    edges_vertical_2_extract(VERTICAL, 2, EXTRACT),
    edges_vertical_3_plain(VERTICAL, 3, 0),
    edges_vertical_3_extract(VERTICAL, 3, EXTRACT),
    edges_vertical_4_plain(VERTICAL, 4, 0),
    edges_vertical_4_extract(VERTICAL, 4, EXTRACT),
    edges_vertical_5_plain(VERTICAL, 5, 0),
    edges_vertical_5_extract(VERTICAL, 5, EXTRACT),
    edges_vertical_6_plain(VERTICAL, 6, 0),
    edges_vertical_6_extract(VERTICAL, 6, EXTRACT),
    edges_vertical_7_plain(VERTICAL, 7, 0),
    edges_vertical_7_extract(VERTICAL, 7, EXTRACT),
    edges_both_0_plain(BOTH, 0, 0),
    edges_both_0_extract(BOTH, 0, EXTRACT),
    edges_both_1_plain(BOTH, 1, 0),
    edges_both_1_extract(BOTH, 1, EXTRACT),
    edges_both_2_plain(BOTH, 2, 0),
    edges_both_2_extract(BOTH, 2, EXTRACT),
    edges_both_3_plain(BOTH, 3, 0),
    edges_both_3_extract(BOTH, 3, EXTRACT),
    edges_both_4_plain(BOTH, 4, 0),
    edges_both_4_extract(BOTH, 4, EXTRACT),
    edges_both_5_plain(BOTH, 5, 0),
    edges_both_5_extract(BOTH, 5, EXTRACT),
    edges_both_6_plain(BOTH, 6, 0),
    edges_both_6_extract(BOTH, 6, EXTRACT),
    edges_both_7_plain(BOTH, 7, 0),
    edges_both_7_extract(BOTH, 7, EXTRACT),
);

#[test]
fn an_edge_may_be_negative() {
    let mut light = vec![0u8; PIXELS];
    light[64 * 128 + 63] = 100;
    let volts = 2.0 - 100.0 * 0x800 as f64 * unit() * 10f64.powf(14.0 / 20.0);
    let got = level(
        &mut camera(),
        0,
        POSITIVE,
        (64, 64),
        Some(&light),
        &Settings {
            gain: HORIZONTAL,
            level: EXTRACT | 2 << 4 | 4,
            ..Default::default()
        },
    );
    assert!(near(got, volts), "{got}");
}

#[test]
fn without_an_edge_mode_the_ratio_does_nothing() {
    // VH 00 is no edge operation; E3 should then be low (p. 11), and assumed: is ignored.
    let mut cart = camera();
    let plain = level(
        &mut cart,
        0,
        POSITIVE,
        (64, 64),
        Some(&cross()),
        &Settings::default(),
    );
    for e in [0x10u8, 0x70, EXTRACT, EXTRACT | 0x70] {
        assert_eq!(
            level(
                &mut cart,
                0,
                POSITIVE,
                (64, 64),
                Some(&cross()),
                &Settings {
                    level: e,
                    ..Default::default()
                }
            ),
            plain
        );
        assert_eq!(
            level(
                &mut cart,
                0,
                POSITIVE,
                (64, 64),
                Some(&cross()),
                &Settings {
                    level: e,
                    gain: N,
                    ..Default::default()
                }
            ),
            plain
        );
    }
}

fn even_light_has_no_edges_even_at_the_rim(at: (usize, usize)) {
    // All 128 columns are effective (p. 10); assumed: the rim's missing neighbour equals it.
    for mode in [HORIZONTAL, VERTICAL, BOTH] {
        let got = level(
            &mut camera(),
            90,
            POSITIVE,
            at,
            None,
            &Settings {
                gain: N | mode,
                level: EXTRACT | 0x71,
                ..Default::default()
            },
        );
        assert!(near(got, 0.5), "{mode:#x} {got}");
    }
}

cases!(even_light_has_no_edges_even_at_the_rim:
    even_light_has_no_edges_even_at_the_rim_0_64((0, 64)),
    even_light_has_no_edges_even_at_the_rim_127_64((127, 64)),
    even_light_has_no_edges_even_at_the_rim_64_119((64, 119)),
);

fn assumed_a_dark_row_is_no_neighbour(mode: u8, above: u8) {
    // Row 5, the first that sees, over even light: no edge, whatever falls on the dark rows.
    let mut scene = vec![above; 5 * 128];
    scene.extend(vec![90u8; 123 * 128]);
    let got = level(
        &mut camera(),
        0,
        POSITIVE,
        (64, 5),
        Some(&scene),
        &Settings {
            gain: N | mode,
            level: EXTRACT | 0x24,
            ..Default::default()
        },
    );
    assert!(near(got, 2.0), "{mode:#x} {above} {got}");
}

cases!(assumed_a_dark_row_is_no_neighbour:
    assumed_a_dark_row_is_no_neighbour_vertical_0(VERTICAL, 0),
    assumed_a_dark_row_is_no_neighbour_vertical_255(VERTICAL, 255),
    assumed_a_dark_row_is_no_neighbour_both_0(BOTH, 0),
    assumed_a_dark_row_is_no_neighbour_both_255(BOTH, 255),
);

// -- the light -----------------------------------------------------------------------

#[test]
fn the_light_is_taken_as_any_16384_values() {
    let mut cart = camera();
    let values: Vec<u8> = (0..128)
        .flat_map(|y: i32| (0..128).map(move |x: i32| ((x * 7 + y * 3) % 256) as u8))
        .collect();
    set_light(&mut cart, &values);
    assert_eq!(cam_ref(&cart).light(), &values[..]);
    let short = &values[..values.len() - 1];
    assert!(cam(&mut cart).set_light(short).is_err());
    let mut long = values.clone();
    long.push(0);
    assert!(cam(&mut cart).set_light(&long).is_err());
    assert_eq!(cam_ref(&cart).light(), &values[..]);
}

#[test]
fn assumed_the_light_is_the_one_at_the_start() {
    let mut cart = camera();
    set_light(&mut cart, &vec![255u8; PIXELS]);
    setup(
        &mut cart,
        &Settings {
            matrix: vec![1, 1, 1],
            ..Default::default()
        },
    );
    poke(&mut cart, A000, &[POSITIVE], 0);
    set_light(&mut cart, &vec![0u8; PIXELS]);
    cart.tick_to(length(0x800));
    assert_eq!(shades(&mut cart), vec![vec![0u8; 128]; 112]);
}

#[test]
fn the_built_in_picture_tells_every_side_apart() {
    // The default light; the same each time, and unlike itself turned or mirrored.
    let light = built_in_picture();
    assert_eq!(light, built_in_picture());
    assert_eq!(light, cam_ref(&camera()).light());
    assert_eq!(light.len(), 16384);
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(&light);
    assert_eq!(hasher.finalize(), 0xB45AC168); // another tier must make the same one
    assert!(light.iter().max().unwrap() - light.iter().min().unwrap() > 128);
    let rows: Vec<&[u8]> = light.chunks(128).collect();
    let mirrored: Vec<u8> = rows.iter().flat_map(|r| r.iter().rev().copied()).collect();
    let mut reversed_rows = rows.clone();
    reversed_rows.reverse();
    let flipped_rows: Vec<u8> = reversed_rows
        .iter()
        .flat_map(|r| r.iter().copied())
        .collect();
    let reversed: Vec<u8> = light.iter().rev().copied().collect();
    let mut turned = Vec::with_capacity(16384);
    for x in 0..128 {
        for y in 0..128 {
            turned.push(light[y * 128 + x]);
        }
    }
    for other in [mirrored, flipped_rows, reversed, turned] {
        let diff: i32 = light
            .iter()
            .zip(&other)
            .map(|(a, b)| (*a as i32 - *b as i32).abs())
            .sum();
        assert!(diff > 16384 * 8);
    }
}

// -- persistence ---------------------------------------------------------------------

fn board(cart: Cartridge) -> GameBoy {
    GameBoy::new(cart, DMG_B, None).unwrap()
}

/// Every register away from its power-on value, in the middle of reading a picture.
fn halfway() -> (Cartridge, u64) {
    let mut cart = camera();
    cart.write(0x0000, 0x0A, 0);
    cart.write(0x2000, 7, 0);
    cart.write(0x4000, 2, 0);
    cart.write(0xA000, 0x99, 0);
    cart.set_phi(2, 0);
    let light: Vec<u8> = (0..128)
        .flat_map(|y: i32| (0..128).map(move |x: i32| ((x * y) % 251) as u8))
        .collect();
    set_light(&mut cart, &light);
    let matrix: Vec<u8> = (20..68).collect();
    setup(
        &mut cart,
        &Settings {
            gain: N | BOTH | 1,
            steps: 0x300,
            level: 0x21,
            offset: 0x20,
            matrix,
            t: 0,
        },
    );
    poke(&mut cart, A000, &[0b111], 0);
    let t = length(0x300) / 2 - 5000 * M;
    (cart, t)
}

fn a_state_goes_on_where_it_was(stopped: bool) {
    let (cart, t) = halfway();
    let mut gb = board(cart);
    gb.hw.cartridge.tick_to(t);
    if stopped {
        poke(&mut gb.hw.cartridge, A000, &[0b110], t);
    }
    let saved = gb.save_state();
    let mut other = board(camera());
    other.load_state(&saved).unwrap();
    assert_eq!(other.save_state(), gb.save_state());
    assert_eq!(
        serde_json::to_value(&other.hw.cartridge.mapper).unwrap(),
        serde_json::to_value(&gb.hw.cartridge.mapper).unwrap()
    );
    assert_eq!(other.hw.cartridge.ram, gb.hw.cartridge.ram);
    assert_eq!(other.hw.cartridge.header, gb.hw.cartridge.header);
    let end = length(0x300) / 2;
    for c in [&mut gb.hw.cartridge, &mut other.hw.cartridge] {
        assert_eq!(c.read(0x4000, t), Some(7));
        if stopped {
            assert_eq!(busy(c, t), 0);
            poke(c, A000, &[1], t);
        }
        assert_eq!(busy(c, end - 1), 1);
        assert_eq!(busy(c, end + 8), 0);
        assert_eq!(peek(c, 2, 0xA000, end + 8), 0x99);
    }
    let theirs = shades(&mut other.hw.cartridge);
    assert_eq!(theirs, shades(&mut gb.hw.cartridge));
    let distinct: BTreeSet<u8> = theirs.into_iter().flatten().collect();
    assert!(distinct.len() > 1);
    let before = other.save_state();
    let mut longer = before.clone();
    longer.push(0);
    for bad in [&before[..before.len() - 1], &longer[..], &[][..]] {
        assert!(other.load_state(bad).is_err());
    }
    assert_eq!(other.save_state(), before);
}

cases!(a_state_goes_on_where_it_was:
    a_state_goes_on_where_it_was_running(false),
    a_state_goes_on_where_it_was_stopped(true),
);

/// Every field away from its power-on value, mid-capture: the board's state holds the chip and
/// its RAM, so a field left out would show.
#[test]
fn a_state_carries_every_field() {
    let (cart, t) = halfway();
    let mut gb = board(cart);
    gb.hw.cartridge.tick_to(t);
    let fresh = board(camera());
    let wanted = serde_json::to_value(&gb.hw.cartridge.mapper).unwrap();
    assert_ne!(
        wanted,
        serde_json::to_value(&fresh.hw.cartridge.mapper).unwrap()
    );
    let wanted_ram = gb.hw.cartridge.ram.clone();
    let state = gb.save_state();
    let mut other = board(camera());
    other.load_state(&state).unwrap();
    assert_eq!(
        serde_json::to_value(&other.hw.cartridge.mapper).unwrap(),
        wanted
    );
    assert_eq!(other.hw.cartridge.ram, wanted_ram);
    let st = other.save_state();
    assert!(other.load_state(&st[..st.len() - 1]).is_err());
}

#[test]
fn a_save_survives_a_restart() {
    let mut cart = camera();
    cart.write(0x0000, 0x0A, 0);
    cart.write(0x4000, 15, 0);
    cart.write(0xBFFF, 0x42, 0);
    let mut after = camera();
    assert!(after.load_ram(&cart.save_ram(0).unwrap(), 0));
    assert_eq!(peek(&mut after, 15, 0xBFFF, 0), 0x42);
}

#[test]
fn a_copy_of_the_board_carries_the_chip() {
    let (cart, t) = halfway();
    let mut gb = board(cart);
    gb.hw.cartridge.tick_to(t);
    let state = gb.save_state();
    let mut twin = board(camera());
    twin.load_state(&state).unwrap();
    assert_eq!(
        serde_json::to_value(&twin.hw.cartridge.mapper).unwrap(),
        serde_json::to_value(&gb.hw.cartridge.mapper).unwrap()
    );
    assert_eq!(twin.hw.cartridge.ram, gb.hw.cartridge.ram);
    twin.hw.cartridge.ram[0] ^= 1;
    assert_ne!(twin.hw.cartridge.ram[0], gb.hw.cartridge.ram[0]);
}
