// SPDX-License-Identifier: MIT
//! The Game Boy Camera's cartridge: the MAC-GBD controller and the M64282FP image sensor
//! (gameboy-python `cartridge/camera.py` at `561297f`; its docs/cartridge.md "The Camera").
//!
//! Nothing here was checked on a cartridge, and no test program checked on one is known, so
//! nothing is TEST ROM. The sources, read by the reference for facts only:
//!
//! - DOC p. N: Mitsubishi's data sheet of the sensor, M64282FP ver. 1.1E (1998-05-21), page N of 18.
//! - DOC Pan Docs: the prose of its camera page alone. The page also holds program code; that was
//!   taken out by a script before the page was read by the reference, and nothing here is from it.
//! - OBSERVED: what the game itself (Game Boy Camera, USA/Europe) writes to and reads from this
//!   cartridge. It shows what the game expects of the hardware, not what the hardware does.
//!
//! What none of them says is marked FITTED, HYPOTHESIS or STAND-IN where it is decided.
//!
//! `camera.rs`, `tests/camera.rs` and the `camera:` faults are transcribed from `camera.py` and
//! its `tests/test_camera.py` at that commit alone. The withdrawn camera is in none of them.
//!
//! Where Rust forced a difference: the reference's `light` property takes any iterable of ints
//! and refuses one outside 0-255 or of another length; here [`PocketCamera::set_light`] takes
//! bytes, so only the length can be wrong. The reference's `save_state`/`load_state` are serde,
//! as part of the board's state (`state.rs`). The chip shares `Cartridge::ram` with the connector
//! (as the MBC7's EEPROM does), so its methods take `ram`: reading the RAM during a capture
//! advances the capture and writes the pixels that are read.

use serde::{Deserialize, Serialize};

/// the cartridge's RAM, always: the reference makes it 0x20000 whatever the header's RAM size
pub const RAM_SIZE: usize = 0x20000;
pub const SIDE: usize = 128; // pixels in a row, and rows (DOC p. 1)
pub const PIXELS: usize = SIDE * SIDE;
/// DOC p. 3: 128 x 123 of them see. HYPOTHESIS: the other five rows are the first ones, and are
/// black. OBSERVED: the game sets its black level by rows 1-4
pub const DARK_ROWS: usize = 5;
/// DOC Pan Docs: the controller leaves out the first eight and the last eight rows. OBSERVED
/// against it for the first eight: the game reads them back (class PocketCamera). So only the last
/// eight are left out here
pub const KEPT: usize = 120 * SIDE;

// ----- the sensor's clocks: PHI / 2 (DOC Pan Docs) ----------------------------------------------

/// from the start to the exposure: a clock of reset, eight registers of 3 + 8 bits, a clock of START
/// (DOC p. 8, 16, 17). HYPOTHESIS: the controller does just this, and without a pause
pub const SETUP_CLOCKS: usize = 1 + 8 * (3 + 8) + 1;
/// DOC: a step is 16 PHI clocks (Pan Docs), so 8 of the 500 kHz clock's 2 us: 16 us (p. 12)
pub const STEP_CLOCKS: usize = 8;

// ----- the sensor's voltages, in whole nanovolts ------------------------------------------------

const VOLT: i64 = 1_000_000_000;
/// DOC p. 13-14: the gain in tenths of a decibel for G3-G0; G4 adds 6 dB (the source of GAINS)
#[allow(dead_code)]
const GAIN_DB10: [i64; 16] = [
    140, 155, 170, 185, 200, 215, 230, 245, 260, 290, 320, 350, 380, 410, 455, 515,
];
/// the same as a factor, in thousandths: 10 ** (dB / 20)
pub const GAINS: [i64; 32] = [
    5012, 5957, 7079, 8414, 10000, 11885, 14125, 16788, 19953, 28184, 39811, 56234, 79433, 112202,
    188365, 375837, 10000, 11885, 14125, 16788, 19953, 23714, 28184, 33497, 39811, 56234, 79433,
    112202, 158489, 223872, 375837, 749894,
];
/// DOC p. 11: the edge ratio for E2-E0, in quarters (50, 75, 100, 125, 200, 300, 400, 500 %)
pub const RATIOS: [i64; 8] = [2, 3, 4, 5, 8, 12, 16, 20];
const VREF_STEP: i64 = VOLT / 2; // DOC p. 13
const OFFSET_STEP: i64 = 32_000_000; // DOC p. 12-13; 31 of them make the "1 V" of its table
const SWING: i64 = 2 * VOLT; // DOC p. 3: the output's range, 2.0 V peak to peak
const SUPPLY: i64 = 5 * VOLT; // DOC p. 3
/// STAND-IN: what one unit of light gives a pixel in a quarter step. Chosen so that full light (255)
/// just fills the swing at the lowest gain in $0800 steps, Pan Docs' exposure for a room with good
/// light by day: 2 V / (255 * $0800 * 4 * 5.012)
const LIGHT_UNIT: i64 = 191;
/// HYPOTHESIS: a pixel is full where it fills the swing at the lowest gain (Pan Docs: "There appears
/// to be some kind of limit")
pub const FULL_PIXEL: i64 = SWING * 1000 / GAINS[0];

