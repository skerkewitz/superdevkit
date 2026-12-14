//! MIR passes. Each pass is a module here; `passes::<pass>::run(f)` returns whether the pass
//! changed anything. Ported one-to-one from `dampf.mir`.
//!
//! Dependencies: [`crate::cfg`] (edge/dominator helpers), [`crate::dead_code`] (DCE +
//! `replace_uses`), [`crate::loops`] (natural loops for Licm).
//!
//! The pipeline that calls these in `dampf.mir.Optimizer`'s order lives in
//! [`crate::optimizer`] and is reachable via `dampfr-mir mir-opt <file.c>`; the pre-pass
//! `dampfr-mir mir` path remains for `dampfrMirTextDiff`. Each pass is also exercised in
//! isolation by the unit tests in `tests/passes.rs`.

pub mod abs_diff;
pub mod bit_select;
pub mod byte_loads;
pub mod collapse;
pub mod compare_sum;
pub mod const_loads;
pub mod dead_loops;
pub mod exit_edges;
pub mod gvn;
pub mod index_params;
pub mod induction;
pub mod inline;
pub mod licm;
pub mod narrow;
pub mod param_ranges;
pub mod pointer_offsets;
pub mod pointer_params;
pub mod pointer_remat;
pub mod range_checks;
pub mod range_narrow;
pub mod returns;
pub mod schedule;
pub mod simplify;
pub mod sink_compares;
pub mod split_words;
pub mod strength_reduce;
