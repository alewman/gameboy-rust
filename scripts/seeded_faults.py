#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Seeded faults: build the board with one single-line mutation at a time and check that the
lockstep gate catches each (a fault is caught when any case's trace differs from the reference's).

    python3 scripts/seeded_faults.py [--cases FILE ...] [--only NAME] [--jobs N]

The ``chip:`` faults (the cartridge and board rules of the HuC carry and of gameboy-python
561297f) are judged by the unit tests instead (``tests/board.rs``, ``tests/huc.rs`` and the new
chips' ``tests/mbc7.rs``, ``tests/mbc6.rs``, ``tests/tama5.rs``, ``tests/camera.rs``, and
``tests/edges.rs`` for the board), which must pass without a fault first: caught when a test fails or hangs.

The mutations are applied to a copy of the tree (a git worktree at external/faults-tree, built
into external/faults-target), never to this checkout. The reference's traces come from
--reference-cache external/refcache (run the gate once first). A table that runs past
TABLE_LIMIT under a fault is a hang, counted as caught (its process group killed by id). Stdlib
only.
"""

from __future__ import annotations

import argparse
import os
import re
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

HUC, MOD = "src/cartridge/huc.rs", "src/cartridge/mod.rs"
# The cartridge rules of gameboy-python 228975f, judged by tests/huc.rs and not by the lockstep: a
# game shows few of them (no game here writes a nybble that is read only, for one). The last two
# groups are this board's own: the zip reader's and the state file's.
FAULTS += [("chip: " + name, file, old, new) for name, file, old, new in [
    ("HuC1 infrared polarity", HUC,
     "return Some(0xC0 | self.light as u8);", "return Some(0xC1 ^ self.light as u8);"),
    ("HuC1 infrared select value", HUC, "self.ir_mode = value == 0x0E;", "self.ir_mode = value == 0x0D;"),
    ("HuC1 5-bit ROM bank", HUC, "self.romb = (value & 0x3F) as usize;", "self.romb = (value & 0x1F) as usize;"),
    ("HuC1 bank 0 reads as 1", HUC,
     "self.romb = (value & 0x3F) as usize;", "self.romb = (value & 0x3F).max(1) as usize;"),
    ("HuC1 1-bit RAM bank", HUC,
     "self.ramb = (value & 0x03) as usize;\n        } else if (0xA000..0xC000).contains(&a) {\n            if self.ir_mode",
     "self.ramb = (value & 0x01) as usize;\n        } else if (0xA000..0xC000).contains(&a) {\n            if self.ir_mode"),
    ("HuC1 infrared write reaches the RAM", HUC,
     "if self.ir_mode {\n                self.ir_led = value & 1 != 0;\n            } else if !ram",
     "if self.ir_mode {\n                self.ir_led = value & 1 != 0;\n            }\n            if !ram"),
    ("HuC1 RAM never written", HUC, "} else if !ram.is_empty() {", "} else if false {"),
    ("HuC3 6-bit ROM bank", HUC, "self.romb = (value & 0x7F) as usize;", "self.romb = (value & 0x3F) as usize;"),
    ("HuC3 bank 0 reads as 1", HUC,
     "self.romb = (value & 0x7F) as usize;", "self.romb = (value & 0x7F).max(1) as usize;"),
    ("HuC3 1-bit RAM bank", HUC,
     "self.ramb = (value & 0x03) as usize;\n        } else if (0xA000..0xC000).contains(&a) {\n            if self.mode",
     "self.ramb = (value & 0x01) as usize;\n        } else if (0xA000..0xC000).contains(&a) {\n            if self.mode"),
    ("HuC3 select's high bits count", HUC, "self.mode = value & 0x0F;", "self.mode = value;"),
    ("HuC3 mode 0 writable", HUC, "if self.mode == 0xA {", "if self.mode == 0xA || self.mode == 0 {"),
    ("HuC3 mode 0 not readable", HUC, "if mode == 0x0 || mode == 0xA {", "if mode == 0xA {"),
    ("HuC3 never ready", HUC, "Some(0x83 | self.command & 0x7C)", "Some(0x82 | self.command & 0x7C)"),
    ("HuC3 semaphore hides the command", HUC, "Some(0x83 | self.command & 0x7C)", "Some(0xFF)"),
    ("HuC3 infrared reads as a HuC1's", HUC,
     "Some(shown & 0xFC | self.light as u8)", "Some(0xC0 | self.light as u8)"),
    ("HuC3 infrared shows the response", HUC,
     "Some(shown & 0xFC | self.light as u8)", "Some(shown | self.light as u8)"),
    ("HuC3 infrared transmitter", HUC,
     "self.mode == 0xE {\n                self.ir_led = value & 1 != 0;",
     "self.mode == 0xE {\n                self.ir_led = false;"),
    ("HuC3 response hides the command", HUC,
     "let shown = 0x80 | self.command & 0x70 | self.response;", "let shown = 0xF0 | self.response;"),
    ("HuC3 $B not readable", HUC, "return Some(0x80 | self.command);", "return Some(0xFF);"),
    ("HuC3 semaphore polarity", HUC, "if value & 1 == 0 {", "if value & 1 != 0 {"),
    ("HuC3 any $D write runs", HUC, "if value & 1 == 0 {", "if true {"),
    ("HuC3 $B runs at once", HUC, "self.command = value & 0x7F;", "self.command = value & 0x7F;\n                self.execute(t);"),
    ("HuC3 commands 0 and 2 step", HUC, "if command == 1 || command == 3 {", "if command <= 3 {"),
    ("HuC3 command 3 does not step", HUC, "if command == 1 || command == 3 {", "if command == 1 {"),
    ("HuC3 index does not wrap", HUC, "self.index.wrapping_add(1)", "self.index.saturating_add(1)"),
    ("HuC3 4x clears the high nybble", HUC, "self.index & 0xF0 | argument,", "argument,"),
    ("HuC3 5x clears the low nybble", HUC, "self.index & 0x0F | argument << 4,", "argument << 4,"),
    ("HuC3 command 7 does something", HUC, "_ => {} // 7", "_ => self.index = 0, // 7"),
    ("HuC3 $07 holds four bits", HUC, "= argument & 1; // THREAD", "= argument; // THREAD"),
    ("HuC3 $08 writable", HUC, "!(0x08..0x20).contains", "!(0x09..0x20).contains"),
    ("HuC3 $1F writable", HUC, "!(0x08..0x20).contains", "!(0x08..0x1F).contains"),
    ("HuC3 $20 read only", HUC, "!(0x08..0x20).contains", "!(0x08..0x21).contains"),
    ("HuC3 status 0", HUC, "self.response = 1;", "self.response = 0;"),
    ("HuC3 $60 copies seven", HUC, "copy_within(0x10..0x16, 0x00)", "copy_within(0x10..0x17, 0x00)"),
    ("HuC3 $61 ignores $06", HUC,
     "if self.memory[0x06] != 1 || self.memory[0x07] != 0 {", "if self.memory[0x07] != 0 {"),
    ("HuC3 $61 ignores $07", HUC,
     "if self.memory[0x06] != 1 || self.memory[0x07] != 0 {", "if self.memory[0x06] != 1 {"),
    ("HuC3 $61 leaves $06", HUC, "        self.memory[0x06] = 0;\n", ""),
    ("HuC3 $61 sets five nybbles", HUC, "copy_within(0x00..0x06, 0x10)", "copy_within(0x00..0x05, 0x10)"),
    ("HuC3 event not moved", HUC, "(minutes & 0x7FF) + moved;", "(minutes & 0x7FF) + 0 * moved;"),
    ("HuC3 event does not wrap", HUC, "event.rem_euclid(CLOCK_RANGE)", "event.clamp(0, CLOCK_RANGE - 1)"),
    ("HuC3 end bit counted as time", HUC, "(minutes & 0x7FF) + moved;", "minutes + moved;"),
    ("HuC3 end bit lost", HUC, "(event % MINUTES_PER_DAY) | (minutes & 0x800)", "event % MINUTES_PER_DAY"),
    ("HuC3 minute length", HUC, "MINUTE_T: u64 = 60 * 4_194_304;", "MINUTE_T: u64 = 60 * 4_194_300;"),
    ("HuC3 minute one cycle late", HUC, "if self.phase >= MINUTE_T {", "if self.phase > MINUTE_T {"),
    ("HuC3 day length", HUC, "MINUTES_PER_DAY: i64 = 1440;", "MINUTES_PER_DAY: i64 = 1441;"),
    ("HuC3 day range", HUC, "CLOCK_RANGE: i64 = 4096 *", "CLOCK_RANGE: i64 = 4095 *"),
    ("HuC3 a new power-on loses time", HUC, "{ t - self.now } else { t };", "{ t - self.now } else { 0 };"),
    ("HuC3 a command does not tick the clock", HUC, "        self.tick_to(t);\n        let (command,", "        let _ = t;\n        let (command,"),
    ("HuC3 one $6E is enough", HUC, "if !armed {\n                self.tone_armed = true;\n            } else if", "let _ = armed;\n            if"),
    ("HuC3 a tone without $27", HUC, "} else if self.memory[0x27] != 0 {", "} else {"),
    ("HuC3 the pair not broken", HUC,
     "std::mem::replace(&mut self.tone_armed, false);",
     "self.tone_armed;\n        self.tone_armed = armed && argument != 0x0E;"),
    ("HuC3 a tone leaves $00-$06", HUC, "self.memory[0x00..0x07].fill(0);", ""),
    ("HuC3 constant $09", HUC, "memory[0x09] = 1;", "memory[0x09] = 0;"),
    ("HuC3 constant $1E", HUC, "memory[0x1E] = 0xE;", "memory[0x1E] = 0;"),
    ("HuC3 constant $1F", HUC, "memory[0x1F] = 1;", "memory[0x1F] = 0;"),
    ("HuC3 save: nybble order", HUC, "m[0] | m[1] << 4)", "m[1] | m[0] << 4)"),
    ("HuC3 save: the running minute", HUC, "&(self.phase as u32).to_le_bytes()", "&0u32.to_le_bytes()"),
    ("HuC3 load: the running minute", HUC, "from_le_bytes(phase.try_into().unwrap()) as u64 % MINUTE_T;", "from_le_bytes(phase.try_into().unwrap()) as u64 * 0;"),
    ("HuC3 load: another's trailer taken", 'src/cartridge/mod.rs', '            if trailer.len() == HUC3_TRAILER && trailer.starts_with(&HUC3_TAG) {', '            if trailer.len() == HUC3_TRAILER {'),
    ('HuC3 load: a short trailer taken', 'src/cartridge/mod.rs', '            if trailer.len() == HUC3_TRAILER && trailer.starts_with(&HUC3_TAG) {', '            if trailer.len() >= HUC3_TRAILER && trailer.starts_with(&HUC3_TAG) {'),
    ("save without catching up", MOD, "        self.tick_to(t);\n        match", "        match"),
    ("HuC3 saves its RAM alone", MOD, "                data.extend(m.trailer());\n", "                let _ = m;\n"),
    ('HuC3 trailer not loaded', 'src/cartridge/mod.rs', 'm.load_trailer(trailer);', 'let _ = (m, trailer);'),
    ("HuC1 checksum not asked", MOD, "Board::Huc1 if header.checksum_ok =>", "Board::Huc1 =>"),
    ("HuC3 checksum not asked", MOD, "Board::Huc3 if header.checksum_ok =>", "Board::Huc3 =>"),
    ("Mani: the menu's checksum not asked", MOD, "0x11 && menu.checksum_ok &&", "0x11 &&"),
    ("Mani: the first header not asked", MOD, "menu.checksum_ok && header.board == Board::Mbc1 {", "menu.checksum_ok {"),
    ("Mani: any MBC3 type", MOD, "if menu.cartridge_type == 0x11 &&", "if menu.board == Board::Mbc3 &&"),
    ("Mani: the rule gone", MOD, "if menu.cartridge_type == 0x11 &&", "if menu.cartridge_type == 0x7F &&"),
    ("Mani: the menu's board name", MOD, "            menu.board = Board::Mmm01;\n", "            menu.board = Board::Mbc3;\n"),
    ("MMM01 mask not shifted", MOD, "(value >> 1 & 0x1E) as usize", "(value & 0x3E) as usize"),
    ("MMM01 mask bit 0 counts", MOD, "(value >> 1 & 0x1E) as usize", "(value >> 1 & 0x1F) as usize"),
    ("MMM01 bank 0 takes the game's bits", MOD,
     "            self.rom_low & self.rom_mask_bits\n", "            self.rom_low & !self.rom_mask_bits & 0x1F\n"),
    ("MMM01 multiplex, mode 0", MOD,
     "                self.ram_low & self.ram_mask\n", "                self.ram_low & !self.ram_mask & 3\n"),
    ("MMM01 RAM bank in mode 0", MOD,
     "self.ram_low & self.ram_mask // mode 0", "self.ram_low & !self.ram_mask & 3 // mode 0"),
    ("zip: the first member, whatever it is", "src/boot.rs", "            chosen = i;\n", "            chosen = 0;\n"),
    ("zip: read raw", "src/bin/gameboy.rs", "let data = read_rom(&rom)", "let data = std::fs::read(&rom)"),
    ("the HALT cycle's rule holds after a HALT bug", "src/board.rs", "            && !cpu.halt_bug //", "            //"),
    ("state: the old format number", "src/state.rs", 'b"GBRUST11"', 'b"GBRUST10"'),
    ("state: another chip's taken", "src/state.rs", " || !same_chip {", " || (!same_chip && false) {"),
    ("state: loses the index", HUC, "    pub index: u8,", "    #[serde(skip)]\n    pub index: u8,"),
    ("state: loses the armed tone", HUC, "    pub tone_armed: bool,", "    #[serde(skip)]\n    pub tone_armed: bool,"),
    ("state: loses the running minute", HUC, "    pub phase: u64,", "    #[serde(skip)]\n    pub phase: u64,"),
    ("state: loses the clock's count", HUC, "    pub now: u64,", "    #[serde(skip)]\n    pub now: u64,"),
    ("state: loses the HuC1's select", HUC, "    pub ir_mode: bool,", "    #[serde(skip)]\n    pub ir_mode: bool,"),
]]

CAM = "src/cartridge/camera.rs"
# The Game Boy Camera's rules, from its transcript at gameboy-python 561297f: judged by
# tests/camera.rs. Each mutation changes one rule of camera.rs.
FAULTS += [("chip: camera: " + name, CAM, old, new) for name, old, new in [
    # the clocks and the voltages
    ("setup clocks", "pub const SETUP_CLOCKS: usize = 1 + 8 * (3 + 8) + 1;",
     "pub const SETUP_CLOCKS: usize = 1 + 8 * (3 + 8);"),
    ("step clocks", "pub const STEP_CLOCKS: usize = 8;", "pub const STEP_CLOCKS: usize = 7;"),
    ("dark rows", "pub const DARK_ROWS: usize = 5;", "pub const DARK_ROWS: usize = 4;"),
    ("kept rows", "pub const KEPT: usize = 120 * SIDE;", "pub const KEPT: usize = 119 * SIDE;"),
    ("light unit", "const LIGHT_UNIT: i64 = 191;", "const LIGHT_UNIT: i64 = 100;"),
    ("unit halved", "let unit = quarters * LIGHT_UNIT;", "let unit = quarters / 2 * LIGHT_UNIT;"),
    ("full pixel", "pub const FULL_PIXEL: i64 = SWING * 1000 / GAINS[0];",
     "pub const FULL_PIXEL: i64 = SWING * 1000 / GAINS[0] / 6;"),
    ("pixel not capped at full", ".map(|&value| ((value as i64) * unit).min(FULL_PIXEL))",
     ".map(|&value| ((value as i64) * unit).min(FULL_PIXEL / 6))"),
    ("first gain", "5012, 5957, 7079,", "5600, 5957, 7079,"),
    ("G4 does nothing", "let gain = GAINS[(mode & 0x1F) as usize];",
     "let gain = GAINS[(mode & 0x0F) as usize];"),
    ("last edge ratio", "pub const RATIOS: [i64; 8] = [2, 3, 4, 5, 8, 12, 16, 20];",
     "pub const RATIOS: [i64; 8] = [2, 3, 4, 5, 8, 12, 16, 25];"),
    ("vref step", "const VREF_STEP: i64 = VOLT / 2;", "const VREF_STEP: i64 = VOLT / 4;"),
    ("offset step", "const OFFSET_STEP: i64 = 32_000_000;", "const OFFSET_STEP: i64 = 16_000_000;"),
    ("swing", "const SWING: i64 = 2 * VOLT;", "const SWING: i64 = 1 * VOLT;"),
    ("supply", "const SUPPLY: i64 = 5 * VOLT;", "const SUPPLY: i64 = 3 * VOLT;"),
    ("full scale", "const FULL_SCALE: i64 = 3_150_000_000;", "const FULL_SCALE: i64 = 2_500_000_000;"),
    # the built-in light
    ("built-in picture frame",
     "let value: u8 = if !((14..114).contains(&y) && (6..122).contains(&x)) {",
     "let value: u8 = if !((14..114).contains(&y) && (7..122).contains(&x)) {"),
    ("built-in picture disc",
     "} else if (x as i32 - 38).pow(2) + (y as i32 - 46).pow(2) < 20 * 20 {",
     "} else if (x as i32 - 38).pow(2) + (y as i32 - 46).pow(2) < 10 * 10 {"),
    ("built-in picture bars", "} else if x >= 74 && y >= 74 && (x / 6) % 2 != 0 {",
     "} else if x >= 74 && y >= 74 && (x / 6) % 2 == 0 {"),
    # the sensor
    ("own pixel gone at once", "if edge & 0x80 != 0 && (vertical || horizontal) {",
     "if edge & 0x80 != 0 || (vertical || horizontal) {"),
    ("own pixel weight", "    } else {\n        4\n    };", "    } else {\n        3\n    };"),
    ("ratio two bits", "let ratio = RATIOS[((edge >> 4) & 7) as usize];",
     "let ratio = RATIOS[((edge >> 4) & 3) as usize];"),
    ("P and M added", "((trigger >> 1) & 1) as i64 - ((trigger >> 2) & 1) as i64",
     "((trigger >> 1) & 1) as i64 + ((trigger >> 2) & 1) as i64"),
    ("N not its own weight", "let mut weight: i64 = if mode & 0x80 != 0 {",
     "let mut weight: i64 = if mode & 0x40 != 0 {"),
    ("I does not invert", "weight = -weight;", "weight = weight;"),
    ("level three bits", "let mut level = (edge & 7) as i64 * VREF_STEP;",
     "let mut level = (edge & 3) as i64 * VREF_STEP;"),
    ("offset sign", "        * if offset & 0x20 != 0 {", "        * if offset & 0x20 == 0 {"),
    ("offset five bits", "    level += (offset & 0x1F) as i64", "    level += (offset & 0x0F) as i64"),
    ("dark rows not dark", "let mut out = vec![dark; DARK_ROWS * SIDE];",
     "let mut out = vec![dark; 4 * SIDE];"),
    ("dark rows processed", "for i in DARK_ROWS * SIDE..PIXELS {", "for i in 0..PIXELS {"),
    ("horizontal edge off", "if horizontal {", "if horizontal && false {"),
    ("vertical edge off", "if vertical {", "if vertical && false {"),
    ("horizontal factor", "difference += 2 * p - west - east;", "difference += p - west - east;"),
    ("vertical factor", "difference += 2 * p - north - south;", "difference += p - north - south;"),
    ("dark row is a neighbour", "let north = if i >= (DARK_ROWS + 1) * SIDE {",
     "let north = if i >= DARK_ROWS * SIDE {"),
    ("last row no south", "let south = if i < PIXELS - SIDE {", "let south = if i < PIXELS {"),
    ("own pixel not added", "let signal = (own * p + ratio * difference).div_euclid(4) * gain;",
     "let signal = (ratio * difference).div_euclid(4) * gain;"),
    ("gain ten times", "let signal = signal.div_euclid(1000);", "let signal = signal.div_euclid(100);"),
    ("negative edge held at zero", "let signal = weight * signal.clamp(-SWING, SWING);",
     "let signal = weight * signal.clamp(0, SWING);"),
    ("no positive swing", "let signal = weight * signal.clamp(-SWING, SWING);",
     "let signal = weight * signal.max(-SWING);"),
    ("output stops at the swing", "out.push((level + signal).clamp(0, SUPPLY));",
     "out.push((level + signal).clamp(0, SWING));"),
    # the dither
    ("shade equal to limit", ".filter(|&&limit| value < limit as i64)",
     ".filter(|&&limit| value <= limit as i64)"),
    ("two limits", "let shade = matrix[place..place + 3]", "let shade = matrix[place..place + 2]"),
    ("matrix from shift", "self.taken = dither(&volts, &self.registers[6..]);",
     "self.taken = dither(&volts, &self.registers[5..]);"),
    ("matrix transposed", "let place = 3 * (4 * (y & 3) + (x & 3));",
     "let place = 3 * (4 * (x & 3) + (y & 3));"),
    ("shade plane swapped", "tiles[at] |= (shade & 1) << (7 - x % 8);",
     "tiles[at] |= (shade >> 1) << (7 - x % 8);"),
    ("high plane low bits", "tiles[at + 1] |= (shade >> 1) << (7 - x % 8);",
     "tiles[at + 1] |= (shade & 1) << (7 - x % 8);"),
    ("shade bits mirrored", "tiles[at] |= (shade & 1) << (7 - x % 8);",
     "tiles[at] |= (shade & 1) << (x % 8);"),
    ("tile row step", "(y / 8 * 16 + x / 8) * 16 + y % 8 * 2", "(y / 8 * 16 + x / 8) * 16 + y % 8"),
    ("tile tile step", "(y / 8 * 16 + x / 8) * 16 + y % 8 * 2", "(y / 8 * 8 + x / 8) * 16 + y % 8 * 2"),
    ("dither stops a row early", "for (i, &volt) in volts.iter().enumerate().take(KEPT) {",
     "for (i, &volt) in volts.iter().enumerate().take(KEPT - SIDE) {"),
    ("reading halved", "let value = ((volt * 256).div_euclid(FULL_SCALE)).min(255);",
     "let value = ((volt * 128).div_euclid(FULL_SCALE)).min(255);"),
    # the controller
    ("power-on ROM bank", "            romb: 1,", "            romb: 0,"),
    ("power-on PHI", "            phi_t: 4,", "            phi_t: 8,"),
    ("registers short", "            registers: vec![0u8; 0x36],",
     "            registers: vec![0u8; 0x20],"),
    ("dither short buffer", "    let mut tiles = vec![0u8; KEPT / 4];",
     "    let mut tiles = vec![0u8; KEPT / 4 - 1];"),
    ("no built-in light", "            light: built_in_picture(),",
     "            light: vec![0u8; PIXELS],"),
    ("light length unchecked", "        if values.len() != PIXELS {",
     "        if values.len() > PIXELS {"),
    ("light not stored", "        self.light.copy_from_slice(values);", "        let _ = values;"),
    ("PHI change loses the capture",
     "    pub fn set_phi(&mut self, phi_t: u64, t: u64, ram: &mut [u8]) {\n        self.tick_to(t, ram);",
     "    pub fn set_phi(&mut self, phi_t: u64, t: u64, ram: &mut [u8]) {\n        let _ = (t, ram);"),
    ("PHI stays 4", "        self.phi_t = phi_t;", "        self.phi_t = 4;"),
    ("start loses its clock", "        self.since = t as i64;\n        if self.unfinished {",
     "        self.since = 0;\n        if self.unfinished {"),
    ("restart resets a stopped capture", "        if self.unfinished {\n            return;\n        }",
     "        if false {\n            return;\n        }"),
    ("exposure bytes swapped",
     "let steps = ((self.registers[2] as i64) << 8) | self.registers[3] as i64;",
     "let steps = ((self.registers[3] as i64) << 8) | self.registers[2] as i64;"),
    ("double speed halves nothing",
     "let volts = sense(&self.light, &self.registers[..6], steps * self.phi_t as i64);",
     "let volts = sense(&self.light, &self.registers[..6], steps * 4);"),
    ("start clock zeroed", "        self.clock = 0;", "        self.clock = -1000;"),
    ("start stored zeroed", "        self.stored = 0;", "        self.stored = 1;"),
    ("start read_from", "        self.read_from = SETUP_CLOCKS as i64 + steps * STEP_CLOCKS as i64;",
     "        self.read_from = SETUP_CLOCKS as i64 - steps * STEP_CLOCKS as i64;"),
    ("start never unfinished", "        self.unfinished = true;", "        self.unfinished = false;"),
    ("capture ignores stop", "        if !self.working {\n            return;\n        }",
     "        if false {\n            return;\n        }"),
    ("capture clock half", "let clocks = (t - self.since).div_euclid(2 * self.phi_t as i64);",
     "let clocks = (t - self.since).div_euclid(self.phi_t as i64);"),
    ("capture since loses remainder", "        self.since += clocks * 2 * self.phi_t as i64;",
     "        self.since = t;"),
    ("capture finishes at KEPT", "        if done == PIXELS as i64 {", "        if done >= KEPT as i64 {"),
    ("picture stored past KEPT", "let stop = done.min(KEPT as i64);",
     "let stop = done.min(PIXELS as i64);"),
    ("shade bit order", "let bit = 0x80u8 >> (i as usize % 8);",
     "let bit = 0x01u8 << (i as usize % 8);"),
    ("RAM write clears its byte", "ram[plane] = ram[plane] & !bit | self.taken[plane] & bit;",
     "ram[plane] = self.taken[plane] & bit;"),
    ("capture never lets go", "        if done == PIXELS as i64 {\n            self.working = false;\n            self.unfinished = false;\n        }",
     "        if done == PIXELS as i64 {\n            self.working = false;\n        }"),
    ("read does not tick",
     "        if (0xA000..0xC000).contains(&a) {\n            self.tick_to(t, ram);\n            if self.select & 0x10 != 0 {",
     "        if (0xA000..0xC000).contains(&a) {\n            if self.select & 0x10 != 0 {"),
    ("busy bit not read", "                    self.registers[0] & 0x06 | self.working as u8",
     "                    self.registers[0] & 0x06"),
    ("register zero reads back", "                return Some(if a & 0x7F != 0 {",
     "                return Some(if a & 0x7F == 0 {"),
    ("RAM reads during a capture", "            if self.working {\n                return Some(0x00);\n            }",
     "            if self.working {\n                return Some(0xFF);\n            }"),
    ("RAM bank read off by one", "return Some(ram[(self.select << 13) | (a & 0x1FFF)]);",
     "return Some(ram[((self.select & 1) << 13) | (a & 0x1FFF)]);"),
    ("ROM window banks everything",
     "        if a < 0x4000 {\n            return Some(rom[a]);\n        }\n        if a < 0x8000 {",
     "        if a < 0x8000 {\n            return Some(rom[a]);\n        }\n        if a < 0x8000 {"),
    ("ROM bank read five bits",
     "return Some(rom[((self.romb & self.rom_mask) << 14) | (a & 0x3FFF)]);",
     "return Some(rom[((self.romb & 0x0F) << 14) | (a & 0x3FFF)]);"),
    ("other addresses answer",
     "            return Some(ram[(self.select << 13) | (a & 0x1FFF)]);\n        }\n        None",
     "            return Some(ram[(self.select << 13) | (a & 0x1FFF)]);\n        }\n        Some(0)"),
    ("RAM key low nibble", "            self.ram_open = value == 0x0A;",
     "            self.ram_open = value & 0x0F == 0x0A;"),
    ("ROM bank write five bits", "            self.romb = (value & 0x3F) as usize;",
     "            self.romb = (value & 0x1F) as usize;"),
    ("RAM bank four bits", "            self.select = (value & 0x1F) as usize;",
     "            self.select = (value & 0x0F) as usize;"),
    ("write does not tick",
     "        } else if (0xA000..0xC000).contains(&a) {\n            self.tick_to(t, ram);\n            if self.select & 0x10 != 0 {",
     "        } else if (0xA000..0xC000).contains(&a) {\n            if self.select & 0x10 != 0 {"),
    ("registers short on write", "                if register < self.registers.len() {",
     "                if register < 0x30 {"),
    ("trigger on any register", "                if register == 0 {", "                if register == 1 {"),
    ("restart during a capture", "                    if value & 1 != 0 && !self.working {",
     "                    if value & 1 != 0 {"),
    ("stop does not stop", "                    self.working = value & 1 != 0;",
     "                    self.working = true;"),
    ("RAM writable during a capture", "            } else if self.ram_open && !self.working {",
     "            } else if self.ram_open {"),
    ("RAM writable without a key", "            } else if self.ram_open && !self.working {",
     "            } else if !self.working {"),
    ("RAM bank write off by one",
     "                ram[(self.select << 13) | (a & 0x1FFF)] = value;",
     "                ram[((self.select & 1) << 13) | (a & 0x1FFF)] = value;"),
    ("RAM key window wide", "        if a < 0x2000 {\n            self.ram_open = value == 0x0A;",
     "        if a < 0x1000 {\n            self.ram_open = value == 0x0A;"),
    ("ROM bank window low", "        } else if a < 0x4000 {\n            self.romb = (value & 0x3F) as usize;",
     "        } else if a < 0x3000 {\n            self.romb = (value & 0x3F) as usize;"),
    ("RAM bank window low", "        } else if a < 0x6000 {\n            self.select = (value & 0x1F) as usize;",
     "        } else if a < 0x5000 {\n            self.select = (value & 0x1F) as usize;"),
]]

# the camera in the board's state: every field away from its power-on value, so a field left
# out of the serialized state shows in tests/camera.rs's state tests
FAULTS += [("chip: camera state: loses the " + name, CAM,
            "    " + decl, "    #[serde(skip)]\n    " + decl)
           for name, decl in [
               ("RAM key", "pub ram_open: bool,"),
               ("ROM bank", "pub romb: usize,"),
               ("RAM bank", "pub select: usize,"),
               ("registers", "pub registers: Vec<u8>,"),
               ("PHI", "pub phi_t: u64,"),
               ("working", "pub working: bool,"),
               ("unfinished", "pub unfinished: bool,"),
               ("since", "pub since: i64,"),
               ("clock", "pub clock: i64,"),
               ("read-from", "pub read_from: i64,"),
               ("stored", "pub stored: i64,"),
               ("taken", "pub taken: Vec<u8>,"),
               ("light", "light: Vec<u8>,"),
           ]]

HDR = "src/cartridge/header.rs"
# The rules of points 1 to 4 and 5 to 7 of the carry (gameboy-python 561297f; hand-off-gb-cart):
# the VRAM DMA and run_frames, images of any size and the MMM01's menu, the MBC3's clock
# trailers and load_ram's answers, the MBC7, the MBC6, the TAMA5, the header types and the new
# chips' state fields. The Huc3::load_trailer exact length is not counted: it sits behind
# mod.rs's own exact-length check, so a longer trailer never reaches it.
FAULTS += [("chip: " + name, file, old, new) for name, file, old, new in [
    ('DMA destination keeps only five high bits', 'src/board.rs', 'self.hdma_dst = (self.hdma_dst & 0x00F0) | (value << 8);', 'self.hdma_dst = (self.hdma_dst & 0x00F0) | ((value & 0x1F) << 8);'),
    ('DMA runs on past $FFFF', 'src/board.rs', 'if self.hdma_blocks == 0 || self.hdma_dst == 0 {', 'if self.hdma_blocks == 0 {'),
    ('DMA past $FFFF keeps hblank armed', 'src/board.rs', 'if self.hdma_blocks == 0 || self.hdma_dst == 0 {\n                // done, or past $FFFF\n                self.hdma_hblank = false;\n                break;\n            }', 'if self.hdma_blocks == 0 || self.hdma_dst == 0 {\n                // done, or past $FFFF\n            }'),
    ('run_frames frame time doubled', 'src/board.rs', 'let end = self.hw.t + DOTS_PER_FRAME as u64;', 'let end = self.hw.t + 2 * DOTS_PER_FRAME as u64;'),
    ('run_frames runs one frame only', 'src/board.rs', 'for _ in 0..frames {', 'for _ in 0..1 {'),
    ('odd image not filled to a power of two', 'src/cartridge/mod.rs', 'let whole = padded.len().next_power_of_two();', 'let whole = padded.len();'),
    ('odd image filled with $00', 'src/cartridge/mod.rs', 'padded.resize(whole, 0xFF);', 'padded.resize(whole, 0x00);'),
    ('MMM01 menu one bank too high', 'src/cartridge/mod.rs', 'let menu = (rom.len() / 0x4000).max(2) - 2; // the last 32 KiB of the image as given', 'let menu = (rom.len() / 0x4000).max(2) - 1; // the last 32 KiB of the image as given'),
    ('MMM01 menu of the filled image', 'src/cartridge/mod.rs', 'let menu = (rom.len() / 0x4000).max(2) - 2; // the last 32 KiB of the image as given', 'let menu = (rom.len().next_power_of_two() / 0x4000).max(2) - 2; // the last 32 KiB of the image as given'),
    ('MBC3 44-byte trailer not searched', 'src/cartridge/mod.rs', 'pub const RTC_TRAILERS: [usize; 2] = [48, 44];', 'pub const RTC_TRAILERS: [usize; 2] = [48, 48];'),
    ('MBC3 trailer only over its own RAM size', 'src/cartridge/mod.rs', 'if size == ram_len + length || size % 0x2000 == length {', 'if size == ram_len + length {'),
    ('MBC3 trailer left in the RAM copy', 'src/cartridge/mod.rs', '                    size -= length;\n                    break;', '                    break;'),
    ('MBC3 trailer searched without a timer', 'src/cartridge/mod.rs', 'if matches!(self.mapper, Mapper::Mbc3(_)) && self.header.has_timer {', 'if matches!(self.mapper, Mapper::Mbc3(_)) {'),
    ('MBC3 live clock words unmasked', 'src/cartridge/mod.rs', 'self.live[i] = (words[i] & CLOCK_BITS[i]) as i64;', 'self.live[i] = words[i] as i64;'),
    ('MBC3 latched clock words unmasked', 'src/cartridge/mod.rs', 'self.latched[i] = (words[5 + i] & CLOCK_BITS[i]) as i64;', 'self.latched[i] = words[5 + i] as i64;'),
    ('MBC3 saved-at ignored', 'src/cartridge/mod.rs', '        let saved_at = trailer[40..]\n            .iter()\n            .rev()\n            .fold(0u64, |acc, &b| (acc << 8) | b as u64);', '        let saved_at = 0u64;'),
    ('MBC3 loaded clock does not advance', 'src/cartridge/mod.rs', '        if !self.halted() {\n            // the battery kept it running while the console was off', '        if false {\n            // the battery kept it running while the console was off'),
    ('MBC3 seconds write leaves frozen', 'src/cartridge/mod.rs', "            self.frozen = 0.0; // a halted one's too (OBSERVED: SameBoy)", '            // frozen not cleared (fault)'),
    ('MBC30 ROM bank mask seven bits', 'src/cartridge/mod.rs', 'let bits = if rom_len > 0x200000 || ram_len > 0x8000 {', 'let bits = if false && (rom_len > 0x200000 || ram_len > 0x8000) {'),
    ('load_ram fits always true', 'src/cartridge/mod.rs', '        let fits = size == ram_len;', '        let fits = true;'),
    ('HuC3 trailer length not exact', 'src/cartridge/mod.rs', '            if trailer.len() == HUC3_TRAILER && trailer.starts_with(&HUC3_TAG) {', '            if trailer.starts_with(&HUC3_TAG) {'),
    ('HuC3 bare RAM with junk taken', 'src/cartridge/mod.rs', '            return huc_fits && trailer.is_empty();', '            return huc_fits;'),
    ('header: $FD TAMA5 without battery', 'src/cartridge/header.rs', '0xFD => (Tama5, true, true, true, false),', '0xFD => (Tama5, true, false, true, false),'),
    ('mbc6 saves its RAM alone', 'src/cartridge/mod.rs', 'Mapper::Mbc6(m) => Some(m.save(&self.ram)),', 'Mapper::Mbc6(m) => {\n                let _ = m;\n                Some(self.ram.clone())\n            }'),
    ('mbc6 trailer length not exact', 'src/cartridge/mod.rs', '            if trailer.len() == MBC6_TRAILER && trailer.starts_with(&MBC6_TAG) {', '            if trailer.len() == MBC6_TRAILER {'),
    ('mbc6 load forgets protection', 'src/cartridge/mod.rs', 'm.flash.protected = lasting[0] != 0;', 'm.flash.protected = false;'),
    ('mbc6 load forgets the flash data', 'src/cartridge/mod.rs', '                m.flash\n                    .data\n                    .copy_from_slice(&lasting[1 + mbc6::HIDDEN_SIZE..]);', '                m.flash.data.fill(0xFF);'),
    ('mbc6 bare RAM with junk taken', 'src/cartridge/mod.rs', '            return mbc_fits && trailer.is_empty();', '            return mbc_fits;'),
    ('mbc6 ROM mask in 16 KiB banks', 'src/cartridge/mod.rs', 'let mask = (cart.rom.len() / 0x2000).max(1) - 1;', 'let mask = (cart.rom.len() / 0x4000).max(1) - 1;'),
    ('mbc7 93LC56 for every ROM size', 'src/cartridge/mod.rs', 'let words = if cart.rom.len() > 0x100000 { 256 } else { 128 };', 'let words = 128;'),
    ('mbc7 EEPROM starts at 0', 'src/cartridge/mod.rs', 'cart.ram = vec![0xFF; 2 * words]; // an erased word is $FFFF; low byte first', 'cart.ram = vec![0x00; 2 * words]; // an erased word is $FFFF; low byte first'),
    ('tama5 trailer length not exact', 'src/cartridge/mod.rs', '            if trailer.len() == TAMA5_TRAILER && trailer.starts_with(&TAMA5_TAG) {', '            if trailer.starts_with(&TAMA5_TAG) {'),
    ('tama5 load forgets the counting switch', 'src/cartridge/mod.rs', 'm.clock.counting = rest[0] & 1 != 0;', 'm.clock.counting = true;'),
    ('tama5 load alarm on the counting bit', 'src/cartridge/mod.rs', 'm.clock.alarm_on = rest[0] & 2 != 0;', 'm.clock.alarm_on = rest[0] & 1 != 0;'),
    ('tama5 load does not mask WIRED', 'src/cartridge/mod.rs', '                    m.clock.pages[i] =\n                        value & tama5::WIRED[i / tama5::PAGE_SIZE][i % tama5::PAGE_SIZE];', '                    m.clock.pages[i] = value;'),
    ('tama5 loaded phase not wrapped', 'src/cartridge/mod.rs', 'm.clock.phase = phase as u64 % tama5::SECOND_T;', 'm.clock.phase = phase as u64;'),
    ('tama5 bare RAM with junk taken', 'src/cartridge/mod.rs', '            return tama_fits && trailer.is_empty();', '            return tama_fits;'),
    ('tama5 RAM not 32 bytes', 'src/cartridge/mod.rs', 'cart.ram = vec![0u8; tama5::RAM_SIZE];', 'cart.ram = vec![0x55u8; tama5::RAM_SIZE];'),
    ('tama5 not ticked by the cartridge', 'src/cartridge/mod.rs', '            Mapper::Tama5(m) => m.tick_to(t),', '            Mapper::Tama5(m) => {\n                let _ = (m, t);\n            }'),
    ('tama5 saves its RAM alone', 'src/cartridge/mod.rs', 'Mapper::Tama5(m) => Some(m.save(&self.ram)),', 'Mapper::Tama5(m) => {\n                let _ = m;\n                Some(self.ram.clone())\n            }'),
    ('mbc7 word time 3 ms', 'src/cartridge/mbc7.rs', 'pub const WORD_T: u64 = 4 * T_PER_MS;', 'pub const WORD_T: u64 = 3 * T_PER_MS;'),
    ('mbc7 ERAL 7 ms', 'src/cartridge/mbc7.rs', 'pub const ERASE_ALL_T: u64 = 8 * T_PER_MS;', 'pub const ERASE_ALL_T: u64 = 7 * T_PER_MS;'),
    ('mbc7 WRAL 15 ms', 'src/cartridge/mbc7.rs', 'pub const WRITE_ALL_T: u64 = 16 * T_PER_MS;', 'pub const WRITE_ALL_T: u64 = 15 * T_PER_MS;'),
    ('mbc7 programs without EWEN', 'src/cartridge/mbc7.rs', '            if self.phase == LOADED && self.enabled {', '            if self.phase == LOADED {'),
    ('mbc7 programs from IDLE', 'src/cartridge/mbc7.rs', '            if self.phase == LOADED && self.enabled {', '            if self.phase == IDLE && self.enabled {'),
    ('mbc7 CS low keeps the phase', 'src/cartridge/mbc7.rs', '                self.program(t, data);\n            }\n            self.phase = IDLE;', '                self.program(t, data);\n            }'),
    ('mbc7 clocks while busy count', 'src/cartridge/mbc7.rs', '} else if self.cs && clk && !self.clk && !self.busy(t) {', '} else if self.cs && clk && !self.clk {'),
    ('mbc7 clocks without CS', 'src/cartridge/mbc7.rs', '} else if self.cs && clk && !self.clk && !self.busy(t) {', '} else if clk && !self.clk && !self.busy(t) {'),
    ('mbc7 DO low with CS low', 'src/cartridge/mbc7.rs', '        if !self.cs {\n            return 1;\n        }', '        if !self.cs {\n            return 0;\n        }'),
    ('mbc7 dummy bit 1', 'src/cartridge/mbc7.rs', '            return if self.count != 0 {\n                (self.shift >> (16 - self.count)) as u8 & 1\n            } else {\n                0\n            };', '            return if self.count != 0 {\n                (self.shift >> (16 - self.count)) as u8 & 1\n            } else {\n                1\n            };'),
    ('mbc7 read output shifted one', 'src/cartridge/mbc7.rs', '(self.shift >> (16 - self.count)) as u8 & 1', '(self.shift >> (15 - self.count)) as u8 & 1'),
    ('mbc7 busy reads 1', 'src/cartridge/mbc7.rs', '        if self.busy(t) {\n            0\n        } else {\n            1\n        }', '        if self.busy(t) {\n            1\n        } else {\n            0\n        }'),
    ('mbc7 start bit inverted', 'src/cartridge/mbc7.rs', '            if di {\n                // the start bit', '            if !di {\n                // the start bit'),
    ('mbc7 read does not go on', 'src/cartridge/mbc7.rs', 'self.pending += 1; // the next word follows without a gap', 'self.pending += 0; // the next word follows without a gap'),
    ('mbc7 shifts in the other way', 'src/cartridge/mbc7.rs', 'self.shift = self.shift << 1 | di as u32;', 'self.shift = self.shift >> 1 | di as u32;'),
    ('mbc7 DATA ends at 15 bits', 'src/cartridge/mbc7.rs', 'if self.phase == DATA && self.count == 16 {', 'if self.phase == DATA && self.count == 15 {'),
    ('mbc7 COMMAND ends at 9 bits', 'src/cartridge/mbc7.rs', '} else if self.phase == COMMAND && self.count == 10 {', '} else if self.phase == COMMAND && self.count == 9 {'),
    ('mbc7 READ opcode 3', 'src/cartridge/mbc7.rs', '        if opcode == 2 {', '        if opcode == 3 {'),
    ('mbc7 READ address 7 bits', 'src/cartridge/mbc7.rs', 'self.pending = command & 0xFF;', 'self.pending = command & 0x7F;'),
    ('mbc7 WRAL not a write', 'src/cartridge/mbc7.rs', '} else if opcode == 1 || wide == 1 {', '} else if opcode == 1 || wide == 0 {'),
    ('mbc7 ERAL not an erase', 'src/cartridge/mbc7.rs', '} else if opcode == 3 || wide == 2 {', '} else if opcode == 3 || wide == 3 {'),
    ('mbc7 EWEN enables on the wrong opcode', 'src/cartridge/mbc7.rs', 'self.enabled = wide == 3;', 'self.enabled = wide == 2;'),
    ('mbc7 read does not wrap words', 'src/cartridge/mbc7.rs', '    fn word(data: &[u8], index: u32) -> u32 {\n        let words = (data.len() / 2) as u32;\n        let at = (index % words) as usize * 2;', '    fn word(data: &[u8], index: u32) -> u32 {\n        let words = (data.len() / 2) as u32;\n        let at = index as usize * 2;'),
    ('mbc7 store does not wrap words', 'src/cartridge/mbc7.rs', '    fn store(data: &mut [u8], index: u32, value: u32) {\n        let words = (data.len() / 2) as u32;\n        let at = (index % words) as usize * 2;', '    fn store(data: &mut [u8], index: u32, value: u32) {\n        let words = (data.len() / 2) as u32;\n        let at = index as usize * 2;'),
    ('mbc7 ERAL erases one word', 'src/cartridge/mbc7.rs', 'for index in 0..(data.len() / 2) as u32 {', 'for index in 0..1 {'),
    ('mbc7 word and chip programs swapped', 'src/cartridge/mbc7.rs', 'if self.pending >> 8 != 0 {', 'if self.pending >> 8 == 0 {'),
    ('mbc7 ERAL and WRAL times swapped', 'src/cartridge/mbc7.rs', '            if self.pending >> 6 == 1 {\n                WRITE_ALL_T\n            } else {\n                ERASE_ALL_T\n            }', '            if self.pending >> 6 == 1 {\n                ERASE_ALL_T\n            } else {\n                WRITE_ALL_T\n            }'),
    ('mbc7 registers need both enables', 'src/cartridge/mbc7.rs', 'if a >= 0xB000 || !(self.enable1 && self.enable2) {', 'if a >= 0xB000 {'),
    ('mbc7 enable1 value 0x0B', 'src/cartridge/mbc7.rs', 'self.enable1 = value == 0x0A;', 'self.enable1 = value == 0x0B;'),
    ('mbc7 enable2 value 0x41', 'src/cartridge/mbc7.rs', 'self.enable2 = value == 0x40;', 'self.enable2 = value == 0x41;'),
    ('mbc7 register from bits 4-8', 'src/cartridge/mbc7.rs', '            let register = (a >> 4) & 0x0F;\n            return Some(match register {', '            let register = (a >> 4) & 0x1F;\n            return Some(match register {'),
    ('mbc7 sensor erase 0x54', 'src/cartridge/mbc7.rs', 'if value == 0x55 {', 'if value == 0x54 {'),
    ('mbc7 sensor latches again', 'src/cartridge/mbc7.rs', 'if value == 0xAA && !self.latched {', 'if value == 0xAA {'),
    ('mbc7 X sign', 'src/cartridge/mbc7.rs', 'self.x = (LEVEL - self.tilt_x) as u16;', 'self.x = (LEVEL + self.tilt_x) as u16;'),
    ('mbc7 Y sign', 'src/cartridge/mbc7.rs', 'self.y = (LEVEL + self.tilt_y) as u16;', 'self.y = (LEVEL - self.tilt_y) as u16;'),
    ('mbc7 level', 'src/cartridge/mbc7.rs', 'pub const LEVEL: i32 = 0x81D0;', 'pub const LEVEL: i32 = 0x81D1;'),
    ('mbc7 sample starts at 0', 'src/cartridge/mbc7.rs', '            x: ERASED,\n            y: ERASED,', '            x: 0,\n            y: 0,'),
    ('mbc7 register 6 reads FF', 'src/cartridge/mbc7.rs', '                6 => 0x00,', '                6 => 0xFF,'),
    ('mbc7 pins CS bit', 'src/cartridge/mbc7.rs', '(e.cs as u8) << 7 | (e.clk as u8) << 6 | (e.di as u8) << 1 | e.output(t)', '(e.cs as u8) << 6 | (e.clk as u8) << 6 | (e.di as u8) << 1 | e.output(t)'),
    ('mbc7 pins CLK bit', 'src/cartridge/mbc7.rs', '(e.cs as u8) << 7 | (e.clk as u8) << 6 | (e.di as u8) << 1 | e.output(t)', '(e.cs as u8) << 7 | (e.clk as u8) << 5 | (e.di as u8) << 1 | e.output(t)'),
    ('mbc7 pins DI bit', 'src/cartridge/mbc7.rs', '(e.cs as u8) << 7 | (e.clk as u8) << 6 | (e.di as u8) << 1 | e.output(t)', '(e.cs as u8) << 7 | (e.clk as u8) << 6 | (e.di as u8) << 2 | e.output(t)'),
    ('mbc7 X low and high swapped', 'src/cartridge/mbc7.rs', '                2 => self.x as u8,\n                3 => (self.x >> 8) as u8,', '                2 => (self.x >> 8) as u8,\n                3 => self.x as u8,'),
    ('mbc7 Y low and high swapped', 'src/cartridge/mbc7.rs', '                4 => self.y as u8,\n                5 => (self.y >> 8) as u8,', '                4 => (self.y >> 8) as u8,\n                5 => self.y as u8,'),
    ('mbc6 status protect bit 2', 'src/cartridge/mbc6.rs', 'return 0x80 | (self.protected as u8) << 1;', 'return 0x80 | (self.protected as u8) << 2;'),
    ('mbc6 identity byte 0', 'src/cartridge/mbc6.rs', '                0 => 0xC2,', '                0 => 0xC1,'),
    ('mbc6 identity byte 1', 'src/cartridge/mbc6.rs', '                1 => 0x81,', '                1 => 0x80,'),
    ('mbc6 identity F mask', 'src/cartridge/mbc6.rs', 'return match address & 0x0F {', 'return match address & 0x1F {'),
    ('mbc6 hidden shows first 128 only', 'src/cartridge/mbc6.rs', 'return self.hidden[address % HIDDEN_SIZE];', 'return self.hidden[address & 0x7F];'),
    ('mbc6 PROGRAM mode ignored', 'src/cartridge/mbc6.rs', '        if self.mode == PROGRAM {\n            self.program(address, value, write_enable);', '        if false {\n            self.program(address, value, write_enable);'),
    ('mbc6 $F0 does not reset', 'src/cartridge/mbc6.rs', '        } else if value == 0xF0 {\n            self.reset();', '        } else if value == 0xF0 {\n            self.step = 0;'),
    ('mbc6 step 0 looks for $A0', 'src/cartridge/mbc6.rs', 'self.step = (address == 0x5555 && value == 0xAA) as u8;', 'self.step = (address == 0x5555 && value == 0xA0) as u8;'),
    ('mbc6 step 1 looks for $54', 'src/cartridge/mbc6.rs', 'self.step = if address == 0x2AAA && value == 0x55 {', 'self.step = if address == 0x2AAA && value == 0x54 {'),
    ('mbc6 step 1 looks at $2AAB', 'src/cartridge/mbc6.rs', 'self.step = if address == 0x2AAA && value == 0x55 {', 'self.step = if address == 0x2AAB && value == 0x55 {'),
    ('mbc6 step 1 not taken', 'src/cartridge/mbc6.rs', '} else if self.step == 1 {', '} else if self.step == 3 {'),
    ('mbc6 command address not checked', 'src/cartridge/mbc6.rs', '} else if address != 0x5555 {', '} else if false {'),
    ('mbc6 first branch not taken', 'src/cartridge/mbc6.rs', '} else if first == 0 {', '} else if first != 0 {'),
    ('mbc6 $90 identify not heard', 'src/cartridge/mbc6.rs', '            if value == 0x90 {', '            if value == 0x91 {'),
    ('mbc6 $A0 program not heard', 'src/cartridge/mbc6.rs', '            } else if value == 0xA0 {', '            } else if value == 0xA1 {'),
    ('mbc6 first bytes not kept', 'src/cartridge/mbc6.rs', '            } else if FIRST.contains(&value) {', '            } else if false {'),
    ('mbc6 second pairs not checked', 'src/cartridge/mbc6.rs', '        } else if SECOND.contains(&(first, value)) {', '        } else if first != 0 {'),
    ('mbc6 $77 hidden not shown', 'src/cartridge/mbc6.rs', '            if value == 0x77 {', '            if value == 0x78 {'),
    ('mbc6 $E0 programs flash', 'src/cartridge/mbc6.rs', '                self.start_program(true);', '                self.start_program(false);'),
    ('mbc6 $10 erases one sector', 'src/cartridge/mbc6.rs', 'self.erase(0..FLASH_SIZE / SECTOR, write_enable);', 'self.erase(0..1, write_enable);'),
    ('mbc6 $04 clears hidden to 0', 'src/cartridge/mbc6.rs', '                        self.hidden.fill(0xFF);', '                        self.hidden.fill(0x00);'),
    ('mbc6 protect bit 0x40', 'src/cartridge/mbc6.rs', 'self.protected = value == 0x20;', 'self.protected = value == 0x40;'),
    ('mbc6 pair commands ignore write enable', 'src/cartridge/mbc6.rs', '                if write_enable {\n                    if value == 0x04 {', '                if true {\n                    if value == 0x04 {'),
    ('mbc6 lock ignores protection', 'src/cartridge/mbc6.rs', 'sector == 0 && (self.protected || !write_enable)', 'sector == 0 && !write_enable'),
    ('mbc6 lock ignores write enable', 'src/cartridge/mbc6.rs', 'sector == 0 && (self.protected || !write_enable)', 'sector == 0 && self.protected'),
    ('mbc6 lock on sector 1', 'src/cartridge/mbc6.rs', 'sector == 0 && (self.protected || !write_enable)', 'sector == 1 && (self.protected || !write_enable)'),
    ('mbc6 erase fills 0', 'src/cartridge/mbc6.rs', 'self.data[sector * SECTOR..(sector + 1) * SECTOR].fill(0xFF);', 'self.data[sector * SECTOR..(sector + 1) * SECTOR].fill(0x00);'),
    ('mbc6 block starts at base 0', 'src/cartridge/mbc6.rs', '        self.base = -1;\n        self.filled = 0;', '        self.base = 0;\n        self.filled = 0;'),
    ('mbc6 block offset always 0', 'src/cartridge/mbc6.rs', 'let offset = address % PAGE;', 'let offset = 0;'),
    ('mbc6 block never full', 'src/cartridge/mbc6.rs', 'if self.filled == u128::MAX {', 'if self.filled == u128::MAX - 1 {'),
    ('mbc6 $F1 leaves instead of $F0', 'src/cartridge/mbc6.rs', '        if self.filled == u128::MAX {\n            if value == 0xF0 {', '        if self.filled == u128::MAX {\n            if value == 0xF1 {'),
    ('mbc6 store on any later write', 'src/cartridge/mbc6.rs', '} else if address - offset == self.base as usize && offset == PAGE - 1 {', '} else if address - offset == self.base as usize {'),
    ('mbc6 hidden target swapped', 'src/cartridge/mbc6.rs', 'if self.hidden_target {', 'if !self.hidden_target {'),
    ('mbc6 hidden base mod 128', 'src/cartridge/mbc6.rs', 'let base = (self.base as usize) % HIDDEN_SIZE;', 'let base = (self.base as usize) % 0x80;'),
    ('mbc6 hidden write ignores write enable', 'src/cartridge/mbc6.rs', '            if write_enable {\n                for (i, &value) in self.block.iter().enumerate() {\n                    self.hidden[base + i] &= value;', '            if true {\n                for (i, &value) in self.block.iter().enumerate() {\n                    self.hidden[base + i] &= value;'),
    ('mbc6 data store ignores locks', 'src/cartridge/mbc6.rs', 'if !self.locked(base / SECTOR, write_enable) {', 'if true {'),
    ('mbc6 data program ORs bits', 'src/cartridge/mbc6.rs', 'self.data[base + i] &= value;', 'self.data[base + i] |= value;'),
    ('mbc6 ROM bank bit 6 hides', 'src/cartridge/mbc6.rs', 'if bank & 0x80 != 0 {', 'if bank & 0x40 != 0 {'),
    ('mbc6 disabled flash read as enabled', 'src/cartridge/mbc6.rs', '            if flash {\n                if self.flash_enabled {\n                    let address = ((bank & 0x7F) as usize) << 13 | (a & 0x1FFF);', '            if flash {\n                if true {\n                    let address = ((bank & 0x7F) as usize) << 13 | (a & 0x1FFF);'),
    ('mbc6 flash read address shifted by 12', 'src/cartridge/mbc6.rs', '            if flash {\n                if self.flash_enabled {\n                    let address = ((bank & 0x7F) as usize) << 13 | (a & 0x1FFF);', '            if flash {\n                if self.flash_enabled {\n                    let address = ((bank & 0x7F) as usize) << 12 | (a & 0x1FFF);'),
    ('mbc6 write to disabled flash', 'src/cartridge/mbc6.rs', '            if flash && self.flash_enabled {\n                let address = ((bank & 0x7F) as usize) << 13 | (a & 0x1FFF);', '            if flash {\n                let address = ((bank & 0x7F) as usize) << 13 | (a & 0x1FFF);'),
    ('mbc6 RAM enable 0x0B', 'src/cartridge/mbc6.rs', 'self.ram_enabled = value & 0x0F == 0x0A;', 'self.ram_enabled = value & 0x0F == 0x0B;'),
    ('mbc6 RAM bank A 2 bits', 'src/cartridge/mbc6.rs', 'self.ram_a = (value & 0x07) as usize;', 'self.ram_a = (value & 0x03) as usize;'),
    ('mbc6 RAM bank B 2 bits', 'src/cartridge/mbc6.rs', 'self.ram_b = (value & 0x07) as usize;', 'self.ram_b = (value & 0x03) as usize;'),
    ('mbc6 flash enable bit 1', 'src/cartridge/mbc6.rs', 'self.flash_enabled = value & 1 != 0;', 'self.flash_enabled = value & 2 != 0;'),
    ('mbc6 write enable bit 1', 'src/cartridge/mbc6.rs', 'self.write_enable = value & 1 != 0;', 'self.write_enable = value & 2 != 0;'),
    ('mbc6 bank A 7 bits', 'src/cartridge/mbc6.rs', 'self.bank_a = value;', 'self.bank_a = value & 0x7F;'),
    ('mbc6 flash A bit 0', 'src/cartridge/mbc6.rs', 'self.flash_a = value & 0x08 != 0;', 'self.flash_a = value & 0x01 != 0;'),
    ('mbc6 bank B stays 0', 'src/cartridge/mbc6.rs', 'self.bank_b = value;', 'self.bank_b = 0;'),
    ('mbc6 flash B inverted', 'src/cartridge/mbc6.rs', 'self.flash_b = value & 0x08 != 0;', 'self.flash_b = value & 0x08 == 0;'),
    ('mbc6 window split at $7000', 'src/cartridge/mbc6.rs', 'if address < 0x6000 {', 'if address < 0x7000 {'),
    ('mbc6 RAM window A uses B', 'src/cartridge/mbc6.rs', '        let bank = if address < 0xB000 {\n            self.ram_a', '        let bank = if address < 0xB000 {\n            self.ram_b'),
    ('mbc6 RAM offset modulo half', 'src/cartridge/mbc6.rs', '((bank << 12) | (address & 0x0FFF)) % ram_len', '((bank << 12) | (address & 0x0FFF)) % (ram_len / 2)'),
    ('mbc6 RAM read without RAM enable', 'src/cartridge/mbc6.rs', '            if self.ram_enabled && !ram.is_empty() {\n                return Some(ram[self.ram_offset(a, ram.len())]);', '            if !ram.is_empty() {\n                return Some(ram[self.ram_offset(a, ram.len())]);'),
    ('mbc6 RAM write without RAM enable', 'src/cartridge/mbc6.rs', '} else if (0xA000..0xC000).contains(&a) && self.ram_enabled && !ram.is_empty() {\n            let offset = self.ram_offset(a, ram.len());', '} else if (0xA000..0xC000).contains(&a) && !ram.is_empty() {\n            let offset = self.ram_offset(a, ram.len());'),
    ('mbc6 save blank only when protected', 'src/cartridge/mbc6.rs', 'let blank = !f.protected\n            && f.data.iter().all(|&b| b == 0xFF)', 'let blank = f.protected\n            && f.data.iter().all(|&b| b == 0xFF)'),
    ('mbc6 save protection inverted', 'src/cartridge/mbc6.rs', 'data.push(f.protected as u8);', 'data.push(!f.protected as u8);'),
    ('tama5 new power-on loses time', 'src/cartridge/tama5.rs', 'let passed = if t >= self.now { t - self.now } else { t };', 'let passed = if t >= self.now { t - self.now } else { 0 };'),
    ('tama5 clock counts while stopped', 'src/cartridge/tama5.rs', '        if self.counting {\n            let total = self.phase + passed;', '        if true {\n            let total = self.phase + passed;'),
    ('tama5 second is two seconds', 'src/cartridge/tama5.rs', 'let seconds = total / SECOND_T;', 'let seconds = total / (2 * SECOND_T);'),
    ('tama5 phase discarded', 'src/cartridge/tama5.rs', 'self.phase = total % SECOND_T;', 'self.phase = 0;'),
    ('tama5 only one second at a time', 'src/cartridge/tama5.rs', 'for _ in 0..seconds {', 'for _ in 0..1 {'),
    ('tama5 read past the page', 'src/cartridge/tama5.rs', '    pub fn read(&self, page: usize, register: usize) -> u8 {\n        if register < PAGE_SIZE {', '    pub fn read(&self, page: usize, register: usize) -> u8 {\n        if register <= PAGE_SIZE {'),
    ('tama5 write ignores WIRED', 'src/cartridge/tama5.rs', 'self.pages[page * PAGE_SIZE + register] = value & WIRED[page][register];', 'self.pages[page * PAGE_SIZE + register] = value;'),
    ('tama5 write masked by register 0', 'src/cartridge/tama5.rs', 'self.pages[page * PAGE_SIZE + register] = value & WIRED[page][register];', 'self.pages[page * PAGE_SIZE + register] = value & WIRED[page][0];'),
    ('tama5 units carry bit 9 lost', 'src/cartridge/tama5.rs', 'pub const UNITS_CARRY: u16 = 0b1010_1010_0000_0000;', 'pub const UNITS_CARRY: u16 = 0b1010_1000_1000_0000;'),
    ('tama5 tens carry 5 lost', 'src/cartridge/tama5.rs', 'pub const TENS_CARRY: u16 = 0b1010_0000;', 'pub const TENS_CARRY: u16 = 0b1000_0000;'),
    ('tama5 UNITS 0xA', 'src/cartridge/tama5.rs', 'pub const UNITS: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 0xB, 6, 0xD, 4, 0xF, 2];', 'pub const UNITS: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 0xC, 6, 0xD, 4, 0xF, 2];'),
    ('tama5 TENS 5 is 6', 'src/cartridge/tama5.rs', 'pub const TENS: [u8; 8] = [1, 2, 3, 4, 5, 0, 7, 2];', 'pub const TENS: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 2];'),
    ('tama5 February 27 days', 'src/cartridge/tama5.rs', 'pub const DAYS: [i32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];', 'pub const DAYS: [i32; 12] = [31, 27, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];'),
    ('tama5 tens carry inverted', 'src/cartridge/tama5.rs', '(carries >> digit) & 1 != 0', '((carries >> digit) & 1) == 0'),
    ('tama5 units never step', 'src/cartridge/tama5.rs', 'p[at] = UNITS[units as usize];', 'p[at] = units;'),
    ('tama5 seconds use the wrong carry mask', 'src/cartridge/tama5.rs', 'if self.step(0, &TENS, TENS_CARRY) && self.step(2, &TENS, TENS_CARRY) && self.next_hour() {', 'if self.step(0, &TENS, UNITS_CARRY) && self.step(2, &TENS, TENS_CARRY) && self.next_hour() {'),
    ('tama5 hour wraps at 12', 'src/cartridge/tama5.rs', 'self.put_hour(if hour < 24 { hour } else { 0 });', 'self.put_hour(if hour < 12 { hour } else { 0 });'),
    ('tama5 12-hour midnight shows 0', 'src/cartridge/tama5.rs', 'let h12 = if hour % 12 != 0 { hour % 12 } else { 12 };', 'let h12 = hour % 12;'),
    ('tama5 12-hour PM bit lost', 'src/cartridge/tama5.rs', 'tens |= (hour / 12) << 1;', 'tens |= 0 << 1;'),
    ('tama5 12-hour reading ignores PM', 'src/cartridge/tama5.rs', '(p[4] as i32 + 10 * (p[5] as i32 & 1)) % 12 + 12 * (p[5] as i32 >> 1)', '(p[4] as i32 + 10 * (p[5] as i32 & 3)) % 12 + 12 * (p[5] as i32 >> 1)'),
    ('tama5 24-hour reading drops tens', 'src/cartridge/tama5.rs', '            p[4] as i32 + 10 * p[5] as i32', '            p[4] as i32 + p[5] as i32'),
    ('tama5 24-hour put_hour swapped', 'src/cartridge/tama5.rs', '            tens = hour / 10;\n            units = hour % 10;', '            tens = hour % 10;\n            units = hour / 10;'),
    ('tama5 day of week stays', 'src/cartridge/tama5.rs', '(p[6] + 1) % 7,', '(p[6] + 0) % 7,'),
    ('tama5 leap years inverted', 'src/cartridge/tama5.rs', 'let days = if month == 2 && leap {', 'let days = if month == 2 && !leap {'),
    ('tama5 month rolls two on', 'src/cartridge/tama5.rs', '            day = 1;\n            month += 1;', '            day = 1;\n            month += 2;'),
    ('tama5 leap counter mod 2', 'src/cartridge/tama5.rs', 'self.pages[PAGE_SIZE + 0xB] = (self.pages[PAGE_SIZE + 0xB] + 1) & 3;', 'self.pages[PAGE_SIZE + 0xB] = (self.pages[PAGE_SIZE + 0xB] + 1) & 1;'),
    ('tama5 year digits step at the tens', 'src/cartridge/tama5.rs', 'self.step(0xB, &UNITS, 0);', 'self.step(0xC, &UNITS, 0);'),
    ('tama5 power-on day 0', 'src/cartridge/tama5.rs', 'pages[7] = 1;', 'pages[7] = 0;'),
    ('tama5 power-on month 0', 'src/cartridge/tama5.rs', 'pages[9] = 1;', 'pages[9] = 0;'),
    ('tama5 power-on 12-hour', 'src/cartridge/tama5.rs', 'pages[PAGE_SIZE + 0xA] = 1;', 'pages[PAGE_SIZE + 0xA] = 0;'),
    ('tama5 power-on stopped', 'src/cartridge/tama5.rs', '            counting: true,', '            counting: false,'),
    ('tama5 $40 keeps counting', 'src/cartridge/tama5.rs', '0x40 => self.clock.counting = false,', '0x40 => self.clock.counting = true,'),
    ('tama5 $41 keeps phase', 'src/cartridge/tama5.rs', 'self.clock.phase = 0; // HYPOTHESIS: the part of a second too', '// HYPOTHESIS: the part of a second too'),
    ('tama5 $41 keeps seconds units', 'src/cartridge/tama5.rs', 'self.clock.pages[0] = 0;\n                self.clock.pages[1] = 0;', 'self.clock.pages[1] = 0;'),
    ('tama5 $44 minutes swapped', 'src/cartridge/tama5.rs', 'self.clock.write(TIMER, 2, units);\n                self.clock.write(TIMER, 3, tens);', 'self.clock.write(TIMER, 2, tens);\n                self.clock.write(TIMER, 3, units);'),
    ('tama5 $45 hours mod 12', 'src/cartridge/tama5.rs', 'put_hour((units as i32 + 10 * tens as i32) % 24);', 'put_hour((units as i32 + 10 * tens as i32) % 12);'),
    ('tama5 $46 low nibble only', 'src/cartridge/tama5.rs', '0x46 => self.data_out = self.clock.pages[2] | self.clock.pages[3] << 4,', '0x46 => self.data_out = self.clock.pages[2],'),
    ('tama5 $47 nibbles swapped', 'src/cartridge/tama5.rs', 'self.data_out = (hour % 10) as u8 | ((hour / 10) as u8) << 4;', 'self.data_out = (hour / 10) as u8 | ((hour % 10) as u8) << 4;'),
    ('tama5 $50 alarm stays on', 'src/cartridge/tama5.rs', '0x50 => self.clock.alarm_on = false,', '0x50 => self.clock.alarm_on = true,'),
    ('tama5 $51 alarm stays off', 'src/cartridge/tama5.rs', '0x51 => self.clock.alarm_on = true,', '0x51 => self.clock.alarm_on = false,'),
    ('tama5 connector answers before $A', 'src/cartridge/tama5.rs', '            if !self.unlocked {\n                return Some(0xF0);', '            if !self.unlocked {\n                return Some(0xF1);'),
    ('tama5 ready register not F1', 'src/cartridge/tama5.rs', '0xA => 0xF1,', '0xA => 0xF0,'),
    ('tama5 data out low nibble high', 'src/cartridge/tama5.rs', '0xC => 0xF0 | self.data_out & 0x0F,', '0xC => 0xF0 | self.data_out >> 4,'),
    ('tama5 data out high nibble low', 'src/cartridge/tama5.rs', '0xD => 0xF0 | self.data_out >> 4,', '0xD => 0xF0 | self.data_out & 0x0F,'),
    ('tama5 register select keeps high bits', 'src/cartridge/tama5.rs', 'self.register = value & 0x0F;', 'self.register = value;'),
    ('tama5 $A register unlocks $B', 'src/cartridge/tama5.rs', 'if self.register == 0xA {\n                self.unlocked = true;', 'if self.register == 0xB {\n                self.unlocked = true;'),
    ('tama5 write before unlock kept', 'src/cartridge/tama5.rs', '        if !self.unlocked {\n            return;\n        }', '        if false {\n            return;\n        }'),
    ('tama5 ROM bank low 3 bits', 'src/cartridge/tama5.rs', '0x0 => self.romb = self.romb & 0x10 | nybble,', '0x0 => self.romb = self.romb & 0x10 | (nybble & 0x07),'),
    ('tama5 ROM bank high bit at bit 3', 'src/cartridge/tama5.rs', '0x1 => self.romb = self.romb & 0x0F | (nybble & 1) << 4,', '0x1 => self.romb = self.romb & 0x0F | (nybble & 1) << 3,'),
    ('tama5 data in low nibble lost', 'src/cartridge/tama5.rs', '0x4 => self.data_in = self.data_in & 0xF0 | nybble,', '0x4 => self.data_in = self.data_in & 0xF0,'),
    ('tama5 data in high nibble lost', 'src/cartridge/tama5.rs', '0x5 => self.data_in = self.data_in & 0x0F | nybble << 4,', '0x5 => self.data_in = self.data_in & 0x0F,'),
    ('tama5 command high nibble lost', 'src/cartridge/tama5.rs', '0x6 => self.command = self.command & 0x0F | nybble << 4,', '0x6 => self.command = self.command & 0x0F,'),
    ('tama5 command low nibble lost', 'src/cartridge/tama5.rs', 'self.command = self.command & 0xF0 | nybble;', 'self.command = self.command & 0xF0;'),
    ('tama5 command write does not tick', 'src/cartridge/tama5.rs', '                self.clock.tick_to(t);\n                self.execute(ram);', '                self.execute(ram);'),
    ('tama5 RAM store below $1E', 'src/cartridge/tama5.rs', 'if command < 0x20 {', 'if command < 0x1E {'),
    ('tama5 RAM fetch up to $40', 'src/cartridge/tama5.rs', '} else if command < 0x40 {', '} else if command < 0x41 {'),
    ('tama5 $70-$7F not echoed', 'src/cartridge/tama5.rs', '} else if command < 0x80 {\n            self.data_out = command;', '} else if command < 0x80 {\n            self.data_out = 0;'),
    ('tama5 clock command read/write swapped', 'src/cartridge/tama5.rs', 'if command & 1 != 0 {\n                self.data_out = self.clock.read(page, register);', 'if command & 1 == 0 {\n                self.data_out = self.clock.read(page, register);'),
    ('tama5 clock command one page bit', 'src/cartridge/tama5.rs', 'let page = ((command >> 1) & 3) as usize;', 'let page = ((command >> 1) & 1) as usize;'),
    ('tama5 clock register from high nibble', 'src/cartridge/tama5.rs', 'let register = (self.data_in & 0x0F) as usize;', 'let register = (self.data_in >> 4) as usize;'),
    ('tama5 clock write from low nibble', 'src/cartridge/tama5.rs', 'self.clock.write(page, register, self.data_in >> 4);', 'self.clock.write(page, register, self.data_in & 0x0F);'),
    ('tama5 save switches 0', 'src/cartridge/tama5.rs', 'let switches = clock.counting as u8 | (clock.alarm_on as u8) << 1;', 'let switches = 0u8;'),
    ('tama5 save pages short', 'src/cartridge/tama5.rs', 'out.extend_from_slice(&clock.pages);', 'out.extend_from_slice(&clock.pages[..PAGES * PAGE_SIZE - 1]);'),
    ('tama5 save phase 0', 'src/cartridge/tama5.rs', 'out.extend_from_slice(&(clock.phase as u32).to_le_bytes());', 'out.extend_from_slice(&0u32.to_le_bytes());'),
    ('state: loses the MBC7 latched', 'src/cartridge/mbc7.rs', '    pub latched: bool,', '    #[serde(skip)]\n    pub latched: bool,'),
    ('state: loses the MBC7 tilt_x', 'src/cartridge/mbc7.rs', '    pub tilt_x: i32,', '    #[serde(skip)]\n    pub tilt_x: i32,'),
    ('state: loses the MBC7 EEPROM pending', 'src/cartridge/mbc7.rs', '    pub pending: u32,', '    #[serde(skip)]\n    pub pending: u32,'),
    ('state: loses the MBC6 filled bits', 'src/cartridge/mbc6.rs', '    pub filled: u128,', '    #[serde(skip)]\n    pub filled: u128,'),
    ('state: loses the MBC6 first byte', 'src/cartridge/mbc6.rs', '    pub first: u8,', '    #[serde(skip)]\n    pub first: u8,'),
    ('state: loses the MBC6 flash mode', 'src/cartridge/mbc6.rs', '    pub mode: u8,', '    #[serde(skip)]\n    pub mode: u8,'),
    ('state: loses the TAMA5 counting', 'src/cartridge/tama5.rs', '    pub counting: bool,', '    #[serde(skip)]\n    pub counting: bool,'),
    ('state: loses the TAMA5 phase', 'src/cartridge/tama5.rs', '    pub phase: u64,', '    #[serde(skip)]\n    pub phase: u64,'),
    ('state: loses the TAMA5 pages', 'src/cartridge/tama5.rs', '    pub pages: Vec<u8>,', '    #[serde(skip)]\n    pub pages: Vec<u8>,'),
]]

# the camera's header type, judged by tests/camera.rs
FAULTS += [("chip: " + name, HDR, old, new) for name, old, new in [
    ('header: $FC camera as HuC3', '        0xFC => (Camera, true, true, false, false),', '        0xFC => (Huc3, true, true, true, false),'),
    ('header: $FC camera without battery', '        0xFC => (Camera, true, true, false, false),', '        0xFC => (Camera, true, false, false, false),'),
]]

#: seconds one table's lockstep may take under a fault before it counts as a hang (caught: the
#: fault changed what can be observed; the process group is killed by its id)
TABLE_LIMIT = 1800
#: ... and the unit tests (they take under a second)
TESTS_LIMIT = 120


def run(cmd, **kw) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def near_cargo_toml() -> None:
    """The tree's path dependencies, from the worktree's place."""
    cargo = TREE / "Cargo.toml"
    cargo.write_text(cargo.read_text().replace('path = "../', f'path = "{ROOT.parent}/'))


def chip_tests() -> tuple[str | None, list[str]]:
    """Build and run the tree's unit tests named below: (why it did not build, the
    tests that failed)."""
    command = ["cargo", "test", "--release", "-q",
               "--test", "board", "--test", "huc", "--test", "mbc7", "--test", "mbc6",
               "--test", "tama5", "--test", "camera", "--test", "edges",
               "--manifest-path", str(TREE / "Cargo.toml"), "--target-dir", str(TARGET)]
    build = run([*command, "--no-run"])
    if build.returncode:
        return build.stderr[-300:], []
    process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                               text=True, start_new_session=True)
    try:
        stdout, _ = process.communicate(timeout=TESTS_LIMIT)
    except subprocess.TimeoutExpired:
        os.killpg(process.pid, signal.SIGKILL)
        process.communicate()
        return None, ["hang"]
    if process.returncode == 0:
        return None, []
    failed = re.findall(r"^---- (\S+) stdout ----$", stdout, re.M)
    return None, failed or [f"exit status {process.returncode}"]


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
    if any(name.startswith("chip: ") and (not args.only or args.only in name) for name, *_ in FAULTS):
        run(["git", "-C", str(TREE), "checkout", "--", "."], check=True)
        near_cargo_toml()
        broken, failed = chip_tests()
        if broken or failed:
            print(f"FAIL: the unit tests do not pass without a fault: {broken or failed}")
            return 1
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
        near_cargo_toml()
        if name.startswith("chip: "):
            broken, failed = chip_tests()
            if broken:
                print(f"{name}: NOT JUDGED, BUILD FAILED {broken}", flush=True)
                unjudged.append(name)
                continue
            tried += 1
            caught += bool(failed)
            print(f"{name}: {'CAUGHT' if failed else 'MISSED'} ({len(failed)} tests{': ' + ', '.join(failed[:3]) if failed else ''})", flush=True)
            continue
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
