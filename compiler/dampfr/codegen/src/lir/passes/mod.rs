//! The passes the code generator runs on the LIR between selection and printing — Rust ports of those
//! in `dampf.lir`:
//!
//! - [`redundant_loads`]: removes loads of a value a register already holds.
//! - [`peephole`]: replaces short sequences by better ones.
//! - [`byte_stretches`], [`byte_loops`]: keep A at 8 bits over a stretch or a loop of byte code.
//! - [`widths`]: places the `REP`/`SEP` switches across the whole function with a weighted min-cut.
//! - [`high_byte_zero`]: narrows 16-bit code between 8-bit code to 8 bits where the high byte of A is
//!   known to be 0.
//! - [`known_carry`]: drops `CLC` and `SEC` where the carry is known.
//! - [`dead_stores`]: removes stores nothing reads and moves others to where they are needed.
//! - [`branch_relax`]: shortens jumps and conditional branches that reach.
//! - [`local_labels`]: renumbers a function's `@L...` labels 0, 1, 2, … in the order they are defined.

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