/// FITTED: the voltage that reads as 256 in the controller, whose converter no document describes.
/// OBSERVED: to find its black level the game tries Vref 2.5 V first for a limit of $D5, and 1.5 V
/// for $7F, $7E, $7D and $6A. Each is the nearest Vref there is only if this lies between 3.02 and
/// 3.30 V
const FULL_SCALE: i64 = 3_150_000_000;

/// STAND-IN: the light on the sensor when nobody supplies any: a ramp from left to right, a
/// bright disc at the upper left, dark bars at the lower right and a grey frame.
pub fn built_in_picture() -> Vec<u8> {
    let mut light = Vec::with_capacity(PIXELS);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let value: u8 = if !((14..114).contains(&y) && (6..122).contains(&x)) {
                110
            } else if (x as i32 - 38).pow(2) + (y as i32 - 46).pow(2) < 20 * 20 {
                250
            } else if x >= 74 && y >= 74 && (x / 6) % 2 != 0 {
                12
            } else {
                (40 + x) as u8
            };
            light.push(value);
        }
    }
    light
}

/// The sensor's output voltage for each pixel, in the order they are read.
///
/// `registers` are A000-A005 as written; `quarters` is the exposure in quarter steps. DOC Pan
/// Docs: edges first, then the gain, then the level.
pub fn sense(light: &[u8], registers: &[u8], quarters: i64) -> Vec<i64> {
    let trigger = registers[0];
    let mode = registers[1];
    let edge = registers[4];
    let offset = registers[5];
    let vertical = mode & 0x40 != 0; // DOC p. 11: VH1 and VH0
    let horizontal = mode & 0x20 != 0;
    // DOC p. 11: E3 leaves the pixel itself out. HYPOTHESIS: E does nothing without an edge mode
    let own: i64 = if edge & 0x80 != 0 && (vertical || horizontal) {
        0
    } else {
        4
    };
    let ratio = RATIOS[((edge >> 4) & 7) as usize];
    let gain = GAINS[(mode & 0x1F) as usize];
    // DOC p. 10: N sets the chip's own P and M and ignores the ones sent; Pan Docs: these depend on
    // bits 1 and 2 of A000. HYPOTHESIS: bit 1 is P0 (+1) and bit 2 is M0 (-1), which gives the data
    // sheet's positive (P 01, M 00) and negative (P 00, M 01) settings (p. 15). OBSERVED: the game
    // sets bit 1 alone, for positive pictures. HYPOTHESIS: VH alone chooses the formula
    let mut weight: i64 = if mode & 0x80 != 0 {
        1
    } else {
        ((trigger >> 1) & 1) as i64 - ((trigger >> 2) & 1) as i64
    };
    // DOC p. 11: I inverts; p. 14: also with N set (its table's "V Enh. Inv." and others)
    if edge & 0x08 != 0 {
        weight = -weight;
    }
    // DOC p. 12-13: Vref and the offset, whose bit 5 is the sign (set for plus). HYPOTHESIS: Z,
    // which sets the dark level right, finds nothing to correct here
    let mut level = (edge & 7) as i64 * VREF_STEP;
    level += (offset & 0x1F) as i64
        * if offset & 0x20 != 0 {
            OFFSET_STEP
        } else {
            -OFFSET_STEP
        };

    let unit = quarters * LIGHT_UNIT;
    let pixels: Vec<i64> = light
        .iter()
        .map(|&value| ((value as i64) * unit).min(FULL_PIXEL))
        .collect();
    let dark = level.clamp(0, SUPPLY);
    let mut out = vec![dark; DARK_ROWS * SIDE];
    for i in DARK_ROWS * SIDE..PIXELS {
        let p = pixels[i];
        // DOC p. 10: twice the pixel less its two neighbours, for each direction that is on.
        // HYPOTHESIS: at the rim the missing neighbour is as bright as the pixel. The dark rows are
        // no neighbours, so the first row that sees is a rim too: DOC p. 10 counts two rows fewer
        // where a formula needs the rows above and below
        let x = i % SIDE;
        let mut difference: i64 = 0;
        if horizontal {
            let west = if x > 0 { pixels[i - 1] } else { p };
            let east = if x < SIDE - 1 { pixels[i + 1] } else { p };
            difference += 2 * p - west - east;
        }
        if vertical {
            let north = if i >= (DARK_ROWS + 1) * SIDE {
                pixels[i - SIDE]
            } else {
                p
            };
            let south = if i < PIXELS - SIDE {
                pixels[i + SIDE]
            } else {
                p
            };
            difference += 2 * p - north - south;
        }
        // the reference's `//`: floor, towards minus infinity, as the edge may be negative
        let signal = (own * p + ratio * difference).div_euclid(4) * gain;
        let signal = signal.div_euclid(1000);
        // HYPOTHESIS: the swing is the signal's, on either side of the dark level, and the supply's
        // two ends are the output's
        let signal = weight * signal.clamp(-SWING, SWING);
        out.push((level + signal).clamp(0, SUPPLY));
    }
    out
}

