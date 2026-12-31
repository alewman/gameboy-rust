// SPDX-License-Identifier: MIT
//! Bad input ends with one line that says what was wrong, not with a panic (gameboy-python
//! `tests/test_refusals.py`), and what the commands write when all is well.

mod common;

use std::path::PathBuf;
use std::process::{Command, Output};

use common::{image, power_on, LOOP};
use gameboy_rust::pngread::read_rgb888;
use gameboy_rust::sgb::GREY_RAMP;
use gameboy_rust::{load_cartridge, machine, Clock, GameBoy};

const GAMEBOY: &str = env!("CARGO_BIN_EXE_gameboy");

/// A folder of this test's own, with good and bad files in it.
fn files(name: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&folder).unwrap();
    let mut empty_zip = b"PK\x05\x06".to_vec(); // the end of a directory of nothing
    empty_zip.resize(22, 0);
    for (name, data) in [
        ("good.gb", image(&LOOP, 0, 0, 0)),
        ("type77.gb", image(&LOOP, 0x77, 0, 0)),
        ("huc3.gb", image(&LOOP, 0xFE, 0, 0)), // and no good header
        ("bad.zip", b"not a zip".to_vec()),
        ("empty.zip", empty_zip),
        ("nothing.gb", vec![]),
        ("short.gb", vec![0; 10]),
        ("short.bin", vec![0; 10]),
    ] {
        std::fs::write(folder.join(name), data).unwrap();
    }
    folder
}

fn run(program: &str, folder: &PathBuf, arguments: &str) -> Output {
    let mut command = Command::new(program);
    let command = command.args(arguments.split(' ')).current_dir(folder);
    command.env_remove("GAMEBOY_BOOT_ROM");
    command.env_remove("MAME_ROMPATH").output().unwrap()
}

