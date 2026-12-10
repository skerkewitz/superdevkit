//! LIR peephole passes — Rust ports of `dampf.lir.*` passes the code generator runs on the
//! LIR between selection and printing. Slice-3d lands:
//!
//! - [`branch_relax`] — `BranchRelax`: shrinks jumps and conditional branches that reach.
//! - [`redundant_loads`] — `RedundantLoads` + `RegContents`: removes loads of a value a register
//!   already holds.

pub mod branch_relax;
pub mod redundant_loads;
