//! From a list of instructions to the SNES ROM: the last part of dampfr, the Rust port of dampf. It knows
//! nothing of C or of the code generator, which is in `dampfr-codegen`.
//!
//! * [`lir`]: the code as a list of instructions, and its text form.
//! * [`asm`]: the assembler, the linker and the debug file; functions written in assembly and their cycles.
//! * [`rom`]: the ROM with its header and runtime.
//! * [`target`], [`snes`]: the cycles of the 65816 and the memory of the SNES.
//!
//! Each module names the Java class it follows.

pub mod asm;
pub mod lir;
pub mod rom;
pub mod snes;
pub mod target;