/// `program` with these arguments fails with 2 and says so in its last line.
fn hold(program: &str, name: &str, cases: &[(&str, &str)]) {
    let folder = files(name);
    let mut wrong = Vec::new();
    for (arguments, says) in cases {
        let out = run(program, &folder, arguments);
        let text = String::from_utf8(out.stderr).unwrap();
        let last = text.lines().last().unwrap_or_default();
        if out.status.code() != Some(2) || !last.starts_with("error: ") || !last.contains(says) {
            wrong.push((arguments, out.status.code(), last.to_string()));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_command_line_refuses_what_holds_no_image() {
    hold(
        GAMEBOY,
        "no-image",
        &[
            ("missing.gb", "missing.gb"),
            (".", "no image"),
            ("bad.zip", "bad.zip"),
            ("empty.zip", "empty.zip"),
        ],
    );
}

#[test]
fn the_command_line_says_what_is_wrong() {
    hold(
        GAMEBOY,
        "wrong",
        &[
            ("type77.gb", "$77"),
            ("huc3.gb", "$FE"),
            ("good.gb --boot missing.bin", "missing.bin"),
            ("good.gb --boot bad.zip", "bad.zip"),
            ("good.gb --boot empty.zip", "empty.zip"),
            ("good.gb --boot short.bin", "256 bytes"),
            ("good.gb --frames -3", "-3"),
            ("good.gb --frames", "--frames"),
            ("good.gb --machine nes", "nes"),
            ("good.gb --max-frames x", "--max-frames"),
            ("good.gb --protocol x", "blargg-ram"),
        ],
    );
}

#[test]
fn gameboy_sgb_says_what_is_wrong() {
    hold(
        env!("CARGO_BIN_EXE_gameboy-sgb"),
        "wrong-sgb",
        &[
            ("--frames 1", "no ROM"),
            ("missing.gb", "missing.gb"),
            ("bad.zip", "bad.zip"),
            ("type77.gb", "$77"),
            ("good.gb --boot missing.bin", "missing.bin"),
            ("good.gb --boot short.bin", "256 bytes"),
            ("good.gb --boot mame", "$MAME_ROMPATH"),
            ("good.gb --frames -3", "-3"),
            ("good.gb --every 0", "--every"),
            ("good.gb --png", "--png"),
            ("good.gb --machine nes", "nes"),
            ("good.gb --machine cgb", "Super Game Boy"),
            ("good.gb --frames 1 --png no/out.png", "out.png"),
            ("good.gb --frames 1 --every 1 --out-dir good.gb", "good.gb"),
        ],
    );
}

#[test]
fn gameboy_trace_says_what_is_wrong() {
    hold(
        env!("CARGO_BIN_EXE_gameboy-trace"),
        "wrong-trace",
        &[
            ("--slices 1 --out t", "no ROM"),
            ("good.gb --slices 1", "--out"),
            ("missing.gb --out t", "missing.gb"),
            ("type77.gb --out t", "$77"),
            ("good.gb --boot missing.bin --out t", "missing.bin"),
            ("good.gb --boot short.bin --out t", "256 bytes"),
            ("good.gb --slices x --out t", "--slices"),
            ("good.gb --detail x --out t", "--detail"),
            ("good.gb --save-at x --out t", "--save-at"),
            ("good.gb --out", "--out"),
            ("good.gb --machine nes --out t", "nes"),
            ("good.gb --machine cgb --sgb --out t", "Super Game Boy"),
            ("good.gb --input missing.txt --out t", "missing.txt"),
            ("good.gb --input bad.zip --out t", "bad.zip"),
            ("good.gb --out no/t", "no/t"),
        ],
    );
}

#[test]
#[ignore = "waits for the carry of patch 14: an image too short for a header runs as zeros"]
fn an_image_must_hold_its_header() {
    let cases = [("nothing.gb", "0 bytes"), ("short.gb", "10 bytes")];
    hold(GAMEBOY, "short", &cases);
    let rom = image(&LOOP, 0, 0, 0);
    for length in [0, 10, 0x14F] {
        assert!(load_cartridge(&rom[..length], Clock::Board).is_err());
    }
    // a short one that has it is filled up
    let mut cart = load_cartridge(&rom[..0x150], Clock::Board).unwrap();
    assert_eq!(cart.read(0x7FFF, 0), Some(0));
}

#[test]
fn a_boot_rom_of_another_size_is_refused() {
    for (key, size) in [("dmg", 256), ("sgb", 256), ("cgb", 2304)] {
        for wrong in [0, 1, size - 1, size + 1] {
            let cart = load_cartridge(&image(&LOOP, 0, 0, 0), Clock::Board).unwrap();
            let made = GameBoy::new(cart, machine(key).unwrap(), Some(vec![0; wrong]));
            let error = made.err().expect("refused");
            assert!(error.contains(&size.to_string()), "{key} {wrong}: {error}");
        }
    }
}

#[test]
fn the_commands_do_what_they_are_asked_for() {
    let folder = files("good");
    let out = run(GAMEBOY, &folder, "good.gb --frames 2");
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8(out.stderr)
        .unwrap()
        .contains("[2 frames, "));

    let program = env!("CARGO_BIN_EXE_gameboy-sgb");
    let out = run(program, &folder, "good.gb --frames 3 --png out.png");
    assert_eq!(out.status.code(), Some(0));
    let mut gb = power_on(&image(&LOOP, 0, 0, 0), "sgb");
    gb.attach_sgb(GREY_RAMP).unwrap();
    gb.run_frames(3);
    let widen = |channel: u16| (channel << 3 | channel >> 2) as u32;
    let expected: Vec<u32> = gb
        .sgb_render()
        .into_iter()
        .map(|c| widen(c & 31) << 16 | widen(c >> 5 & 31) << 8 | widen(c >> 10 & 31))
        .collect();
    let got = read_rgb888(&folder.join("out.png")).unwrap();
    assert!(got == (expected, 256, 224));
}
