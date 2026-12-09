//! Rust port of dampf's LIR, 65816 codegen and SNES ROM builder (Track D of the dampf→Rust port).
//!
//! Slice-2 scope: Assembler + Linker + RomBuilder + a tiny MirCodeGen (store-const-to-global +
//! ret). Enough to produce a byte-identical `.sfc` for a hand-crafted tiny C file. The real
//! MIR → LIR selector (MirCodeGen + Selection + RegisterChoice + PlaceColouring + Weights +
//! BranchSelection + ArithSelection + MemorySelection + Timing) lands in slice-3.

pub mod asm;
pub mod codegen;
pub mod lir;
pub mod rom;
pub mod snes;
