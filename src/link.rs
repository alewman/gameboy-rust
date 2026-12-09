// SPDX-License-Identifier: MIT
//! An outside ICD2: the reference's three callbacks `joypad.on_write`, `ppu.line_out` and
//! `ppu.frame_start`, set by a program that embeds the Game Boy (snes-python's `sgb.py`, the
//! low-level Super Game Boy, sets all three; snes-rust's `sgb.rs` transcribes it on this trait).
//!
//! Where Rust forced a difference: the reference's callbacks are closures over the embedding
//! object, which can reach `gb.joypad` and `gb.ppu.ly` through its own `self.gb`. Here the board
//! owns the link (`Hw::link`) and calls it: `on_write` from the P1 write between the select change
//! and the interrupt check, exactly where `Joypad.write` calls `on_write`, with the joypad (whose
//! `external` lines the ICD2 sets there, as the reference's `gb.joypad.external = ...`), and
//! `line_out`/`frame_start` from the PPU's tap queue right after each PPU tick (`ppu::Tap`, as for
//! the attached `SuperGameBoy`), `line_out` with the LY the reference reads from the PPU. The
//! embedding program reaches its link again through `as_any_mut`. The link is not part of the
//! board's save state (the embedding program keeps its own) and survives `load_state`.

use std::any::Any;

use crate::joypad::Joypad;

pub trait Link: Any + Send {
    /// `joypad.on_write(select)`: every P1 write's select bits (bits 5-4).
    fn on_write(&mut self, select: u8, joypad: &mut Joypad);
    /// `ppu.line_out(shades)`: one visible line's 160 shades as it ends; `ly` is the PPU's LY.
    fn line_out(&mut self, ly: i32, shades: &[u8]);
    /// `ppu.frame_start()`: line 0 begins.
    fn frame_start(&mut self);
    /// The embedding program's own type again.
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn as_any(&self) -> &dyn Any;
}
