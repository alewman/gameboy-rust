#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Seeded faults: build the board with one single-line mutation at a time and check that the
lockstep gate catches each (a fault is caught when any case's trace differs from the reference's).

    python3 scripts/seeded_faults.py [--cases FILE ...] [--only NAME] [--jobs N]

The ``chip:`` faults (the cartridge rules of gameboy-python 228975f) are judged by the unit tests
instead (``tests/huc.rs`` and, for the camera, ``tests/camera.rs``), which must pass without a fault
first: caught when a test fails or hangs.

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
    ("HuC3 load: another's trailer taken", HUC, " && trailer.starts_with(&HUC3_TAG) {", " {"),
    ("HuC3 load: a short trailer taken", HUC, "if trailer.len() >= HUC3_TRAILER && ", "if !trailer.is_empty() || "),
    ("save without catching up", MOD, "        self.tick_to(t);\n        match", "        match"),
    ("HuC3 saves its RAM alone", MOD, "                data.extend(m.trailer());\n", "                let _ = m;\n"),
    ("HuC3 trailer not loaded", MOD, "m.load_trailer(&data[n..]);", "m.load_trailer(&[]);"),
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
    ("state: the old format number", "src/state.rs", 'b"GBRUST06"', 'b"GBRUST05"'),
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
     "let value: u8 = if !(14 <= y && y < 114 && 6 <= x && x < 122) {",
     "let value: u8 = if !(14 <= y && y < 114 && 7 <= x && x < 122) {"),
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
    ("negative edge held at zero", "let signal = weight * signal.max(-SWING).min(SWING);",
     "let signal = weight * signal.max(0).min(SWING);"),
    ("no positive swing", "let signal = weight * signal.max(-SWING).min(SWING);",
     "let signal = weight * signal.max(-SWING);"),
    ("output stops at the swing", "out.push((level + signal).max(0).min(SUPPLY));",
     "out.push((level + signal).max(0).min(SWING));"),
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
    ("dither stops a row early", "for i in 0..KEPT {", "for i in 0..KEPT - SIDE {"),
    ("reading halved", "let value = ((volts[i] * 256).div_euclid(FULL_SCALE)).min(255);",
     "let value = ((volts[i] * 128).div_euclid(FULL_SCALE)).min(255);"),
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
    """Build and run the tree's tests/huc.rs and tests/camera.rs: (why it did not build, the
    tests that failed)."""
    command = ["cargo", "test", "--release", "-q", "--test", "huc", "--test", "camera",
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
