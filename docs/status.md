<!-- SPDX-License-Identifier: MIT -->
# Status

## The cores of 2026-12-31

**The reference is gameboy-python `7420fa6`** (the code of `56b006f`), with sm83-python `653cbc2` and gb-apu-python `eab13e0`; here
sm83-rust `9e961d4` and gb-apu-rust `7a9c20d`, both beside this repository. **The three move together**:
under the older board the newer CPU core delays a STAT request after the HALT bug, which nothing asks for.

- `src/board.rs`, `bus_read`: the rule for HALT's own second cycle asks for the HALT bug too, since the
  fetch after one now has `idu` 0 (DIE MODEL; whether a console delays a STAT request there is not
  measured). In OAM that fetch harms as a plain read. Two tests in `tests/edges.rs`, one fault.
- CH3 after a trigger and `Wave::byte`: the save state is `GBRUST11`, and `GBRUST10` is refused.
- 21 rows of `scripts/seeded-misses.tsv` moved down a line with their text.

Run on 2026-12-31: `SMOKE=1 JOBS=1 scripts/ladder.sh` passes (fmt, clippy, 521 tests, the 9 HuC, Mani and
MMM01 cases of rung 5, plain and saved at half). In lockstep, plain and saved at half, 53 of 53 cases are
identical: the HALT cases of `cases-rung3.tsv` (11) and `cases-oamdma-cgb.tsv` (4), blargg's halt_bug, and
37 sound cases of `cases-rung7.tsv` with `--audio`. The new fault is caught. `scripts/lockstep.py` refuses a
reference at another commit than `7420fa6`, or with other cores than its two pins.

**The whole ladder, in two halves, same day, the code of `dc84787`:**

| what | result |
|---|---|
| fmt, clippy, `cargo test --release` | clean; 521 pass |
| lockstep, plain and saved at half | cases 36, rung 3 229, rung 5 37, rung 6 64, oamdma 418, SGB 18, rung 7 with `--audio` 119: all identical |
| Gambatte | DMG-08 1,695 of 1,784; CGB-04c 2,894 of 3,221; both pass lists exact |
| Mealybug DMG; CGB-D; CGB C; the other pictures | 24 of 24; 20 of 21; 25 of 28; all exact |
| Gambatte audio | 82 of 87, the reference's list exactly |
| rung 4 | 1,360 reference results, 1,360 here, 0 differ |

Not run: the seeded faults. The first run stopped at the CGB-04c list: NR52's read at double speed (`b4bae2f` here,
`a40583b` there) had swapped a pair of verdicts, `sound/ch2_late_reset_nr52_ds_1a` for `_ds_2b`, on both boards alike, and the
reference's list was the old one. `7420fa6` has the new list; its `src/`, scripts and pinned cores are those of
`56b006f`, so the traces and the suite results made at `56b006f` were taken over under the new name and not made again. The second half
was run with them.

## The reference's mends of 2026-12-30, and its tests

**The reference was gameboy-python `8d68b5d`.** What its 24 commits since `125c71e` change comes
here as four commits of tests and nine of code: a stopped HBlank DMA runs at most the block already due
(`HDMA_STOP_RUNS_DUE`, HYPOTHESIS); the first frame after the LCD goes on is blank (DOC, the
picture only); the registers a DMG 0, a Pocket and a DMG game on a Color find after the boot ROM
(DOC); a title stops at the CGB flag; an image without room for a header, and any wrong option or
file, is refused with one line and exit code 2; an SGB state of another length is refused whole.
The save state is `GBRUST10` (two fields more). Rust 1.88 is the oldest that builds this.
`tests/pins.rs` holds this board to the reference's own hashes.
Run so far, 2026-12-30: 457 tests pass; `scripts/lockstep.py` on 28 made programs over seven
machines (LCD off and on, HBlank DMA stopped at any moment, OAM DMA, timers), 400 slices each:
28 of 28 identical. The whole ladder on `8d68b5d`: see the entry that follows its run.

## The third round of seeded faults (2026-12-31)

Tests only: `src/` is as at `52e5264`. `cargo test --release`: 519 pass and 2 are ignored, on stable
1.99.1 and on 1.88; fmt and clippy clean. The ladder was not run again.

**178 of 200 one-token faults were caught (89.0 %)**, seed 20261231, by the whole suite, control
passed before and after. The list was drawn after the tests and without the 1,123 places of the
earlier lists, on a copy that did not have the MBC30's bank register. The list before it gave 137
of 165 (83.0 %) once the places seen earlier were left out. The two are not strictly the same
measure: places that earlier lists had used up could not be drawn, so part of the difference may
be the draw.

Every fault that a list ever found missed is in `scripts/seeded-misses.tsv`, 270 rows, each with a
verdict. `scripts/seeded_misses.py` says whether every row still stands at its line and column (the
ladder asks) and plants some: of ten drawn with seed 31122026, the five "caught" were caught by the
test their row names, and the five "equivalent" failed no test and changed none of 3,000 boards,
which is no proof.

## MBC30: a ROM bank register of eight bits (2026-12-28)

