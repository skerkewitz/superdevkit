//! Rust port of dampf's SNES emulator (`compiler/dampf/src/main/java/dampf/emu`).
//!
//! The CPU with every instruction, and the console around it with the sound processor. What is
//! checked and what is missing is in the crate README.

pub mod apu;
pub mod spc700;
pub mod bus;
pub mod cpu;
pub mod snes;

pub use bus::{Bus, master_cycles};
pub use cpu::Cpu65816;
pub use snes::{Snes, Stop};
