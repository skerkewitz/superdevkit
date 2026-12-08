//! Rust port of `dampf.asm`: the ca65 subset dampf writes and its runtime uses, plus the linker
//! that produces LoROM images.
//!
//! Scope limited to what a byte-identical `.sfc` for the slice-2 tiny test needs. Larger
//! coverage (DbgWriter, the full `.lbl` layout, `AsmFunction` for DAMPF_ASM hand-written
//! functions) is deferred.

pub mod assembler;
pub mod expr;
pub mod linker;
pub mod obj;
pub mod opcodes;
