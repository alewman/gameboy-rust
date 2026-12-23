#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Seeded faults: build the board with one single-line mutation at a time and check that the
lockstep gate catches each (a fault is caught when any case's trace differs from the reference's).

    python3 scripts/seeded_faults.py [--cases FILE ...] [--only NAME] [--jobs N]

The mutations are applied to a copy of the tree (a git worktree at external/faults-tree, built
into external/faults-target), never to this checkout. The reference's traces come from
--reference-cache external/refcache (run the gate once first). A table that runs past
TABLE_LIMIT under a fault is a hang, counted as caught (its process group killed by id). Stdlib
only.
"""

from __future__ import annotations

import argparse
import os
import signal
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TREE = ROOT / "external" / "faults-tree"
TARGET = ROOT / "external" / "faults-target"

# (name, file, old line text, new line text): each old text must occur exactly once.
FAULTS = [
    ("ppu: OAM scan height", "src/ppu.rs",
     "let height = if self.lcdc & 4 != 0 { 16 } else { 8 };\n        if y <= self.ly",
     "let height = if self.lcdc & 4 != 0 { 16 } else { 7 };\n        if y <= self.ly"),
    ("ppu: first object discount", "src/ppu.rs",
     "pub const FIRST_OBJECT_DISCOUNT: i32 = 3;", "pub const FIRST_OBJECT_DISCOUNT: i32 = 2;"),
    ("ppu: mode read lag", "src/ppu.rs",
     "pub const MODE0_READ_LAG: i32 = 1;", "pub const MODE0_READ_LAG: i32 = 2;"),
    # (replaced: LY=LYC compare at line 153, dot < 8 -> 12, is equivalent: lyc_match masks dots 8-11)
    ("ppu: HBlank IRQ lead", "src/ppu.rs",
     "pub const HBLANK_IRQ_EARLY: i32 = 2;", "pub const HBLANK_IRQ_EARLY: i32 = 3;"),
    ("ppu: VBlank IF lateness", "src/ppu.rs",
     "pub const VBLANK_IF_LATE: i32 = 4;", "pub const VBLANK_IF_LATE: i32 = 0;"),
    # (replaced: ppu.window_line + 2 is equivalent: the timing PPU never reads window_line, here or
    # in the reference; the picture's window row is pixels.wly)
    ("pixels: window row counter", "src/pixels.rs",
     "self.w_activating = true;\n        self.wly = (self.wly + 1) & 255;",
     "self.w_activating = true;\n        self.wly = (self.wly + 2) & 255;"),
    ("pixels: DMG BGP glitch", "src/pixels.rs",
     "self.framebuffer[i] = (((p.bgp | self.last_bgp) >> (colour * 2)) & 3) as u16;",
     "self.framebuffer[i] = ((p.bgp >> (colour * 2)) & 3) as u16;"),
    ("pixels: CGB register delay", "src/pixels.rs",
     "pub const CGB_REG_DELAY: usize = 2;", "pub const CGB_REG_DELAY: usize = 1;"),
    ("dma: start delay", "src/dma.rs",
     "self.countdown = 2;", "self.countdown = 1;"),
    ("dma: length", "src/dma.rs",
     "if self.index == 160 {", "if self.index == 159 {"),
    ("board: DMA bus conflict", "src/board.rs",
     "return self.ppu.dma.byte; // bus conflict", "return self.peek(address, cpu); // bus conflict"),
    ("timer: TIMA bit for TAC=01", "src/timer.rs",
     "pub const TIMER_BITS: [u32; 4] = [9, 3, 5, 7];", "pub const TIMER_BITS: [u32; 4] = [9, 4, 5, 7];"),
    ("timer: reload cycle write", "src/timer.rs",
     "            return; // TMA wins during the reload cycle", "            // TMA wins during the reload cycle"),
    ("timer: DIV write edge", "src/timer.rs",
     "if Self::signal(self.counter, self.tac) != 0 {\n            self.increment();\n        }\n        self.counter = 0;",
     "if Self::signal(self.counter, self.tac) == 2 {\n            self.increment();\n        }\n        self.counter = 0;"),
    ("cart: MBC1 bank 0 maps to 1", "src/cartridge/mod.rs",
     "(value & 0x1F) as usize\n                    } else {\n                        1\n                    };\n                } else if a < 0x6000 {\n                    m.bank2",
     "(value & 0x1F) as usize\n                    } else {\n                        0\n                    };\n                } else if a < 0x6000 {\n                    m.bank2"),
    ("cart: MBC5 high bank bit", "src/cartridge/mod.rs",
     "m.romb1 = (value & 1) as usize;", "m.romb1 = 0;"),
    ("cart: MBC3 RTC seconds carry", "src/cartridge/mod.rs",
     "        if live[0] == 59 {\n            live[0] = 0;",
     "        if live[0] == 58 {\n            live[0] = 0;"),
    ("serial: clock bit", "src/serial.rs",
     "pub const SERIAL_CLOCK_BIT: u32 = 7;", "pub const SERIAL_CLOCK_BIT: u32 = 8;"),
    # the HLE Super Game Boy (scripts/cases-sgb.tsv)
    ("sgb: first screen line", "src/sgb.rs",
     "pub const FIRST_LINE: usize = 1;", "pub const FIRST_LINE: usize = 0;"),
    ("sgb: VRAM transfer delay", "src/sgb.rs",
     "pub const TRANSFER_DELAY: u8 = 2;", "pub const TRANSFER_DELAY: u8 = 1;"),
    ("sgb: border palette bits", "src/sgb.rs",
     "(entry >> 10 & 7) as usize * 16 + color as usize",
     "(entry >> 10 & 3) as usize * 16 + color as usize"),
    # (missed by the gate: no case's game sends an inside-only ATTR_BLK whose outside palette
    # differs; tests/sgb.rs attr_blk_inside_edge_outside_and_the_exception catches it)
    ("sgb: ATTR_BLK inside-only edge", "src/sgb.rs",
     "(edge, edge_pal) = (2, inside_pal);", "(edge, edge_pal) = (2, outside_pal);"),
    ("sgb: PAL_SET shared colour 0", "src/sgb.rs",
     "if palette == 0 {", "if palette == 1 {"),
    # the border fade (gameboy-python ac01aff)
    ("sgb: fade delay", "src/sgb.rs",
     "pub const FADE_DELAY_FRAMES: u64 = 4;", "pub const FADE_DELAY_FRAMES: u64 = 3;"),
    ("sgb: fade-in formula", "src/sgb.rs",
     "channel = channel.min(tick - FADE_IN_TICK as u16 + 1);",
     "channel = channel.min(tick - FADE_IN_TICK as u16);"),
    # the SGB skip-boot hand-off (gameboy-python b298d24; scripts/cases-rung6.tsv)
    ("board: SGB skip-boot DIV phase", "src/board.rs",
     "hw.timer.counter = 0xD844;", "hw.timer.counter = 0xD848;"),
    ("board: SGB skip-boot LCD dot", "src/board.rs",
     "hw.ppu.place(153, 140, 1, &mut ctx);", "hw.ppu.place(153, 144, 1, &mut ctx);"),
    ("board: SGB skip-boot sound", "src/board.rs",
     "hw.apu.ch1.enabled = false;", "hw.apu.ch1.enabled = true;"),
    ("machines: SGB2 boot_disable_value", "src/machines.rs",
     "MGB's does (Pan Docs Power_Up_Sequence.md)\n    boot_disable_value: 0xFF,",
     "MGB's does (Pan Docs Power_Up_Sequence.md)\n    boot_disable_value: 0x01,"),
]

#: seconds one table's lockstep may take under a fault before it counts as a hang (caught: the
#: fault changed what can be observed; the process group is killed by its id)
TABLE_LIMIT = 1800


def run(cmd, **kw) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--cases", action="append", type=Path)
    parser.add_argument("--only")
    parser.add_argument("--jobs", type=int, default=10)
    args = parser.parse_args()
    tables = args.cases or [ROOT / "scripts" / "cases.tsv", ROOT / "scripts" / "cases-rung5.tsv"]
    if not TREE.exists():
        run(["git", "-C", str(ROOT), "worktree", "add", "--detach", str(TREE), "HEAD"], check=True)
    run(["git", "-C", str(TREE), "checkout", "--detach", run(["git", "-C", str(ROOT), "rev-parse", "HEAD"]).stdout.strip()], check=True)
    caught = 0
    tried = 0
    unjudged = []  # a fault whose text has moved, or that does not build, fails the run
    for name, file, old, new in FAULTS:
        if args.only and args.only not in name:
            continue
        path = TREE / file
        run(["git", "-C", str(TREE), "checkout", "--", "."], check=True)
        text = path.read_text()
        if text.count(old) != 1:
            print(f"{name}: NOT JUDGED (the old text occurs {text.count(old)} times)", flush=True)
            unjudged.append(name)
            continue
        path.write_text(text.replace(old, new))
        cargo = TREE / "Cargo.toml"  # the path dependencies, from the worktree's place
        cargo.write_text(cargo.read_text().replace('path = "../', f'path = "{ROOT.parent}/'))
        build = run(["cargo", "build", "--release", "-q", "--bin", "gameboy-trace",
                     "--manifest-path", str(TREE / "Cargo.toml"), "--target-dir", str(TARGET)])
        if build.returncode:
            print(f"{name}: NOT JUDGED, BUILD FAILED {build.stderr[-300:]}", flush=True)
            unjudged.append(name)
            continue
        tried += 1
        found = []
        for table in tables:
            process = subprocess.Popen(
                [sys.executable, str(ROOT / "scripts" / "lockstep.py"), "--cases", str(table),
                 "--rust", str(TARGET / "release" / "gameboy-trace"), "--jobs", str(args.jobs),
                 "--reference-cache", str(ROOT / "external" / "refcache"),
                 "--traces", str(ROOT / "external" / "faults-traces")],
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, start_new_session=True)
            try:
                stdout, _ = process.communicate(timeout=TABLE_LIMIT)
            except subprocess.TimeoutExpired:
                os.killpg(process.pid, signal.SIGKILL)
                process.communicate()
                found.append(f"hang on {table.name}")
                continue
            found += [line.split(":")[0] for line in stdout.splitlines()
                      if ": " in line and ": identical" not in line and not line.startswith(" ")]
        caught += bool(found)
        print(f"{name}: {'CAUGHT' if found else 'MISSED'} ({len(found)} cases{': ' + ', '.join(found[:3]) if found else ''})", flush=True)
    run(["git", "-C", str(TREE), "checkout", "--", "."])
    print(f"{caught} of {tried} faults caught"
          + (f"; FAIL, {len(unjudged)} not judged: {', '.join(unjudged)}" if unjudged else ""))
    return 0 if caught == tried and not unjudged else 1


if __name__ == "__main__":
    raise SystemExit(main())
