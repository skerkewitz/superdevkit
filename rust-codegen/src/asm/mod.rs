//! Rust port of `dampf.asm`: the ca65 subset dampf writes and its runtime uses, plus the linker
//! that produces LoROM images.
//!
//! Scope: what the ROM needs. `asm_function` reads and checks the functions a program has in assembly
//! (DAMPF_ASM). Not here: `DbgWriter` and the full `.lbl` layout.

pub mod asm_function;
pub mod assembler;
pub mod expr;
pub mod linker;
pub mod obj;
pub mod opcodes;
