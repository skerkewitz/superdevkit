//! What Java's `Selection.layout()` does to the MIR before anything is laid out.

use dampfr_mir::analysis::{Hints, Ranges};
use dampfr_mir::mir::Module;
use dampfr_mir::passes::{exit_edges, pointer_remat, returns};

/// Loop exits with φ values get blocks of their own, shared returns are copied into the blocks
/// before them, pointers are computed where a rare use needs them, and the checks of the hints go.
/// The result has every function's ranges, in the order of `module.functions`. They were computed
/// while the checks were there, so they know more than an analysis of the code that is left:
/// everything after this has to use them.
pub fn run(module: &mut Module) -> Vec<Ranges> {
    for f in &mut module.functions {
        exit_edges::split(f);
        returns::duplicate(f);
        pointer_remat::run(f);
    }
    Hints::strip(module)
}
