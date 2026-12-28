<!-- SPDX-License-Identifier: MIT -->
# Provenance

This board transcribes gameboy-python (its `external/gameboy-python` pin); the licence findings live upstream (gameboy-python
`docs/validation.md`, "Closed-box sources removed") and in emulator-lineage `docs/sources.md`.
This file holds what is kept apart from them.

## Author respect (2026-11-26)

This is respect, not law. furrtek objects to AI use of his work, and the family sets his work
and its lineage aside for that wish (Aubrey, 2026-11-26; emulator-lineage `docs/sources.md` at
`d9b8ce2`): DMG-CPU-Inside, msinger's dmg-schematics and gbdoc, the dmg-sim built on them, and
GateBoy. The audit of the facts is upstream, in gameboy-python's and sm83-python's
`docs/provenance.md` "Author respect" (branch `author-respect`, 2026-11-26); this repository
only inherits them.

**What this repository inherited** (checked 2026-11-26 by searching every tracked file):

| Where | What | Set-aside source | Other evidence (upstream audit) | Status |
| --- | --- | --- | --- | --- |
| `src/board.rs` skip-boot (counter `$ABC8`, comment l.412) | the counter phase at the DMG hand-off, "what dmg-sim's quickboot leaves" | dmg-sim's quickboot | TEST ROM: Mooneye `boot_div-dmgABCmgb`; OBSERVED: the Python board on the real DMG boot ROM reaches the same counter | backed; re-cited (`cd31eff`) |
| `src/board.rs` skip-boot (`place(153, 396, 1)`, l.424) | the PPU phase at the hand-off, "as quickboot leaves it" | dmg-sim's quickboot | OBSERVED: the Python board on the real boot ROM reaches the same phase; TEST ROM: Mooneye bounds it within 4 dots | backed; re-cited (`cd31eff`) |
| `src/serial.rs` (l.12) | `SERIAL_PHASE_T` "not read off the die (dmg-schematics)" | named only | TEST ROM, FITTED: Mooneye `boot_sclk_align` with `boot_div` | backed; re-cited (`cd31eff`) |
| `src/boot.rs`, `src/bin/gameboy.rs` (`--boot quick`), `src/bin/gameboy-jobs.rs` | dmg-sim's `quickboot.bin` as the second boot ROM choice | dmg-sim | upstream removed the choice: real ROM, then SameBoy's open ROM (labelled), else skip-boot | removed (`cd31eff`) |
| `scripts/suite_jobs.py`, `scripts/suite_ref.py`, docs/status.md rung 4 | rung 4's `mooneye-dmg-quick/*` jobs (the boot_* ROMs booted from quickboot) | dmg-sim | the same ROMs run from the real DMG, MGB and DMG-0 boot ROMs (`mooneye-dmg-real/*` and the others) | removed (`cd31eff`): rung 4 has 1,360 jobs |
| the core (sm83-rust, transcribing sm83-python) | the halted `$0000` bus and the HALT wake | dmg-sim | DIE: Gekkio's VHDL; TEST ROM: one extra wake cycle fails Mooneye `halt_ime1_timing2-GS` and `di_timing-GS` | backed |

Counts: 6 inherited items; 4 facts, all backed by other evidence; 0 needing new evidence here;
2 tooling items, removed in the carry-down (below). No document in `docs/` claimed that furrtek's work was unused.

**What changed on 2026-11-26, and what did not.** No file in this repository changed except
this one: code is changed by carrying gameboy-python's `author-respect` branch down, in its own
gated session (the ladder, which tonight's compute rules do not allow). But the fetched dmg-sim
tree moved out of gameboy-python's `reference/` (to
`/data/backup/gameboy-python-furrtek-lineage-2026-11-26/`), and `external/gameboy-python/reference`
links there, so **until the carry-down, rung 4's `mooneye-dmg-quick/*` jobs cannot load their
boot ROM** (on both boards) and `--boot quick` fails. The carry-down: drop the `quick` boot
from `boot.rs`, `gameboy.rs`, `gameboy-jobs.rs`, `suite_jobs.py` and `suite_ref.py`, re-cite
the three comments above as upstream did, rerun rung 4 (one fewer job group) and record it in
docs/status.md. The die rung does not exist in this tier; nothing else in the ladder used the
lineage.

