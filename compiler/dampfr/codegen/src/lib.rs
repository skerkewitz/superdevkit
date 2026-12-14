//! Rust port of dampf's LIR, 65816 codegen and SNES ROM builder (Track D of the dampf→Rust port).
//!
//! Slice-3a adds the 65816 cycle table and master-cycle cost model (`target::cycles65816`,
//! `target::master_cycles`) plus `Weights` (block weighting from `dampf.backend.Weights`). The LIR
//! printer now computes its cycles column from the table, matching Java's `LPrinter` byte-for-byte.
//! The selector-side pieces (MirCodeGen + Selection + RegisterChoice + FrameLayout +
//! PlaceColouring + BranchSelection + ArithSelection + MemorySelection + Timing.of()) wait for
//! the dampfr-mir optimizer-pipeline slice that lands Ranges + Narrow; see JOURNAL.md.

pub mod asm;
pub mod asm_check;
pub mod asm_functions;
pub mod backend;
pub mod codegen;
pub mod driver;
pub mod lir;
pub mod program;
pub mod rom;
pub mod snes;
pub mod target;
pub mod timing_report;
pub mod weights;
