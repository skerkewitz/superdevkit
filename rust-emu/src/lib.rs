//! Rust port of dampf's SNES emulator (`compiler/src/main/java/dampf/emu`).
//!
//! Vertical slice 1: bus plumbing, CPU state, and a handful of opcodes. Scope
//! and roadmap live in the crate README.

pub mod bus;
pub mod cpu;

pub use bus::{Bus, master_cycles};
pub use cpu::Cpu65816;
