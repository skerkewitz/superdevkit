//! Analyses over MIR. Analyses read a function (or module) and produce a result the passes
//! consult; they do not mutate the MIR. Exception: `Hints::strip` folds branches around dead
//! `Unreachable` blocks before computing ranges, so the generated code is the same as if the
//! hint had never been there. Direct ports of `dampf.mir.{Ranges,CountedLoops,Hints}`.

pub mod counted_loops;
pub mod hints;
pub mod ranges;

pub use counted_loops::CountedLoops;
pub use hints::Hints;
pub use ranges::{Range, Ranges};
