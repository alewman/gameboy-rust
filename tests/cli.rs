// SPDX-License-Identifier: MIT
//! The `gameboy` command's own answers: its help, and a call without a ROM.

use std::process::{Command, Output};

fn gameboy(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gameboy"))
        .args(args)
        .output()
        .expect("the command runs")
}

#[test]
fn help_prints_the_usage_and_succeeds() {
    for args in [&["--help"][..], &["-h"], &["game.gb", "--help"]] {
        let out = gameboy(args);
        assert_eq!(out.status.code(), Some(0), "{args:?}");
        assert!(out.stdout.starts_with(b"usage: gameboy ROM"), "{args:?}");
        assert!(out.stderr.is_empty(), "{args:?}");
    }
}

#[test]
fn no_rom_prints_the_usage_on_stderr_and_fails() {
    let out = gameboy(&[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stderr.starts_with(b"usage: gameboy ROM"));
    assert!(out.stdout.is_empty());
}
