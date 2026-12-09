//! MIR passes. Each pass is a module here; `passes::<pass>::run(f)` returns whether the pass
//! changed anything. Ported one-to-one from `dampf.mir`.
//!
//! Dependencies: [`crate::cfg`] (edge/dominator helpers), [`crate::dead_code`] (DCE +
//! `replace_uses`), [`crate::loops`] (natural loops for Licm).
//!
//! The passes are not wired into a run-everything pipeline here — the slice-2 `rust-mir mir`
//! CLI prints lowered MIR without passes, and the exec-test diff harness runs on that. These
//! modules are exercised by the unit tests in `tests/passes.rs` on hand-written MIR text.

pub mod gvn;
pub mod licm;
pub mod returns;
pub mod schedule;
pub mod simplify;
pub mod sink_compares;
pub mod split_words;
pub mod strength_reduce;