**The reference was gameboy-python `125c71e`** (one commit on `bd82138`): the MBC3's ROM bank
register is eight bits on an MBC30, which the header does not name; it is taken where the ROM is
over 2 MiB or the RAM over 32 KiB (DOC gb-ctr, "MBC30": 256 ROM banks; homebrew only), else seven
bits as before (`src/cartridge/mod.rs`, `Cartridge::write`; the mask follows from the ROM and RAM
sizes and is not in the save state; `tests/huc.rs`, the reference's four cases
`mbc30_has_a_bank_register_of_eight_bits_*`; `scripts/seeded_faults.py`, the `chip:` fault "MBC30
ROM bank mask seven bits"). The branch is two commits on `3310f93`: `6287f93` the rule, and
`75a6fb1` re-anchors nine `chip:` faults whose lines the clippy pass `3310f93` had moved, which a
full run otherwise reported NOT JUDGED; each of the nine is caught by its chip tests.
**`scripts/ladder.sh` passes at `75a6fb1`**, in WSL (JOBS=5, job-budget slot 0, cpus 0-7): fmt and
clippy clean; `cargo test --release` 358 pass; rung 1 blargg pass; every lockstep table plain and
saved at half identical (smoke 9, cases 36, rung 3 229, rung 5 37, rung 6 64, oamdma 418, SGB 18,
rung 7 with `--audio` 119); Gambatte DMG-08 1,695 of 1,784 and CGB-04c 2,894 of 3,221, both pass
lists exact; Mealybug DMG 24/24, CGB-D 20/21, CGB C 25/28, pictures exact; rung 4: 1,360
reference results vs 1,360 rust results, 0 differ. The two `mbc3-tester` reference traces cached at
`561297f` were set aside and remade at `125c71e` (4 MiB MBC3 ROMs, an MBC30 by the new rule: the
only cached traces the rule moves); they compare identical, and the rest of the cache was kept.
`scripts/seeded_faults.py --only MBC30`: 1 of 1 caught, by three of the four tests. The nine
re-anchored faults were run and caught too; the other 431 faults were not run again.

## An undone window gives back the dots it took (2026-12-26)

**The reference is gameboy-python `bd82138`**: LCDC.5 off just after a CGB window's start gave back a
fixed 3 dots, and what the line's end cut off shortened the next line; now it gives back what the
window took, and nothing goes to the next line (`Ppu::undo_window`, `src/ppu.rs`;
`tests/board.rs`, `an_undone_window_shortens_no_line`, which fails on the code before).
**`scripts/ladder.sh` passes at `c7d324c`**, in a clean clone: every lockstep table plain and saved at
half, with the traces kept from `561297f`, none of which the change moves; Gambatte DMG-08 1,695 of
1,784 and CGB-04c 2,894 of 3,221 (`late_disable_late_scx00_wx10_ds_2` gained), both pass lists exact;
the pictures exact. Rung 4: 1,360 results, made afresh at `bd82138`, 0 differ. The seeded faults were not run again.

## The cartridge carry with the clean camera (2026-12-24)

**The reference is gameboy-python `561297f`** (`join-2026-12-24`, built on `6565960` with the camera
written again from its documents). The first seven points are the commits `b8b19ad` to `8cd9b7a`
of the first carry, transcribed from the old branch's `6bd439c`, `bc87676`, `545283d`, `cdbc512`
and `6565960`; the clean branch carries the same non-camera rules (its `e2e9b84`, `bdee5f9`,
`bdb06b3`, `8214efe`, `6d03904`, `4974d63`, `9d98a3b`, `0842d10`), and its source differs from the
old branch only in the camera, `set_phi`, the camera's class name, the `$FC` header comment and
other comments. The camera (`src/cartridge/camera.rs`, `tests/camera.rs`) is transcribed only from
`src/gameboy_python/cartridge/camera.py` and `tests/test_camera.py` at `561297f`; the clean-camera
hand-off's section 0 rules were kept (see `docs/provenance.md`). Its rules and tags are the
reference's (`docs/cartridge.md` "The Camera"); the RAM is always 128 KiB whatever the header says;
`set_phi` on the connector is called by the board when the speed switches. Commits, one per point:
`b8b19ad` (DMA), `90a3f9e` (`run_frames`), `e9cc6af` (images and MMM01), `d920ade` (MBC3 trailers
and `load_ram`), `1e4265d` (MBC7), `4f65031` (MBC6), `8cd9b7a` (TAMA5), `5fa06eb` (the camera, its
tests and its 112 `camera:` faults), `73d8d15` (state format `GBRUST08`), `7d80876` (rung 5 cases
and the shooting input), `08bf399` and `e96dde8` (the other chip faults, a TAMA5 load test, two
MBC6/TAMA5 tests), `57e89f5` (the camera's state tests compare Debug), and the docs commit. The
state is `GBRUST08` (`GBRUST07` and earlier are refused, no migration) and a state with trailing
bytes is refused; `save_ram(t)` and `load_ram(data, t)` take the board's time; the four chips are
`Mapper` variants.

`FAULTS=1 scripts/ladder.sh` passed at `57e89f5` (JOBS=5, job-budget slot 1, cpus 8-15, log in
scratch, not committed):

| Check | Count |
| --- | --- |
| `cargo test --release` | 353 pass: 9 board, 150 camera, 2 command line, 82 HuC, 24 MBC6, 27 MBC7, 22 SGB, 37 TAMA5 |
| Lockstep, plain and with `--save-at-half` | every case identical: cases 36, rung 3 229, rung 5 37, rung 6 64, oamdma 418, SGB 18, rung 7 with `--audio` 119 (921 + 921) |
| ... the 9 new cases in `cases-rung5.tsv` | the three cameras, a camera shooting case (`--boot real`, 2,090 slices, A at 1040, 1210, 1380, 1460, 1580, 1750 and 1870, released 6 slices later; final RAM and save SHA-1 `f0c2c00329cc1ab962a1b70f0f5494589141fdab`), the TAMA5 game, the MBC6 game and the three MBC7 games, with `inputs/poke.txt`; no extra input file was needed. On the picture at 3600 the cameras show their title screens (seen on the reference for Game Boy Camera and Pocket Camera; Gold has Game Boy Camera's digest) |
| Gambatte | DMG-08 1,695 of 1,784 and CGB-04c 2,893 of 3,221, both pass lists exact; audio, the reference's list exactly |
| Mealybug and the pictures | DMG 24 of 24, CGB-D 20 of 21, CGB C 25 of 28, the rest exact |
| Rung 4 | 1,360 reference results, 1,360 rust results, 0 differ (reference results and audio list kept from the first carry's fresh 52a91e9 run: the non-camera code is the same at 561297f) |
| Seeded faults, `chip:` (judged by `tests/board.rs`, `huc`, `mbc7`, `mbc6`, `tama5`, `camera`) | 411 of 411 caught: the 85 of 2026-12-23, the camera's 112 and 214 others (the board and cartridge rules of the carry, the `$FC` header type and the new chips' state fields) |
| Seeded faults, the older lockstep ones | 29 judged by the lockstep: 21 caught, 8 missed (the known MBC5 ROM bank bit 8 and the 7 SGB faults, whose table `cases-sgb.tsv` the ladder's `FAULTS=1` does not pass). All 440 judged: 432 caught, 0 unjudged |

**The camera's seeded faults.** 112: 99 rules of `camera.rs` and its 13 state fields (`#[serde(skip)]`
each). The first run caught 106 of 112: two faults were equivalent as written (a clamp on negative
signals is applied before the weight, so only an extracting edge reaches it; the `taken` buffer is
replaced by `start()`), and four state fields (`ram_open`, `select`, `stored`, `light`) went
unseen because serde omits a skipped field from both sides' JSON and both states' bytes; the state
tests now compare the chip's Debug, as the other chips' state tests do (`57e89f5`). The two faults
were replaced (an edge held at zero, a short dither buffer; both caught) and the 13 state faults are
caught.

**The eight dumps' digests at `561297f`** (real boot ROM, no input, checkpoints 600, 960, 1500,
2400, 3600; measured on gameboy-python `561297f` and matched on this board with `gbcheck`):
Game Boy Camera (USA, Europe) `b15161f6 6c4f12f3 6c4f12f3 6c4f12f3 00e7a346`; Game Boy Camera Gold
the same; Pocket Camera (Japan) (Rev 1) `b15161f6 daed2258 acd8305f 06cd70c8 daed2258`; Net de Get
(MBC6) `fcaca68a ff24dc9b 077faab1 22c5e5c8 794ce844`; Command Master (MBC7) `db1ebf21` at all
five; Kirby - Tilt 'n' Tumble (MBC7) `4463edfa` at all five; Korokoro Kirby (MBC7) `cbfb5e68` at
all five; Game de Hakken!! Tamagotchi (TAMA5) `66b218a8 872756bf 2a3e024b 2cdd62f3 4af250e1`.
The three cameras' rows are new: the camera's picture changed with the clean camera (Game Boy
Camera and Gold at 3600 only; Pocket Camera at 960, 1500, 2400 and 3600); at 600 the picture is
the white frame (LCD off), so those values are section 6's. The five other dumps are section 6's.
The shooting case's final RAM and save SHA-1 at `561297f` is
`f0c2c00329cc1ab962a1b70f0f5494589141fdab` (128 KiB), the same in the reference, on this board
(`gbcheck`: RAM, save and picture `5b1187da`), and so in the lockstep case whose 2,090 slices are
identical to the reference's.

**Reference results set aside and remade at `561297f`.** The four camera traces of
`external/refcache` (`cam/game-boy-camera`, `cam/game-boy-camera-gold`, `cam/pocket-camera` at
3600 slices and `cam/game-boy-camera-shoot` at 2090), made at `52a91e9`, were set aside (in
scratch) and remade by the ladder at `561297f`. The other cached traces were kept: the non-camera
rules are the same at `561297f`, and rung 3 (229 of 229) and the five non-camera dumps confirm it.
`external/suite-ref/suite-ref.jsonl` and `audio-ref.txt` were made fresh at `52a91e9` by the first
carry and kept.

## HuC1, HuC3, Mani's menus and the MMM01 (2026-12-23)

**The reference is gameboy-python `9e224b9`**, whose code is `228975f`'s. Carried from it, line by
line: `cartridge/huc.py` (`src/cartridge/huc.rs`), the header checksum asked of a HuC1 or HuC3,
type $11 in the last 32 KiB's header beside an MBC1 as an MMM01, the MMM01's masks, lower bank and
RAM bank in mode 0, the clock caught up before a save, the HuC3's 140 bytes after the RAM, and the
command line's reading of a zip. The evidence for each rule is in the reference's
`docs/cartridge.md`; none of it was measured, there or here.

**Nothing else waits between `b298d24` and `9e224b9`.** The 12 commits change, beside documents,
only `cartridge/`, `__main__.py` and `frontend.py` (the zip, the clock before a save), a docstring
in `scripts/compat_sweep.py`, one file mode in `scripts/fetch_references.py`, and tests. No file of
the board, the PPU, the DMA, the timer, the machines or the sound changed. Still not carried, from
before: the Mega Duck row (`b7bca77`).

**Different from the reference, on purpose.** `save_ram(t)` and `load_ram(data, t)` take the board's
time, so `save_ram` does the reference's `tick_to` itself. The chips are variants of the `Mapper`
enum and not classes. The save state is this board's own: its header is `GBRUST06`, because the
chips are in it and because an older state's MMM01 mask would decode and map the wrong banks; a
state with an older header, or of another cartridge chip, is refused.

`scripts/ladder.sh` runs the rungs below in order and stops at the first that fails (`SMOKE=1`:
only the HuC, Mani and MMM01 cases; `FAULTS=1`: the seeded faults as well). At `4faa597`:

| Check | Count |
| --- | --- |
| `cargo test --release` | 73 pass: 46 in `tests/huc.rs` (the reference's 43 and three of the state's own), 22 SGB, 3 board, 2 command line. One more since, for a fault that got through |
| Lockstep, plain and with `--save-at-half` | every case identical: cases 36, rung 3 229, rung 5 28, rung 6 64, oamdma 418, SGB 18, rung 7 with `--audio` 119 |
| ... of them the new ones in `cases-rung5.tsv` | HuC1 2, HuC3 2, a Mani menu with its first and with its third game chosen, Taito Variety Pack (MMM01). Momotarou Collection 2 (MMM01) was there already, and its trace changed with the correction. The first Momotarou Collection, filed under `mmm01` too, is dumped as an MBC1. All of these reach a chosen game (seen on the picture) |
| Gambatte | 1,695 of 1,784 and 2,892 of 3,221, both pass lists exact; audio, the reference's list exactly |
| Mealybug and the pictures | DMG 24 of 24, CGB-D 20 of 21, CGB C 25 of 28, the rest exact |
| Rung 4 | 1,360 jobs, 0 differ |
| Seeded faults, `chip:` (judged by `tests/huc.rs`) | 85 of 85 caught at `ae14e64`. The first run, at `4faa597`, missed four: a HuC1 infrared write that also reached the RAM (the reference's own test cannot see it: it ends by writing the 0 it looks for) and three fields left out of the state (the test read both sides through serde) |
| Seeded faults, the older ones | The three `cart:` ones over the five tables: 2 caught, 1 missed as before (MBC5's ROM bank bit 8). The other 26 were not rerun here: no file they change has changed since `e7c3d44` |

The reference's traces are the ones kept for `b298d24`, except the MMM01s' and the new cases',
made at `9e224b9`. Its rung 4 and Gambatte audio results are still those of 2026-11-26 (`3d1d93e`).

A scratch comparison outside the repository sent the same random reads, writes, saves and power-ons
to the reference's classes and to this crate: a million operations on each of nine images (HuC1,
HuC3, MMM01, a Mani menu; with and without RAM), through 49 state files each, 0 answers differ.

## Checked 2026-12-22 (documentation pass, at `20c9b27`)

- `cargo test --release`: 25 tests pass (3 in `tests/board.rs`, 22 in `tests/sgb.rs`; one
  documentation test is ignored; rustc 1.93.1), rerun today with sm83-rust and gb-apu-rust at
  their mains beside it. `cargo build --release`, then `gameboy cpu_instrs.gb --protocol
  blargg-serial --max-frames 4000` ("Passed", 3,191 frames), `gameboy` on dmg-acid2 for 600
  frames (2.2 s), `gameboy-sgb ... --png` and the README's library example were run today.
- No side-by-side rung was rerun. `git diff e7c3d44 20c9b27 -- src tests scripts Cargo.toml`
  is empty; `e7c3d44` changed `scripts/seeded_faults.py` and this file after the runs at
  `5ad80b3` recorded below.
- The reference is gameboy-python `b298d24` (named here, not tagged: the last tag is
  `gameboy-rust-pin-4`). gameboy-python's `main` has two commits after it, its README's lineage
  line and one line of its fetch script, so nothing waits to be carried down from them. Not
  carried: the reference's Mega Duck row (`b7bca77`, 2026-12-02), which is in `b298d24` but has
  no row in `src/machines.rs`.
- Rung 4 (the 1,360 suite jobs) was last run on 2026-12-02 and compares with reference results
  of 2026-11-26 (gameboy-python `3d1d93e`); it has not been run against `b298d24`.
- The cores are path dependencies (`../sm83-rust`, `../gb-apu-rust`), so no commit of theirs is
  fixed by this repository. The two comments above those lines in `Cargo.toml` name old
  commits (sm83-python `95f2b8b`, gb-apu-python `a98fb94`); the cores now follow `40c387f` and
  `37973e9`.
- Downstream: gameboy-rust-fast forks this repository and merges from it.
- Branches: `main`; `author-respect` and `author-respect-carry` (both merged, kept);
  `docs-2026-12-22`.
- There was no `scripts/ladder.sh` here on that day: the gate is `scripts/lockstep.py` over the case tables,
  the suite scripts and `scripts/seeded_faults.py` (commands under "Rungs" and "The gate").
- Since 2026-12-23 `gameboy --help` prints the usage and exits 0, and a call without a ROM
  prints it on stderr and exits 2 (`tests/cli.rs`, two tests, so the suite is now 27); both used
  to stop with a panic. `scripts/seeded_faults.py` now fails when a fault's text has moved or a fault does not build;
  it used to leave such a fault out of its count and pass.

## The runs

**2026-12-09: the reference is gameboy-python `b298d24`** (its SGB rows' skip-boot hand-off and
the SGB2's boot-disable value; below, "SGB rows and the link, 2026-12-09"); rungs 3, 5, 6 (with
the 16 new Mooneye S rows), 7 `--audio`, oamdma, SGB and `cases.tsv` were rerun against it at
`5ad80b3`, plain and saved, all identical; rung 4 (the suite jobs) was not.

Every rung passes; all of them were rerun on 2026-12-02 after gb-apu-rust's AGB carry (below,
"AGB-carry rerun"). The ladder was rerun on 2026-11-12 against the new reference pin, at
`e31d681`; rung 4 on 2026-11-13; the Super Game Boy row (below) and every gate table again on
2026-11-13 at `518eeb0`, and again with the SGB border fade at `f7a9b78`. Reference:
gameboy-python at tag `gameboy-rust-pin-2` (`47a97e6`) for the board; the clone is now checked
out at master `ac01aff`, which is `gameboy-rust-pin-3` (`c5e9568`: pin-2 plus `sgb.py`, comments
(`2b0b40f`) and a new PNG helper (`image.rgb24_png_bytes`)) plus the border fade, whose `src`
change is `sgb.py` alone (`git diff c5e9568 ac01aff -- src`), so the board's reference traces
cached at the pin stay valid (checked: every table identical again); the 17 SGB traces of
pin-3 were set aside in `external/old/refcache-sgb-pin3` and regenerated. **Since the history
reset of 2026-11-19** (see the README) the reference is gameboy-python tag
`gameboy-rust-pin-4`, commit `030d3a7`, a single commit whose tree is exactly `ac01aff`'s;
the hashes in this file are from before the reset and name the same trees. **Since 2026-11-26**
the clone is at gameboy-python `3d1d93e` (pin-4 plus the author-respect change: dmg-sim's
quickboot removed, comments re-cited; `git diff 030d3a7 3d1d93e -- src` touches no hardware
behaviour), and every rung was rerun against it (below, "Carry-down rerun"). Cloned to
`external/gameboy-python` (not committed); its interpreter is `external/venv` (PyPy 3.11 with
sm83-python `1f312fa` and gb-apu-python `d4393c6`, gameboy-python editable from the clone;
until 2026-11-22 `95f2b8b` and `f0a7f48`, the same trees before those repositories' history
rewrites of 2026-11-21, which took them off every branch).
The crate was built from [handoff-brief.md](handoff-brief.md) (historical).

At `f7a9b78`: `cargo test --release` 25 pass (3 board, 22 SGB), `cargo fmt --check` and `cargo
clippy --release --all-targets -- -D warnings -W clippy::needless_range_loop` (stable toolchain
clippy) clean.

## Copyleft clean-up (2026-11-12)

gameboy-python's licence audit found two pieces that had come from Gambatte's GPL-2 source and
replaced them (its docs/validation.md "Copyleft clean-up (2026-11-12)", commit `47a97e6`). This
board carried the same code and now transcribes the replacements: the CGB OAM-DMA conflict rules
(`board.rs`: SameBoy's bus model plus the `oamdma_src*_busypush*/busypop*` verdict fits; the
Gambatte-derived `DmaKind` table is gone) and `gameboy-suite`'s Gambatte reader (digit glyphs and
CGB colours read from `tests/data/`, copies of the tables gameboy-python learned from the tests
themselves; an RGB555 word not in the table matches no colour). The window-undo comment in
`ppu.rs` now says the idea was first read in Gambatte's source and the dots are fitted. Gambatte's
test ROMs and their hardware verdicts remain the judge; nothing under its `libgambatte/` or
`testrunner.cpp` was read for this. Pin-2 also brought the CPU CGB C row (`cgb-c`), the CGB D/E
line-153 shift, and the SCY/palette revision fields, transcribed from `git diff
gameboy-rust-pin-1 gameboy-rust-pin-2 -- src`.

## Rungs

| Rung | Result | Command |
| --- | --- | --- |
| 1 | blargg `cpu_instrs` 01-11 pass natively (and the combined ROM, 3,191 frames) | see below |
| 2 | Lockstep gate built: 36 of 36 cases identical (23 test-ROM cases incl. real DMG and CGB boot, 13 commercial dumps on DMG and CGB, 1,200-1,800 slices each, with `scripts/inputs/poke.txt`), APU register values included | `python3 scripts/lockstep.py --reference-cache external/refcache` |
| 3 | Mealybug DMG 24 of 24 pixel-exact; CGB-D 20 of 21 exact, the 21st (`m3_lcdc_obj_size_change_scx`, 15 pixels: the reference's documented photo match) differing by the same 15 pixels on the reference; CPU CGB C (`--revision cgb_c`, `cgb-c` row) 24 of 27 exact, the three the reference leaves open differing by its pixel counts (`m3_lcdc_obj_size_change_scx` 15, `m3_lcdc_tile_sel_change2` and `m3_lcdc_tile_sel_win_change2` 166 each); cgb-acid-hell, cgb-acid2, dmg-acid2, halt_bug, strikethrough exact. Gambatte from skip-boot: DMG-08 1,695 of 1,784 and CGB-04c on `cgb-c` (`--cgb --machine cgb-c`) 2,892 of 3,221, both the reference's `tests/gambatte_*_pass.txt` exactly. Lockstep: `cases-rung3.tsv` 229 of 229 identical (all Mealybug DMG and CGB-D from the real boot ROMs, acid pictures, every 20th/30th Gambatte listed ROM); `cases-oamdma-cgb.tsv` 418 of 418 (every Gambatte oamdma ROM with a CGB-04c verdict, on `cgb-c`: the rewritten DMA conflict rules) | `gameboy-suite pictures`, `gameboy-suite mealybug-dmg`, `gameboy-suite cgb-pictures`, `gameboy-suite cgb-pictures --revision cgb_c`, `gameboy-suite gambatte [--cgb --machine cgb-c] --skip-boot --write F` and diff with `external/gameboy-python/tests/gambatte_*_pass.txt`; `lockstep.py --cases scripts/cases-rung3.tsv`, `--cases scripts/cases-oamdma-cgb.tsv` |
| 4 | 1,360 suite jobs (2026-11-26 at gameboy-python `3d1d93e`, 0 differ; until then 1,379, with the 19 `mooneye-dmg-quick/*` jobs, which went with dmg-sim; rerun at pin-2 on 2026-11-13: the same jobs, 0 differ), every result field identical on both boards (verdict, text, B-L registers, T-cycles, frames; shootout verdict and measured startup time): Mooneye acceptance/emulator-only/misc on DMG-B and CGB E (111 each: 94 and 87 pass), misc from the real CGB boot ROM, the boot_* ROMs from the real DMG/MGB/DMG-0 boot ROMs (and dmg-sim's quickboot until 2026-11-26); blargg 47 of 49 (cpu_instrs, instr_timing, mem_timing, mem_timing-2, oam_bug, interrupt_time, dmg_sound, cgb_sound); SameSuite + AGE on CGB 78 of 125 and DMG 11 of 125; GBMicrotest 481 of 513 (= the reference's list); GB Emulator Shootout 257 PASS (pin-1: 256; daid `ppu_scanline_bgp` on GBC now passes, as the reference's CGB line-153 change says it should) | `external/venv/bin/python scripts/suite_jobs.py --out external/rung4-pin2/suite-jobs.jsonl`; `target/release/gameboy-jobs external/rung4-pin2/suite-jobs.jsonl --out external/rung4-pin2/suite-rust.jsonl`; `external/venv/bin/python scripts/suite_ref.py external/rung4-pin2/suite-jobs.jsonl --out external/rung4-pin2/suite-ref.jsonl --jobs 9` (about 90 min); `python3 scripts/suite_compare.py external/rung4-pin2/suite-ref.jsonl external/rung4-pin2/suite-rust.jsonl` |
| 5 | Every board class under the gate on a dump that uses it: `cases-rung5.tsv` 21 of 21 identical (ROM-only, MBC1, MBC1+RAM+battery, MBC1M multicart x2, MBC2, MBC3+RAM+battery, MBC3+timer x3 incl. CGB, MBC30, MBC5, MBC5+rumble, MMM01 x2; rtc3test basic/range/sub-second and mbc3-tester on DMG and CGB). The MBC3 clock runs on board time on both sides. (No No-Intro dump uses ROM+RAM, $08/$09.) Dumps found by `scripts/mapper_dumps.py` | `lockstep.py --cases scripts/cases-rung5.tsv` |
| 6 | Every row of `machines.py` under the gate: `cases-rung6.tsv` 48 of 48 identical (DMG-0/A/B/C and MGB from their real boot ROMs, SGB/SGB2 from skip-boot, CGB; dmg-acid2, boot_regs, boot_hwio, stat_irq_blocking, oam_bug 5, Tetris; CPU CGB C: Tetris and stat_irq_blocking from the real boot ROM, Mealybug m3_scy/bgp/obp0_change, Gambatte ly0 lycint152 x3). Save states (`src/state.rs`, the reference has none): the round trip (save half way, load into a new console, go on) identical to the reference's uninterrupted trace on every case of `cases.tsv`, `cases-rung5.tsv` and `cases-rung6.tsv` (105 of 105; with the APU in the state since 2026-11-13, every table: 871 of 871, see "Save states"); `tests/board.rs` checks it without ROMs | `lockstep.py --cases scripts/cases-rung6.tsv`; add `--save-at-half` for the round trip |
| 7 | gb-apu-rust adopted (by path, 0c2c240). APU register reads and writes are in every gate comparison (all case tables above, identical). `cases-rung7.tsv` with `--extra=--audio` (a CRC of each slice's 44.1 kHz samples, `apu.capture`): 119 of 119 identical (blargg dmg_sound and cgb_sound singles, SameSuite apu, every 12th Gambatte outaudio ROM from the real boot ROM, the 13 game cases). Gambatte audio (`gameboy-suite gambatte-audio`, real DMG boot ROM, `APU.audible()` in the last of 15 frames): 82 of 87 agree with the DMG-08, the same 82 as the reference at the pin (its committed `tests/gambatte_audio_pass.txt` has 76: stale by 6). blargg dmg_sound/cgb_sound verdicts are in rung 4's jobs, identical | `lockstep.py --cases scripts/cases-rung7.tsv --extra=--audio`; `gameboy-suite gambatte-audio --write F` and diff with the reference's `scripts/gambatte_audio.py --write` |
| SGB | `src/sgb.rs`, the transcription of the reference's HLE Super Game Boy (`sgb.py` at `ac01aff`: pin-3 `c5e9568` plus the BIOS's border fade, which fits the real BIOS's measured palette writes, 0 exceptions in five games: gameboy-python docs/validation.md "Super Game Boy, the border fade"), under the gate: with `--sgb` both trace tools attach it, send the inputs to its pad and add `sgb=PIC/STATE` to each slice (CRC-32 of `render()`'s 256 x 224 words and of `save_state()`'s blob). `cases-sgb.tsv` 18 of 18 identical (22,800 slices): the eight games the reference validated against the real BIOS (Donkey Kong, Kirby's Dream Land 2, Pokemon Red, Pokemon Yellow, Link's Awakening DX, Wario Land II, Mario's Picross, Tetris DX), 1,500 slices each from the SGB boot ROM (every border is sent by about frame 780: Tetris DX's is the last), Donkey Kong on SGB2 from its boot ROM, and all eight from skip-boot (Pokemon Red 900 slices, Donkey Kong and Mario's Picross 1,200, the rest 1,500: every one loads its border), and Donkey Kong skip-boot for 300 slices, whose `--save-at-half` save (slice 150) falls at fade tick 25 of its first border, the new border still pending. Save/load round trip on the table 18 of 18; three of the saves fall inside a fade (that one, and Mario's Picross's second border: tick 65, fading in, from the boot ROM; tick 22, fading out, from skip-boot). The fades run about 150 slices from the PCT_TRN (e.g. Donkey Kong skip-boot slices 89-258). PNGs from `gameboy-sgb` and the reference's `scripts/sgb_picture.py`: pixel-identical on all five compared at pin-3 (Donkey Kong skip-boot 600 = the reference test's SHA-1 `0cf50643...`, rechecked with the fade; Pokemon Red 900, Kirby 2 1200, Tetris DX 1000, Link's Awakening DX 800 from the boot ROM). Seeded one-line faults in `sgb.rs`, over `cases-sgb.tsv`: 6 of 7 caught (first screen line 18 cases, VRAM transfer delay 18, border palette bits 18, PAL_SET shared colour 0 8, fade delay 4 -> 3 frames 18, fade-in `min(c, tick - 37)` -> `tick - 38` 18); MISSED: ATTR_BLK's inside-only edge palette (`inside_pal -> outside_pal`): none of the cases sends an inside-only block whose outside palette differs; `tests/sgb.rs` `attr_blk_inside_edge_outside_and_the_exception` fails on it | `lockstep.py --cases scripts/cases-sgb.tsv [--save-at-half]`; `gameboy-sgb ROM --boot mame --frames N --png F`; `seeded_faults.py --cases scripts/cases-sgb.tsv --only sgb:` |
| faults | 17 of 18 seeded one-line faults caught over `cases.tsv`, `cases-rung3/5/6.tsv` and `cases-targeted.tsv` (168 cases: Mooneye mbc/timer/oam_dma/ppu, GBMicrotest vblank/lyc/win/dma, all identical on the true board): PPU (OAM scan height, first-object discount, mode-0 read lag, VBlank IF lateness, HBlank IRQ lead), pixels (DMG BGP glitch, CGB register delay, window row counter), DMA (start delay, length, bus conflict), timer (TAC=01 bit, reload-cycle write, DIV-write edge), cartridge (MBC1 bank 0, MBC3 RTC carry), serial clock bit. MISSED: MBC5 ROM bank bit 8 (no case reads banks 256+ differently: Mooneye `mbc5/rom_64Mb` passes with the bit stuck at 0, on both boards; a >4 MB MBC5 dump case would close it). Two first-draft mutants were equivalent and were replaced (LY=LYC compare at line 153 `dot < 8 -> 12`, masked by `lyc_match`; the timing PPU's `window_line`, written but never read here or in the reference) | `python3 scripts/seeded_faults.py --cases scripts/cases.tsv --cases scripts/cases-rung3.tsv --cases scripts/cases-rung5.tsv --cases scripts/cases-rung6.tsv --cases scripts/cases-targeted.tsv` (worktree at external/faults-tree) |

Setup, once (the reference repositories beside this one). The test ROMs are the ones the
reference's `scripts/fetch_references.py` puts in its `tests/test_roms/`; the case tables and
`gameboy-suite` read them in place, by default from `external/gameboy-python/tests/test_roms`
and No-Intro dumps from `$NO_INTRO_DIR`: set `GBTR`, `MTS` and `NOINTRO` to move them.

```sh
git clone ../gameboy-python external/gameboy-python && git -C external/gameboy-python checkout 9e224b9
pypy3 -m venv external/venv
external/venv/bin/pip install \
    "git+https://github.com/alewman/sm83-python@1f312fa3c9e60c2fc43d7044ddf2a95219d0d36b" \
    "git+https://github.com/alewman/gb-apu-python@d4393c6af0d634e637ff63a421278fd0c6b6700f"
external/venv/bin/pip install --no-deps -e external/gameboy-python
# rung 1
B=${GBTR:-external/gameboy-python/tests/test_roms/gbtr}/blargg
for f in $B/cpu_instrs/individual/*.gb; do target/release/gameboy $f --protocol blargg-serial --max-frames 2000; done
```

## AGB-carry rerun (2026-12-02)

gb-apu-rust took gb-apu-python's clean-room AGB row (`bdf9acb`), which changed the APU's state
and so this board's save-state header (`cecd8ff`, `GBRUST05`); until now that was gated only by
`cargo test` and two `--save-at-half` tables. Every gate below ran at `80f680e` (= `cecd8ff`'s
code; a Cargo.toml comment since) with gb-apu-rust `f5994ef` (= `bdf9acb`'s code; its own ladder
passes in full, 31 of 31 faults) and sm83-rust `bd4573c`, against gameboy-python `3d1d93e` and
the reference traces in `external/refcache` (regenerated at `3d1d93e` on 2026-11-26). CPUs 24-31
(`nice taskset -c 24-31`), 8 jobs; logs in `external/gate-2026-12-02/` (not committed).

- Lockstep, plain and `--save-at-half`, every table identical: cases 36, rung 3 229, rung 5 21,
  rung 6 48, oamdma 418, SGB 18, rung 7 with `--audio` 119 (889 + 889).
- Gambatte from skip-boot: DMG-08 1,695 of 1,784 and CGB-04c on `cgb-c` 2,892 of 3,221, both
  exactly the reference's pass lists. Gambatte audio: 82 of 87, the list identical to the
  reference's `gambatte_audio.py` output of 2026-11-26.
- Mealybug DMG 24 of 24 (0 pixels differ); CGB-D 20 of 21; CGB C 25 of 28 (as before; the misses
  are the reference's own); `gameboy-suite pictures` all exact.
- Rung 4: 1,360 jobs, 0 differ. The jobs file was regenerated and equals 2026-11-26's apart from
  the checkout path; the reference's results are 2026-11-26's
  (`external/carry-2026-11-26/suite-ref.jsonl`, the same reference `3d1d93e`), not rerun.
- `cargo test --release` 25 pass; `cargo fmt --check` clean; rustup stable clippy 0.1.99 with
  `-D warnings -W clippy::needless_range_loop` clean.
- Seeded faults: the board's 18 over `cases.tsv`, `cases-rung3/5/6.tsv` and `cases-targeted.tsv`
  (168 cases): **17 of 18 caught**, the same as before; still missed: MBC5 ROM bank bit 8 (no case
  reads banks 256 and up). The SGB's 7 over `cases-sgb.tsv`: **6 of 7 caught**, the same as
  before; still missed: ATTR_BLK's inside-only edge palette (`tests/sgb.rs` catches it). (A run
  without `--only` also tries the 7 SGB faults on the DMG/CGB tables, which never attach an SGB:
  its summary reads "17 of 25"; the SGB faults are judged on `cases-sgb.tsv` only.) No fault
  touches the APU: gb-apu-rust's own 31 cover it.

## Carry-down rerun (2026-11-26)

These are the rungs at `cd31eff` (the quick boot removed) against gameboy-python `3d1d93e`. The
reference traces were regenerated into an empty `external/refcache`, and the old ones were set aside
in `external/old/refcache-pin4-030d3a7`. The runs used CPUs 16-23 (`taskset -c 16-23`) with 4 jobs,
at load averages of 12-25 on 32 cores. sm83-rust was at `70f7ed5` and gb-apu-rust at main `f662a29`
(clones beside a worktree), because the gb-apu-rust checkout was on another session's branch.

- Rung 1: `cpu_instrs` 11 of 11, and the combined ROM passes.
- Lockstep, plain and `--save-at-half`, every table identical: cases 36, rung 3 229, rung 5 21,
  rung 6 48, oamdma 418, SGB 18, and rung 7 with `--audio` 119.
- All 889 regenerated reference traces are byte-identical to the pin-4 cache.
- Gambatte: DMG-08 1,695 of 1,784 and CGB-04c 2,892 of 3,221, both exactly the reference's pass
  lists. Gambatte audio: 82, identical to the reference's `gambatte_audio.py`.
- Mealybug DMG 24 of 24. CGB-D 20 of 21. CGB C 25 of 28 (with cgb-acid-hell). The pictures are
  exact.
- Rung 4: 1,360 jobs, 0 differ (outputs in `external/carry-2026-11-26/`). The reference's 1,360
  results equal pin-2's on every job that remains.

The seeded faults were not rerun: the change touches no line that a fault mutates. (`cf927a5`, a
comment, came after the runs.) `cargo test --release` gives 25 pass. `cargo fmt --check` is clean, and so is
stable clippy (1.99) with `-D warnings`.

## Super Game Boy

`src/sgb.rs` transcribes `sgb.py` line by line (docs/sgb.md in the reference is the guide). The
board owns the unit: `Hw::sgb: Option<Box<SuperGameBoy>>`, `None` unless `GameBoy::attach_sgb`
is called on an `sgb`/`sgb2` row; it is serde, so it is part of the board's save state
(header `GBRUST04` since the border fade grew the unit, `GBRUST03` states refused; `GBRUST05`
since gb-apu-rust's state gained the AGB wave banks, `GBRUST04` states refused). The
fade runs on the board's clock `t`, which reaches the unit as `Icd::t` (commands) and as an
argument (`lcd_frame`, `run_fade`, `render`, `save_state`); `render` and `save_state` take the
fade's due steps first, as the reference's do, so they take `&mut self`, and
`GameBoy::sgb_render` / `sgb_save_state` pass the board's `t`. The reference's three callbacks are board calls: a P1 write is
`Hw::joypad_write` (`Joypad::write_select`, then `SuperGameBoy::p1_write`, then
`Joypad::fell`: the order of the reference's `Joypad.write` with `on_write`), and the PPU,
with `taps` set, queues `Tap::Line(ly, shades)` / `Tap::Frame` where the reference calls
`line_out` / `frame_start`; `Hw::sgb_taps` hands them over right after each PPU tick. With no
SGB attached the PPU queues nothing and the P1 write is the old one: every DMG/CGB table is
unchanged (cases 36, rung 3 229, rung 5 21, rung 6 48, oamdma 418, rung 7 `--audio` 119, each
also with `--save-at-half`: 871 + 871 identical). The reference traces of `cases.tsv` were also
regenerated from the `a8bdf5e` clone (`external/refcache-sgbhle`): byte-identical to the
pin-2 cache. With the fade (`f7a9b78`), every table plain once more: cases 36, rung 3 229, rung 5
21, rung 6 48, oamdma 418, rung 7 `--audio` 119, all identical; the regenerated SGB reference
traces differ from pin-3's only in their `sgb=` fields.

The SGB boot ROM is bring-your-own: the case table uses `$SGBBOOT` / `$SGB2BOOT`, which
`lockstep.py` finds as MAME's `sns_rom_sgb.zip` / `sns_rom_sgb2.zip` in `$MAME_ROMPATH`; the
games come from `$NOINTRO` (`NO_INTRO_DIR`).

## SGB rows and the link, 2026-12-09

gameboy-python `b298d24` gives the `sgb`/`sgb2` rows their own skip-boot state (the SGB boot
ROM's hand-off: A=$01 (SGB2 $FF), F=0, DIV's phase $D844, the LCD at line 153 dot 140, the
sound's channel 1 off, BGP $FC; the reference's skip_boot `_skip_boot_sgb`, DOC/TEST ROM:
Mooneye's boot_regs-sgb/-sgb2, boot_hwio-S) and the SGB2's boot-disable value $FF. Carried down
in `5ad80b3` (`Board::skip_boot_sgb`, `machines.rs`, `boot.rs`'s two No-Intro SGB-CPU sets by
SHA-256). The same commit adds `src/link.rs`: a `Link` trait object on `Hw`, called where the
reference calls a host's `joypad.on_write`, `ppu.line_out` and `ppu.frame_start` (P1 writes
before the interrupt check; the line and frame taps after each PPU tick), so an embedding board
can be the Game Boy's other side; snes-rust's ICD2 (`sgb.rs`) is the one user. With no link
attached nothing changes (every table identical, below).

Rows: `cases-rung6.tsv` gains Mooneye's S tests on both rows, 16 cases (boot_div-S, boot_div2-S,
boot_hwio-S, boot_regs-sgb/-sgb2 from the real SGB/SGB2 boot ROMs and from skip-boot). The
reference's SGB traces were set aside (`external/old/refcache-pre-b298d24`, 26 files) and
regenerated. Results at `5ad80b3` against `b298d24` (`lockstep.py --cases ...`, each also
`--save-at-half`): rung 6 64 of 64, SGB 18 of 18, `cases.tsv` 36, rung 5 21, rung 3 229, oamdma
418, rung 7 `--audio` 119, all identical (`external/gate-b298d24-*.log`); 10 non-SGB reference
traces regenerated at `b298d24` byte-identical to the cache. On this board directly, the 8 S
tests pass from the real boot ROMs; from skip-boot boot_hwio-S and boot_regs pass and the two
boot_div tests fail, as on the reference (skip-boot starts at the hand-off's DIV phase but not
its sub-phase). Seeded faults: 4 new (the SGB skip-boot DIV phase, its LCD dot, its sound, the
SGB2's boot-disable value), **4 of 4 caught** (`external/faults-b298d24.log`); the fault runner
now kills a table's run after 1,800 s and counts it as caught ("hang"). The venv's sm83-python
and gb-apu-python stay at `1f312fa` and `d4393c6` (b298d24's pins differ from them in comments
and the AGB row only).

## Findings about the reference

**`sgb.py` from skip-boot lost the game's first packet (fixed in the reference, c5e9568, and here).** The ICD2 starts with
`p1 = gb.joypad.select`, which is $00 in the skip-boot state (the board's P1 power-on value);
after the real SGB boot ROM it is $30 (its header packets end with both lines high). A game's
first packet starts with a write of $00, which `p1_write` then ignores as "no change", so the
start pulse is missed and the packet is lost. Pokemon Red's first packet is its SGB check
(`MLT_REQ` two players, `89 01 ...`): from skip-boot the game decides it is not on an SGB and
never sends a border. Repro on the reference: `scripts/sgb_picture.py "Pokemon - Red Version
(USA, Europe) (SGB Enhanced).zip" --frames 900 --packets` prints one packet (`frame 43:
8900...`); with `--boot mame` it prints the header packets, `89 01` at frame 25 and the border
transfers. From skip-boot Pokemon Yellow, Kirby's Dream Land 2, Wario Land II, Link's
Awakening DX and Tetris DX show no border by frame 1,500 either (likely the same cause, not
traced one by one); Donkey Kong and Mario's Picross are not affected. The reference's
validation ran from the boot ROM, where this does not arise. A possible fix there: start the
ICD2 at $30 when no boot ROM is mapped. Done that way in gameboy-python c5e9568 and transcribed
here (`SuperGameBoy::new` takes `boot_mapped`); with it all eight games load their borders from
skip-boot, and the five that did not before are now cases.



No divergence where gameboy-python looks wrong; nothing for sm83-rust either. At pin-1 two of
its committed pass lists were stale; at pin-2 `tests/gambatte_cgb04c_pass.txt` is current (2,892
on `cgb-c`), and `tests/gambatte_audio_pass.txt` (76) still trails what the board agrees on (82
of 87). The PPU's `window_line` is dead state (written, never read). Three comments that named
Gambatte's source functions were reworded in gameboy-python `2b0b40f` (comments only, after
pin-2) and here to match.

## Open

- An MBC5 case with more than 4 MB of ROM, for the one missed fault.
- An SGB case whose game sends an inside-only ATTR_BLK with a different outside palette, for the
  one missed SGB fault.

Done since this list was written: the speed fork exists (gameboy-rust-fast, with an SDL2 `play`
window), and the SGB is in players (gameboy-rust-fast's `play`, and play-gb through it).

## APU

gb-apu-rust (4032227, its ladder passed; the `serde` feature on) is used by path: `src/apu.rs`
re-exports `gb_apu::APU`, and APU register values are compared in every gate case (`--mask-apu`
on both trace tools zeroes them, to compare against traces recorded before the APU was in the
gate). Rung 7 above covers the audio itself. `gb_apu::APU` is not `Clone`, so `Hw` and
`GameBoy` are not `Clone`.

## Save states

`GameBoy::save_state()` / `load_state()` carry the CPU (`CpuState`) and all of `Hw`, the APU
included (gb-apu-rust's `serde` feature, 2026-11-13), except the cartridge ROM/header, the boot
ROM and the machine row, which come from the console the state is loaded into. The header is
`GBRUST06` (`src/state.rs`): `GBRUST02` when the APU came in (2026-11-13; `GBRUST01` states had
no APU), `GBRUST03` with the Super Game Boy and the PPU's `taps` flag, `GBRUST04` with the SGB
border fade, `GBRUST05` since gb-apu-rust's state gained the AGB wave banks (`cecd8ff`),
`GBRUST06` with the HuC1 and HuC3 and the MMM01's corrected mask (2026-12-23); a state with an
older header, or of another cartridge chip than the console's, is refused. The gate's round trip
(`--save-at-half`: save before the middle slice, load into a new console, go on there) is
identical to the reference's uninterrupted trace on every table: cases 36, rung 3 229, rung 5
21, rung 6 48, oamdma 418, rung 7 with `--audio` 119 (871 of 871, sample CRCs included).

## The gate

`scripts/lockstep.py` runs `target/release/gameboy-trace` and `scripts/gameboy_trace.py` (on
`external/venv`) per case of `scripts/cases.tsv`, one line per 70,224 T slice: CPU state, board
time, timer, PPU/DMA position, serial length, CRC-32 of every bus M-cycle (`t<<26|kind<<24|
address<<8|value`) and CRC-32 of the finished picture. On a difference rerun both tools with
`--detail SLICE` and diff. `--reference-cache DIR` keeps the reference's traces (empty it when the pin
moves; pin-1's are in `external/refcache-pin1`). MBC3 clocks run on board time on both sides.
