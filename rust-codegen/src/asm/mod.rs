//! Rust port of `dampf.asm`: the ca65 subset dampf writes and its runtime uses, plus the linker
//! that produces LoROM images.
//!
//! `asm_function` reads and checks the functions a program has in assembly (DAMPF_ASM); [`dbg_writer`]
//! writes the debug file of a linked image.

pub mod asm_function;
pub mod assembler;
pub mod dbg_writer;
pub mod expr;
pub mod linker;
pub mod obj;
pub mod opcodes;
