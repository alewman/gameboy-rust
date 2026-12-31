// SPDX-License-Identifier: MIT
//! What the commands in `src/bin` share: bad input ends with one line on stderr and exit code 2,
//! as the reference's `argparse` ends it, not with a panic. (No module of the reference's.)

use std::fmt::Display;
use std::path::Path;
use std::str::FromStr;

use crate::boot::read_image;
use crate::machines::{machine, Machine, MACHINES};

/// `error: ...` on stderr, and exit code 2.
pub fn fail(what: impl Display) -> ! {
    eprintln!("error: {what}");
    std::process::exit(2);
}

/// The value after the option at `args[*i]`; `i` moves on to it.
pub fn value(args: &[String], i: &mut usize) -> String {
    *i += 1;
    let option = &args[*i - 1];
    let value = args.get(*i).cloned();
    value.unwrap_or_else(|| fail(format!("{option} needs a value")))
}

/// The same, as a number.
pub fn number<T: FromStr<Err: Display>>(args: &[String], i: &mut usize) -> T {
    let text = value(args, i);
    let option = &args[*i - 1];
    text.parse()
        .unwrap_or_else(|error| fail(format!("{option} {text}: {error}")))
}

/// The row of `MACHINES` for `key`.
pub fn machine_row(key: &str) -> Machine {
    machine(key).unwrap_or_else(|| {
        let keys = MACHINES.map(|(key, _)| key).join(", ");
        fail(format!("no machine {key}: one of {keys}"))
    })
}

/// The boot image at `path`.
pub fn boot_image(path: &Path) -> Vec<u8> {
    let image = read_image(path);
    image.unwrap_or_else(|error| fail(format!("no boot image in {}: {error}", path.display())))
}

/// The cartridge image at `path`: a raw file or the first member of a zip.
pub fn rom_image(path: &Path) -> Vec<u8> {
    let image = read_image(path);
    image.unwrap_or_else(|error| fail(format!("no image in {}: {error}", path.display())))
}
