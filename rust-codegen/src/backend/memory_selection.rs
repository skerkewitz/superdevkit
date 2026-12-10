//! Rust port of `dampf.backend.MemorySelection` — the selector for loads, stores, and copies.
//!
//! Slice-3c scope (floor option D of the brief): only the single shape the tiny codegen emits —
//! `store i8 @<global>, <const>` — and only when the target global is at a fixed, non-indexed
//! address. The LIR the selector emits for this shape must stay byte-identical to Java's for
//! the `tiny.c` fixture to pass `rustLirDiff`; the full MemorySelection (`load`, `store` of any
//! type, indirect addresses, `copy`, MVN, byte ranges) lands in slice-3d.

use crate::backend::asm_writer::AsmWriter;

/// Emit the LIR for `store i8 @g, <imm>`. This is exactly what Java's `MemorySelection.store`
/// produces for a direct 1-byte store of a constant: an A-width switch to 8 bits (`sep #$20`
/// + `.a8`), the 8-bit load of the constant, the back-switch to 16 bits (`.a16`), and the
/// absolute `sta`. The `rep #$20` that restores the CPU's A width is emitted by the caller
/// (either the next MIR instruction's own selection or, for the final `ret`, the void-return
/// prologue).
///
/// `symbol`: the ca65 identifier of the global (e.g. `_g`).
/// `imm`: the i8 value, interpreted as the low byte.
pub fn store_i8_const_to_global(w: &mut AsmWriter, symbol: &str, imm: i64) {
    w.ins("sep", Some("#$20"), None);
    w.a8();
    w.ins("lda", Some(&format!("#${:02X}", (imm as i32) as u8)), None);
    w.a16();
    w.ins("sta", Some(symbol), None);
}

/// Emit the LIR for `store i16 @g, <imm>`. Direct 2-byte store of a constant.
///
/// Scope for the floor slice: not exercised by `tiny.c`, but needed once the `tiny` fixture's
/// sibling fixtures grow. Kept here for symmetry with Java's MemorySelection — `tiny.c` does
/// not touch this path, so it stays untested in slice-3c.
pub fn store_i16_const_to_global(w: &mut AsmWriter, symbol: &str, imm: i64) {
    w.ins("lda", Some(&format!("#${:04X}", (imm as i32) as u16)), None);
    w.ins("sta", Some(symbol), None);
}
