//! Rust port of dampf's LIR, 65816 codegen and SNES ROM builder (Track D of the dampf→Rust port).
//!
//! Slice-1 scope: LIR data model + byte-identical LPrinter + LParser, with a round-trip harness
//! on hand-crafted LIR samples. MIR → LIR selection, the dampf assembler/linker, and RomBuilder
//! are deferred to slice-2+. See JOURNAL.md.

pub mod lir;
