<!-- SPDX-License-Identifier: MIT -->
# gameboy-rust

> **Lineage:** gameboy-python → **gameboy-rust** → gameboy-rust-fast → play-gb · cores:
> sm83-rust, gb-apu-rust · fixes start in gameboy-python and flow down by merges ·
> [family charter](https://github.com/alewman/emulator-lineage/blob/main/docs/charter.md)

[![CI](https://github.com/alewman/gameboy-rust/actions/workflows/ci.yml/badge.svg)](https://github.com/alewman/gameboy-rust/actions/workflows/ci.yml)

Nintendo's Game Boy (1989) and Game Boy Color (1998) are handheld consoles built around one
chip that holds an 8-bit processor, a picture generator, four sound voices, a timer and a
serial port, with extra memory-switching hardware in each cartridge. This repository is those
consoles in Rust, transcribed module by module from
[gameboy-python](https://github.com/alewman/gameboy-python), the readable Python reference
where their behaviour is defined. It is checked to do exactly what the Python does: every
access the processor makes to its bus, at the same moment, and every finished picture. The
processor is [sm83-rust](https://github.com/alewman/sm83-rust), the sound
[gb-apu-rust](https://github.com/alewman/gb-apu-rust).

**Choose this repository** to run or study a Game Boy in Rust with the reference's behaviour,
from the command line or as a library. There is no window here: the family's faster fork
(gameboy-rust-fast) and its web player build on this one. To learn how the console works, read
gameboy-python, which has the explanations and the evidence.

## What works, and what does not

**Works.** Everything the reference's Game Boy and Game Boy Color have: the original in four
chip revisions (`dmg-0`, `dmg-a`, `dmg`, `dmg-c`), the Pocket (`mgb`), the Super Game Boy's
handheld half (`sgb`, `sgb2`) with a high-level version of its border and colours, the Color in
two revisions (`cgb`, `cgb-c`); cartridges ROM-only, MBC1 and its multicarts, MBC2, MBC3 with
its clock, MBC30, MBC5, MMM01 (with Mani's 4 in 1 menus), HuC1 and HuC3 with its clock, MBC6,
MBC7, TAMA5 and the Game Boy Camera (type $FC, with its sensor's stand-in light); sound. One
thing the reference does not have: save states that load into a fresh console and continue
identically.

**Not here.** A window, a sound output or a gamepad. The reference's Mega Duck row (added
there on 2026-12-02) has not been carried here. The printer and a second console on the link
cable are in neither. No boot ROM, game or other Nintendo material
is included: you supply your own. The crate is version 0.1.0, not on crates.io.

**Not known.** This repository adds no evidence about the real console. Every check below
compares it with gameboy-python or runs the same test programs with the same rules, so it is
as right as the reference and no more; the reference's README says what that rests on and
what nothing decides (no measurement of its own; no model of the chip below the test programs,
since the gate-level models built on furrtek's schematics are set aside out of respect for his
wishes; games judged against another emulator). Faults put in on purpose go unnoticed where no
check reaches (a cartridge bank bit above 4 MB, one Super Game Boy palette edge), so mistakes of
those two kinds would not be caught; the ladder's fault run misses eight (those two and six
more Super Game Boy faults that `cases-sgb.tsv` catches).

## A short example

Clone the two cores beside this repository (they are path dependencies), then build:

```console
git clone https://github.com/alewman/sm83-rust
git clone https://github.com/alewman/gb-apu-rust
git clone https://github.com/alewman/gameboy-rust && cd gameboy-rust
cargo build --release
target/release/gameboy rom.gb --frames 600                  # run headless, print the serial text
target/release/gameboy cpu_instrs.gb --protocol blargg-serial --max-frames 4000
target/release/gameboy-sgb game.gb --frames 900 --png out.png   # with the Super Game Boy picture
```

As a library (`gameboy-rust = { path = "../gameboy-rust" }` in another crate beside it):

```rust
use gameboy_rust::{load_cartridge, Clock, GameBoy, DMG_B};

fn main() {
    let path = std::env::args().nth(1).expect("usage: example ROM.gb");
    let rom = std::fs::read(path).expect("ROM"); // a game or test program you supply
    let cartridge = load_cartridge(&rom, Clock::Wall).expect("cartridge");
    let mut gb = GameBoy::new(cartridge, DMG_B, None).expect("board"); // None: no boot ROM
    for _ in 0..60 {
        gb.run_frames(1); // to the next VBlank, or 70,224 T with the LCD off
    }
    assert_eq!(gb.hw.ppu.frames, 60);
    assert_eq!(gb.hw.ppu.frame.len(), 160 * 144); // the last finished picture
    let state = gb.save_state(); // the whole console except the cartridge ROM
    gb.run_frames(1);
    gb.load_state(&state).expect("state");
    assert_eq!(gb.hw.ppu.frames, 60); // back where the state was taken
}
```

Boot ROMs are yours to supply: `--boot PATH`, the `GAMEBOY_BOOT_ROM` variable, or a No-Intro
`[BIOS]` set under `GAMEBOY_NOINTRO_DIR` (checked by SHA-256); without one the console starts
in the state the boot ROM leaves. It is a reference board, not a fast one: 600 pictures of a
test program took 2.2 s on one core of a shared Linux machine (2026-12-22). Rust 1.88 or newer.

## How it is tested, and what each test proves

The checks are numbered "rungs", each a script run against gameboy-python, the Python
reference, side by side. They show that this crate is the reference in another language. They
do not show that either matches the console.

| Rung | What runs | Passing shows |
| --- | --- | --- |
| 2, 5, 6 | Test programs and games on both boards, compared once a frame: processor state, time, a checksum of every bus cycle and of the picture; every cartridge type; every machine row | 36, 37 and 64 cases identical |
| 3 | The picture suites (Mealybug Tearoom, the acid tests, Gambatte's 5,005 hardware verdicts) with the reference's rules | 229 cases identical; the same pass lists as the reference (1,695 and 2,894), the same pixels where it misses |
| 4 | Mooneye, blargg, SameSuite, AGE, GBMicrotest and the GB Emulator Shootout list as 1,360 jobs | every result field equal to the reference's |
| 7 | Sound: a checksum of each frame's samples, on both boards | 119 cases identical |
| SGB | The Super Game Boy's picture and state each frame, eight games | 18 cases identical |
| saves | Every case again, saved half way and loaded into a new console | identical to the reference's uninterrupted run |
| faults | One-line faults put into this code on purpose, one at a time | 441 faults; 412 of 412 in the board and cartridge rules by the unit tests (`tests/board.rs`, `huc`, `mbc7`, `mbc6`, `tama5`, `camera`), including the camera's 112 (the 411 of 2026-12-24 plus the MBC30 fault; nine re-anchored after the clippy pass and re-run on 2026-12-28, the rest not run again); the 8 missed are the known MBC5 high-bank bit and 7 Super Game Boy faults the ladder's table set omits (6 of 7 SGB caught on `cases-sgb.tsv`) |

`scripts/ladder.sh` runs them all in order. It last passed on 2026-12-28 at `75a6fb1`, against
gameboy-python `125c71e`; the HuC1, HuC3 and Mani rules rest on documents, the MBC6, MBC7, TAMA5
and camera rules on the reference's documents and readings (no test program checked on them is
known), and the camera was written from our Python alone (`docs/provenance.md`). For rung 4 and
Gambatte's sound tests the reference's own results are those of the first carry's run (the
non-camera code is the same at `561297f`). [docs/status.md](docs/status.md) has every command, count, commit and date.

`cargo test --release` needs no ROMs. The side-by-side rungs (`scripts/lockstep.py`; setup in
docs/status.md) need a clone of the reference with its own Python, the fetched test programs
and your own games and boot ROMs, so they are run by hand; continuous integration runs the
format check, the lints and `cargo test`.

## Where it sits in the family

This is one of a family of emulators that keeps three versions of each part. The Python one is
the specification, where hardware behaviour is defined and corrected; the Rust one (this)
transcribes it line by line and must match it on every bus cycle; the fast one
(gameboy-rust-fast) makes that faster without changing a cycle. So a wrong behaviour found here
is not fixed here: it is reported to gameboy-python with a way to reproduce it, fixed there,
and carried down (a Super Game Boy start-up bug found by this transcription went that way). It
is built on separate cores, each with its own versions. This crate follows gameboy-python
commit `125c71e`; it uses sm83-rust and gb-apu-rust by path, so it builds whatever is checked
out beside it.

## More to read

- [docs/status.md](docs/status.md): every rung with its command and counts, the save states,
  the Super Game Boy, what was found about the reference, what is open.
- [docs/provenance.md](docs/provenance.md): where the code came from, and "Author respect".
- History: [docs/readme-before-2026-12-22.md](docs/readme-before-2026-12-22.md) (the longer
  README this one replaced) and [docs/handoff-brief.md](docs/handoff-brief.md). The console
  itself is described in gameboy-python's `docs/start-here.md` and `docs/sgb.md`.

## Licence and credits

MIT (see [LICENSE](LICENSE)). `src/pixels.rs` is a translation (by way of gameboy-python) of
[docboy](https://github.com/Docheinstein/docboy)'s pixel pipeline and carries its MIT notice.
Nothing third-party is committed: ROMs, boot ROMs and test ROMs are read in place. The Super
Game Boy BIOS's own artwork (default border, built-in palettes) is Nintendo's and is not
reproduced.

The test suites that judge it: Mooneye Test Suite, blargg's test ROMs, Mealybug Tearoom,
the Gambatte hardware tests, SameSuite, AGE, GBMicrotest, dmg-acid2, cgb-acid2, cgb-acid-hell
and the GB Emulator Shootout's method. The behaviour and its sources are gameboy-python's; its
README credits them. What this board inherited from furrtek's lineage through the reference,
and what backs each fact since it was set aside, is in
[docs/provenance.md](docs/provenance.md) "Author respect".