/// The controller's part: a shade for each pixel kept, as the Game Boy's tiles, 16 to a row.
///
/// DOC Pan Docs: 4 x 4 places of three bytes each, sorted by rows, for contrast and dithering.
/// HYPOTHESIS: the voltage is read as 8 bits; the three bytes are limits, and the shade is the
/// number of them it is below; a pixel's place is its column and row modulo 4.
/// OBSERVED: the game shows shade 0 as white and gives each place three rising limits.
pub fn dither(volts: &[i64], matrix: &[u8]) -> Vec<u8> {
    let mut tiles = vec![0u8; KEPT / 4];
    for (i, &volt) in volts.iter().enumerate().take(KEPT) {
        let x = i % SIDE;
        let y = i / SIDE;
        let value = ((volt * 256).div_euclid(FULL_SCALE)).min(255);
        let place = 3 * (4 * (y & 3) + (x & 3));
        let shade = matrix[place..place + 3]
            .iter()
            .filter(|&&limit| value < limit as i64)
            .count() as u8;
        let at = tile_offset(i);
        tiles[at] |= (shade & 1) << (7 - x % 8);
        tiles[at + 1] |= (shade >> 1) << (7 - x % 8);
    }
    tiles
}

/// Where the byte with the low bit of a pixel's shade is, from $A000. OBSERVED: the game shows
/// the bytes from $A100 as a picture of 16 x 14 tiles, row by row.
pub fn tile_offset(pixel: usize) -> usize {
    let x = pixel % SIDE;
    let y = pixel / SIDE;
    (y / 8 * 16 + x / 8) * 16 + y % 8 * 2
}

/// The controller (DOC Pan Docs unless marked).
///
/// $0000-$1FFF takes $0A to open the RAM for writing; reading needs nothing. $2000-$3FFF is the ROM
/// bank, 6 bits, 0 allowed. $4000-$5FFF is the RAM bank, 4 bits, or with bit 4 set the registers,
/// 54 of them, again every $80 bytes: A000 starts and stops a capture and reads back in its low
/// three bits, bit 0 as 1 while the chip works; A001-A005 are the sensor's; A006-A035 the dither
/// matrix. The others read 0.
///
/// While a capture runs the RAM reads 0 and takes no writes. Clearing bit 0 stops it and opens the
/// RAM, and setting it again goes on with the settings it began with.
///
/// OBSERVED: after each capture for its black level the game reads bank 0's $A002, $A004, $A006 and
/// $A008, which it has not written, and moves Vref and the offset by them until they change. Those
/// are the first tile's rows 1-4 if the sensor's first eight rows go to $A000-$A0FF, right before
/// the picture: HYPOTHESIS, against Pan Docs, which has the controller leave these rows out.
///
/// `light` is the input: 128 rows of 128 values from 0 (dark) to 255, the top left first, as the
/// player sees the scene. Any host may set it at any time.
///
/// HYPOTHESIS: any value but $0A locks the RAM; bits 6-7 of the ROM bank and 5-7 of the RAM bank do
/// nothing, nor do writes to $6000-$7FFF; a stopped capture stands still, exposure and
/// all, and loses the clock it was in; bit 0 written as 1 during a capture changes nothing.
/// STAND-INS: the light is the one at the start of the capture; there is no noise; the RAM takes
/// writes whatever PHI is (DOC: a real one only while PHI is high).
/// NOT MODELLED: Pan Docs says a capture's time also depends on N, and not by how much in the part
/// read by the reference.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PocketCamera {
    pub rom_mask: usize,
    pub ram_open: bool,
    pub romb: usize,
    pub select: usize,
    pub registers: Vec<u8>,
    pub phi_t: u64,
    pub working: bool,
    pub unfinished: bool,
    pub since: i64,
    pub clock: i64,
    pub read_from: i64,
    pub stored: i64,
    pub taken: Vec<u8>,
    light: Vec<u8>,
}