**The carry-down (2026-11-26, `cd31eff`).** Done as described: the `quick` boot and rung 4's 19
`mooneye-dmg-quick/*` jobs are gone, and the three comments are re-cited as upstream's. The
reference clone moved to gameboy-python `3d1d93e` and the old reference traces went to
`external/old/refcache-pin4-030d3a7`. Then every rung was rerun (docs/status.md, "Carry-down
rerun"). All 889 regenerated reference traces are byte-identical to the old cache, and rung 4's
1,360 reference results match pin-2's own on every remaining job.

**SonoSooS's *Gameboy CPU internals*: set aside (Aubrey, 2026-11-26).** It credits
emu-russia/dmgcpu, which builds on msinger's dmg-schematics (furrtek-derived), so it is in the
lineage; the question sm83-python's provenance.md left open is answered. This repository never
pinned it. Its one citation, the `stop` doc comment in `src/board.rs`, now names Pan Docs' STOP
page with LIJI's flowchart and SameBoy `stop()`, as gameboy-python `ff3c643` does. Comment
only; no cycle changes, so no ladder run is owed for it.

**Note, 2026-12-22 (documentation pass, at `20c9b27`).** Nothing above was changed. One more
inherited item belongs in the table, through the sound core: gb-apu-rust's `noise_period`
(NR43 clock shifts 14 and 15 freeze the noise channel) transcribes a rule of gb-apu-python
whose only backing, besides a Pan Docs passage that traces to furrtek's DMG-CPU-Inside, is
SameBoy's 14-bit noise counter (OBSERVED). gameboy-python found it on 2026-12-02 ("Pan Docs,
page by page"); gb-apu-python recorded it on 2026-12-22 as **needs new evidence** (its
`docs/provenance.md`, "Author respect"). So the counts above become 7 inherited items, 5
facts, 4 backed and 1 needing new evidence upstream; nothing in this repository changes until
the reference does. The backup-folder path above names a folder on the machine the work was
done on, outside this repository; it was left as written.

**HuC1, HuC3 and Mani's menus (2026-12-23).** `src/cartridge/huc.rs`, the Mani and checksum rules
and the MMM01 correction are transcribed from gameboy-python `228975f` and nothing else. Its
sources are facts from documents (Pan Docs' `HuC1.md`, `HuC3.md`, `MMM01.md`, `M161.md` and the two
pages they cite; its `docs/provenance.md` and `docs/cartridge.md` have the list and the evidence
tag of each rule). No emulator's source was opened for the transcription.

**The cartridge carry with the clean camera (2026-12-24, gameboy-python `561297f`).**
`src/cartridge/mbc7.rs`, `src/cartridge/mbc6.rs` and `src/cartridge/tama5.rs` were transcribed from
gameboy-python `545283d`, `cdbc512` (its `load_ram` in `bc87676`) and `6565960` (its `load_ram` in
`bc87676`); the clean reference `561297f` carries the same rules for them. `src/cartridge/camera.rs`
and `tests/camera.rs` are transcribed **only** from `src/gameboy_python/cartridge/camera.py` and
`tests/test_camera.py` at `561297f`: the clean-camera hand-off's section 0 rules were kept. The
session that wrote them is a fresh deepseek-pc timer-wake session (2026-12-24 18:23Z) that had not
opened the withdrawn camera's code: not `camera.py` at `52a91e9` or before, not the first carry's
`src/cartridge/camera.rs` or `tests/camera.rs`, not `mbc7-2026-12-23`; nor any other emulator's
camera (GiiBiiAdvance, gbcam-rev-engineer, SameBoy, mGBA), Pan Docs' `Gameboy_Camera.md`, the
`reference/` folder, a web search, or its own recollection of their code. It had read the
coordinator's two hand-off texts (prose, no camera code), the first carry's `REPORT.md` and the
clean reference's documents and source. The camera's rules, evidence tags and numbers are the
reference's at `561297f` (its `docs/cartridge.md` "The Camera" and `docs/provenance.md` "The Game
Boy Camera"): the reference was written from the M64282FP data sheet and the prose of Pan Docs'
camera page alone (the page's GPL listing left out by a script before it was read). The other three
chips are transcribed from our Python too; no emulator's source was opened for them. None of the
four chips' rules was measured here.

**MBC30 (2026-12-28, gameboy-python `125c71e`).** The MBC3's ROM bank register in
`src/cartridge/mod.rs` is eight bits where the ROM is over 2 MiB or the RAM over 32 KiB, as
gameboy-python `125c71e` (`cartridge/mbc.py`, class MBC3) takes it and `tests/test_cartridges.py`'s
four cases show; DOC gb-ctr, "MBC30": 256 ROM banks (homebrew only: no licensed game there is
that large). The mask follows from the ROM and RAM sizes and is not in the save state. No
emulator's source was opened for it.
