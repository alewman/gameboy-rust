// SPDX-License-Identifier: MIT
//! Save states: the whole board, sound unit included (gameboy-python's `state.py` offers only a
//! comparison snapshot, `capture_board_state`, and no restore; this is the board's own).
//!
//! A state is the CPU's `CpuState` (sm83's, saved between steps, where the core's in-step fields
//! are idle) and every board register, memory, unit and in-flight countdown (`Hw`'s fields,
//! serde), bincode-encoded behind a header. Left out, and kept from the console the state is
//! loaded into: the cartridge ROM and header, the boot ROM and the machine row. The APU is
//! gb-apu-rust's, serialised whole through its `serde` feature (since `GBRUST02`; `GBRUST01`
//! states had no APU and are refused). An attached Super Game Boy (`Hw::sgb`, `sgb.rs`) is in
//! the state too, with the PPU's `taps` flag (since `GBRUST03`; `GBRUST02` states are refused),
//! and its border fade (since `GBRUST04`; the SGB's fields grew, `GBRUST03` states are refused).
//! `GBRUST05` since gb-apu-rust's state gained the AGB wave banks (`agb_wave`, the clean-room AGB
//! row; its old `wave_digits` field went): a `GBRUST04` state's APU no longer decodes, and is refused
//! by its header rather than by bincode failing on the field.
//! `GBRUST06` since the HuC1 and the HuC3 are in the state (`cartridge/huc.rs`) and an MMM01's
//! `rom_mask_bits` holds the mask in bits 0-4 (it was in bits 1-5): a `GBRUST05` state would
//! decode and map the wrong bank, and is refused.
//! `GBRUST08` since the MBC6 and its flash, the MBC7 and its EEPROM, the TAMA5 and its clock and
//! the camera are in the state (`cartridge/{mbc6,mbc7,tama5,camera}.rs`): a `GBRUST07` state (the
//! number the withdrawn camera carry took) or earlier is refused, and no migration is given: old
//! states do not matter now.
//! `GBRUST09` since `Hw::hdma_stopped`: a `GBRUST08` state lacks it, and is refused.
//! `GBRUST10` since `Ppu::first_frame`: a `GBRUST09` state is refused.
//! `GBRUST11` since gb-apu-rust's `Wave::byte`: a `GBRUST10` state's APU lacks it, and is refused.
//! `capture_board_state` is here too.

use bincode::Options;
use serde::{Deserialize, Serialize};
use sm83::CpuState;

use crate::board::{GameBoy, Hw};

const MAGIC: &[u8; 8] = b"GBRUST11";

#[derive(Serialize, Deserialize)]
struct Cpu {
    regs: [u8; 8],
    sp: u16,
    pc: u16,
    ie: u8,
    if_: u8,
    flags: [bool; 7],
    stop_if: u8,
}

impl Cpu {
    fn from(s: &CpuState) -> Cpu {
        Cpu {
            regs: [s.a, s.f, s.b, s.c, s.d, s.e, s.h, s.l],
            sp: s.sp,
            pc: s.pc,
            ie: s.ie,
            if_: s.if_,
            flags: [
                s.ime,
                s.ei_pending,
                s.halted,
                s.halt_bug,
                s.halt_dispatch,
                s.stopped,
                s.locked,
            ],
            stop_if: s.stop_if,
        }
    }

    fn to(&self) -> CpuState {
        let r = self.regs;
        let f = self.flags;
        CpuState {
            a: r[0],
            f: r[1],
            b: r[2],
            c: r[3],
            d: r[4],
            e: r[5],
            h: r[6],
            l: r[7],
            sp: self.sp,
            pc: self.pc,
            ie: self.ie,
            if_: self.if_,
            ime: f[0],
            ei_pending: f[1],
            halted: f[2],
            halt_bug: f[3],
            halt_dispatch: f[4],
            stopped: f[5],
            locked: f[6],
            stop_if: self.stop_if,
        }
    }
}

impl GameBoy {
    /// The state between two steps, as bytes.
    pub fn save_state(&self) -> Vec<u8> {
        let cpu = Cpu::from(&self.cpu.capture_state());
        let mut out = MAGIC.to_vec();
        out.extend(bincode::serialize(&(cpu, &self.hw)).expect("state"));
        out
    }

    /// Load a state saved by `save_state` from a console with the same cartridge and machine.
    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        if data.len() < 8 || &data[..8] != MAGIC {
            return Err("not a gameboy-rust state".into());
        }
        // the same encoding as bincode::serialize (little-endian, fixed-width integers), but with
        // no bytes left over: the reference's chips refuse a state of another length
        let (cpu, mut hw): (Cpu, Hw) = bincode::options()
            .with_fixint_encoding()
            .deserialize(&data[8..])
            .map_err(|e| e.to_string())?;
        // another chip's state is refused, as the reference's chips refuse it by its length
        let (new, own) = (&hw.cartridge, &self.hw.cartridge);
        let same_chip = std::mem::discriminant(&new.mapper) == std::mem::discriminant(&own.mapper);
        if hw.cgb != self.hw.cgb || new.ram.len() != own.ram.len() || !same_chip {
            return Err("the state is from another machine or cartridge".into());
        }
        let old = &mut self.hw;
        hw.machine = old.machine;
        hw.boot_rom = old.boot_rom.take();
        hw.cartridge.header = old.cartridge.header.clone();
        hw.cartridge.rom = std::mem::take(&mut old.cartridge.rom);
        hw.bus_log = old.bus_log.take();
        hw.link = old.link.take(); // the outside ICD2's (link.rs): not in the state, kept
        hw.ppu.taps |= hw.link.is_some();
        self.hw = hw;
        self.cpu.restore_state(&cpu.to());
        Ok(())
    }
}

/// gameboy-python's `BoardState`: the CPU and the board registers it cannot see (comparison and
/// reporting only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardState {
    pub cpu: CpuState,
    pub t: u64,
    pub div_counter: u32,
    pub tima: u32,
    pub tma: u8,
    pub tac: u8,
    pub lcdc: u8,
    pub stat: u8,
    pub ly: i32,
    pub lyc: u8,
    pub dot: i32,
    pub dma_active: bool,
    pub boot_mapped: bool,
    pub serial_sb: u8,
    pub serial_sc: u8,
}

pub fn capture_board_state(gb: &GameBoy) -> BoardState {
    let ppu = &gb.hw.ppu;
    BoardState {
        cpu: gb.cpu.capture_state(),
        t: gb.hw.t,
        div_counter: gb.hw.timer.counter,
        tima: gb.hw.timer.tima,
        tma: gb.hw.timer.tma,
        tac: gb.hw.timer.tac,
        lcdc: ppu.lcdc,
        stat: ppu.read_stat(),
        ly: if ppu.lcd_on() { ppu.visible_ly() } else { 0 },
        lyc: ppu.lyc,
        dot: ppu.dot,
        dma_active: ppu.dma.active,
        boot_mapped: gb.hw.boot_mapped,
        serial_sb: gb.hw.serial.sb,
        serial_sc: gb.hw.serial.sc,
    }
}
