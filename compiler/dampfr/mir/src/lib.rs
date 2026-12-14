//! dampfr-mir: Rust port of dampf's MIR interpreter and (slice-2) text printer.
//!
//! Pipeline: C source → (dampfr-frontend) → typed AST → (lower) → MIR →
//! (printer | interpret) → MIR text or final globals.

pub mod analysis;
pub mod cfg;
pub mod context_copies;
pub mod dead_code;
pub mod interpret;
pub mod loops;
pub mod lower;
pub mod mir;
pub mod optimizer;
pub mod parser;
pub mod pass_limit;
pub mod passes;
pub mod printer;
pub mod range;
pub mod reachable;
pub mod snes_target;
pub mod verifier;