impl PocketCamera {
    pub fn new(rom_mask: usize) -> PocketCamera {
        PocketCamera {
            rom_mask,
            ram_open: false,
            romb: 1,
            select: 0,
            registers: vec![0u8; 0x36],
            phi_t: 4,
            working: false,
            unfinished: false,
            since: 0,
            clock: 0,
            read_from: 0,
            stored: 0,
            taken: vec![0u8; KEPT / 4],
            light: built_in_picture(),
        }
    }

    pub fn light(&self) -> &[u8] {
        &self.light
    }

    /// Set the light: 16,384 values from 0 to 255, the top left first. The reference takes any
    /// iterable and refuses one outside 0-255; bytes cannot hold one.
    pub fn set_light(&mut self, values: &[u8]) -> Result<(), String> {
        if values.len() != PIXELS {
            return Err(format!(
                "the sensor needs {PIXELS} values of light, not {}",
                values.len()
            ));
        }
        self.light.copy_from_slice(values);
        Ok(())
    }

    // ----- the capture ------------------------------------------------------------------------

    /// HYPOTHESIS: a capture under way goes on at the new speed from here; its light stays as
    /// the speed at its start made it.
    pub fn set_phi(&mut self, phi_t: u64, t: u64, ram: &mut [u8]) {
        self.tick_to(t, ram);
        self.phi_t = phi_t;
    }

    fn start(&mut self, t: u64) {
        self.since = t as i64;
        if self.unfinished {
            return;
        }
        let steps = ((self.registers[2] as i64) << 8) | self.registers[3] as i64;
        // HYPOTHESIS, from DOC Pan Docs' advice to double the steps at double speed: the light
        // gathered follows the real time, and a step is then half as long
        let volts = sense(&self.light, &self.registers[..6], steps * self.phi_t as i64);
        self.taken = dither(&volts, &self.registers[6..]);
        self.clock = 0;
        self.stored = 0;
        self.read_from = SETUP_CLOCKS as i64 + steps * STEP_CLOCKS as i64;
        self.unfinished = true;
    }

    pub fn tick_to(&mut self, t: u64, ram: &mut [u8]) {
        if !self.working {
            return;
        }
        let t = t as i64;
        let clocks = (t - self.since).div_euclid(2 * self.phi_t as i64);
        self.since += clocks * 2 * self.phi_t as i64;
        self.clock += clocks;
        // DOC p. 17: a pixel a clock, row by row; Pan Docs: each is written as it is read
        let done = (self.clock - self.read_from).max(0).min(PIXELS as i64);
        let mut i = self.stored;
        let stop = done.min(KEPT as i64);
        while i < stop {
            let at = tile_offset(i as usize);
            let bit = 0x80u8 >> (i as usize % 8);
            for plane in [at, at + 1] {
                ram[plane] = ram[plane] & !bit | self.taken[plane] & bit;
            }
            i += 1;
        }
        self.stored = done;
        if done == PIXELS as i64 {
            self.working = false;
            self.unfinished = false;
        }
    }

    // ----- the bus ----------------------------------------------------------------------------

    pub fn read(&mut self, a: usize, t: u64, rom: &[u8], ram: &mut [u8]) -> Option<u8> {
        if a < 0x4000 {
            return Some(rom[a]);
        }
        if a < 0x8000 {
            return Some(rom[((self.romb & self.rom_mask) << 14) | (a & 0x3FFF)]);
        }
        if (0xA000..0xC000).contains(&a) {
            self.tick_to(t, ram);
            if self.select & 0x10 != 0 {
                return Some(if a & 0x7F != 0 {
                    0x00
                } else {
                    self.registers[0] & 0x06 | self.working as u8
                });
            }
            if self.working {
                return Some(0x00);
            }
            return Some(ram[(self.select << 13) | (a & 0x1FFF)]);
        }
        None
    }

    pub fn write(&mut self, a: usize, value: u8, t: u64, ram: &mut [u8]) {
        if a < 0x2000 {
            self.ram_open = value == 0x0A;
        } else if a < 0x4000 {
            self.romb = (value & 0x3F) as usize;
        } else if a < 0x6000 {
            self.select = (value & 0x1F) as usize;
        } else if (0xA000..0xC000).contains(&a) {
            self.tick_to(t, ram);
            if self.select & 0x10 != 0 {
                let register = a & 0x7F;
                if register < self.registers.len() {
                    self.registers[register] = value;
                }
                if register == 0 {
                    if value & 1 != 0 && !self.working {
                        self.start(t);
                    }
                    self.working = value & 1 != 0;
                }
            } else if self.ram_open && !self.working {
                ram[(self.select << 13) | (a & 0x1FFF)] = value;
            }
        }
    }
}
