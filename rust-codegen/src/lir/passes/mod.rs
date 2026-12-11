//! LIR peephole passes — Rust ports of `dampf.lir.*` passes the code generator runs on the
//! LIR between selection and printing. Slice-3d lands:
//!
//! - [`branch_relax`] — `BranchRelax`: shrinks jumps and conditional branches that reach.
//! - [`redundant_loads`] — `RedundantLoads` + `RegContents`: removes loads of a value a register
//!   already holds.
//!
//! Slice-3e adds:
//!
//! - [`local_labels`] — `LocalLabels`: renumbers a function's `@L...` labels 0, 1, 2, … in
//!   the order they are defined.
//! - [`high_byte_zero`] — `HighByteZero`: narrows 16-bit code between 8-bit code to 8 bits
//!   where the high byte of A is known 0.
//! - [`widths`] — `Widths`: places `REP`/`SEP` switches across the whole function via a
//!   weighted min-cut.

pub mod branch_relax;
pub mod byte_loops;
pub mod byte_stretches;
pub mod dead_stores;
pub mod high_byte_zero;
pub mod known_carry;
pub mod local_labels;
pub mod peephole;
pub mod redundant_loads;
pub mod widths;
