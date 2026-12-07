//! The frontend of rust-mir.
//!
//! Vendored from the throwaway `rust-spike` crate (branch `spike-rust-frontend`) with only the
//! `crate::` paths rewritten to `super::`. When Track A's real frontend lands on `develop`,
//! replace this module with a dependency on that crate.

pub mod ast;
pub mod check;
pub mod lex;
pub mod parse;
pub mod source;
