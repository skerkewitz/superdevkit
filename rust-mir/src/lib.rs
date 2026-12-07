//! rust-mir: Rust port of dampf's MIR interpreter.
//!
//! Pipeline: C source → (frontend) → typed AST → (lower) → MIR → (interpret) → final globals.
//! The frontend is currently vendored from the throwaway `rust-spike` crate and lives under
//! `crate::frontend::*`; it will be replaced by Track A's real frontend crate when that lands.

pub mod frontend;
pub mod interpret;
pub mod lower;
pub mod mir;
