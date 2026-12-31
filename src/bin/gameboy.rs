// SPDX-License-Identifier: MIT
//! Run a Game Boy ROM (gameboy-python `__main__.py`, without the window and the trace):
//!
//!     gameboy ROM [--machine KEY] [--boot skip|real|PATH] [--frames N]
//!                 [--protocol mooneye|blargg-serial|blargg-ram|microtest] [--max-frames N]
//!
//! The ROM is a raw image or a zip holding one. Prints the serial text (or the protocol's text)
//! and a summary line on stderr; exits 0 on a protocol pass.

use std::path::{Path, PathBuf};

use gameboy_rust::boot::{find_boot_rom, read_rom};
use gameboy_rust::cli::{boot_image, fail, machine_row, number, value};
use gameboy_rust::testrom::{run_blargg_ram, run_blargg_serial, run_microtest, run_mooneye};
use gameboy_rust::{load_cartridge, Clock, GameBoy};

const USAGE: &str = "\
usage: gameboy ROM [--machine KEY] [--boot skip|real|PATH] [--frames N]
               [--protocol mooneye|blargg-serial|blargg-ram|microtest] [--max-frames N]

Runs a Game Boy ROM without a window. Prints the serial text (or the protocol's text), and a
summary line on stderr; with --protocol, exits 0 on a pass and 1 on a failure.";

const PROTOCOLS: [&str; 4] = ["mooneye", "blargg-serial", "blargg-ram", "microtest"];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut rom: Option<PathBuf> = None;
    let mut machine_key = "dmg".to_string();
    let mut boot = "skip".to_string();
    let mut frames = 60u64;
    let mut max_frames: Option<u64> = None;
    let mut protocol: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                return;
            }
            "--machine" => machine_key = value(&args, &mut i),
            "--boot" => boot = value(&args, &mut i),
            "--frames" => frames = number(&args, &mut i),
            "--max-frames" => max_frames = Some(number(&args, &mut i)),
            "--protocol" => {
                let name = value(&args, &mut i);
                if !PROTOCOLS.contains(&name.as_str()) {
                    fail(format!(
                        "no protocol {name}: one of {}",
                        PROTOCOLS.join(", ")
                    ));
                }
                protocol = Some(name);
            }
            a => rom = Some(PathBuf::from(a)),
        }
        i += 1;
    }
    let Some(rom) = rom else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    let m = machine_row(&machine_key);
    let (image, label) = match boot.as_str() {
        "skip" => (None, "skip-boot state".to_string()),
        "real" => find_boot_rom(m.boot_rom, None),
        path => (
            Some(boot_image(Path::new(path))),
            format!("boot ROM {path}"),
        ),
    };
    let data = read_rom(&rom).unwrap_or_else(|error| {
        eprintln!("{USAGE}\n\nerror: no image in {}: {error}", rom.display());
        std::process::exit(2);
    });
    let cart = load_cartridge(&data, Clock::Wall).unwrap_or_else(|error| fail(error));
    eprintln!(
        "[{:?}, {}; {}]",
        cart.header.title,
        cart.header.board.name(),
        label
    );
    let mut gb = GameBoy::new(cart, m, image).unwrap_or_else(|error| fail(error));
    if let Some(p) = protocol {
        let result = match p.as_str() {
            "mooneye" => run_mooneye(&mut gb, max_frames.unwrap_or(600)),
            "blargg-serial" => run_blargg_serial(&mut gb, max_frames.unwrap_or(6000)),
            "blargg-ram" => run_blargg_ram(&mut gb, max_frames.unwrap_or(6000)),
            _ => run_microtest(&mut gb, max_frames.unwrap_or(4), false),
        };
        if !result.text.is_empty() {
            println!("{}", result.text.trim_end_matches('\n'));
        }
        eprintln!(
            "[{}: {}; regs {:?}; {} frames, {} T]",
            result.protocol,
            if result.passed { "PASS" } else { "FAIL" },
            result.registers,
            result.frames,
            result.t_cycles
        );
        std::process::exit(if result.passed { 0 } else { 1 });
    }
    for _ in 0..frames {
        gb.run_frames(1);
    }
    let text: String = gb.hw.serial.output.iter().map(|&b| b as char).collect();
    if !text.is_empty() {
        println!("{}", text.trim_end_matches('\n'));
    }
    eprintln!("[{} frames, {} T]", gb.hw.ppu.frames, gb.hw.t);
}
