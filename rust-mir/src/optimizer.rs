//! MIR optimizer — scaffold port of `dampf.mir.Optimizer`.
//!
//! The call order mirrors Java step for step. Each per-function round calls every pass in
//! the same slot where Java calls it, and the round loop ends when nothing changed or after
//! 20 rounds (same guard as Java). Passes not yet ported are skipped in place, with a `//
//! MISSING: <PassName>` marker so a later slice drops the call in without reshuffling the
//! surrounding code.
//!
//! The already-ported passes called here are Simplify, Licm (with load-hoisting), Gvn,
//! StrengthReduce, DeadCode in the main round loop, and SplitWords, SinkCompares, Schedule
//! outside it. Verifier runs last. Returns (dampf.mir.Returns) is not part of this pipeline
//! in Java either — Selection calls it just before code generation.
//!
//! Gvn and Licm take `&Module` plus `&mut Function`. We pull the function out of the module
//! with `std::mem::replace`, run the passes, and put it back. The module's `by_name` map is
//! unchanged by the swap, which is all these passes read from the module side.
//!
//! See `rust-mir/JOURNAL.md` for the inventory of passes still to port.

use crate::dead_code;
use crate::mir::{Function, MType, Module};
use crate::passes::{
    byte_loads, gvn, licm, narrow, range_narrow, schedule, simplify, sink_compares, split_words,
    strength_reduce,
};
use crate::verifier;

/// Runs the MIR optimization pipeline on `m` in place, in the same order as
/// `dampf.mir.Optimizer.run`. Returns once the pipeline is done; panics via the verifier if a
/// pass left the module in a broken state.
pub fn run(m: &mut Module) {
    let writes = gvn::writes_memory(m);

    // Per-function main loop — Java's `r.functions()`.
    for i in 0..m.functions.len() {
        function_rounds(m, i, &writes);
    }

    // MISSING: ParamRanges (module-level), and the inline/PointerParams/IndexParams/ConstLoads
    // module-level block that follows it in Java. Without those we do not re-run
    // `r.functions()` a second time.

    // 32-bit values split into 16-bit halves; re-run the main loop on any function that split.
    for i in 0..m.functions.len() {
        if split_words::run(&mut m.functions[i]) {
            function_rounds(m, i, &writes);
        }
    }

    // MISSING: CompareSum.

    // Last: SinkCompares + Schedule on every function.
    for i in 0..m.functions.len() {
        sink_compares::run(&mut m.functions[i]);
        schedule::run(&mut m.functions[i]);
    }

    verifier::verify(m);
}

/// Runs every per-function pass of Java's inner loop on function `i` of `m` until nothing
/// changes, up to 20 rounds. The passes that still need porting are marked in place.
fn function_rounds(m: &mut Module, i: usize, writes: &std::collections::HashMap<usize, bool>) {
    let mut changed = true;
    let mut round = 0;
    while changed && round < 20 {
        changed = simplify::run(&mut m.functions[i]);
        // MISSING: ConstLoads (guarded by the module-level constLoads flag Java sets after
        // its inlining block runs).
        // MISSING: RangeChecks.
        // MISSING: BitSelect.
        // MISSING: AbsDiff.
        changed |= byte_loads::run(&mut m.functions[i]);
        changed |= narrow::run(&mut m.functions[i]);
        changed |= range_narrow::run(&mut m.functions[i]);
        changed |= with_module(m, i, |mm, f| licm::run_with_loads(mm, f, writes));
        // MISSING: Induction.
        // MISSING: PointerOffsets.
        changed |= strength_reduce::run(&mut m.functions[i]);
        changed |= with_module(m, i, |mm, f| gvn::run(mm, f, writes));
        changed |= dead_code::run(&mut m.functions[i]);
        // MISSING: DeadLoops.
        // MISSING: Collapse.
        round += 1;
    }
}

/// Runs `body` with `m` borrowed immutably and function `i` borrowed mutably at the same
/// time, which the borrow checker otherwise refuses. Pulls the function out via
/// `std::mem::replace`, calls `body`, puts it back. The module's `by_name` map is unchanged,
/// which is all the passes that need `&Module` read from it.
fn with_module<R>(m: &mut Module, i: usize, body: impl FnOnce(&Module, &mut Function) -> R) -> R {
    let placeholder = Function::new(String::new(), MType::Void, None);
    let mut f = std::mem::replace(&mut m.functions[i], placeholder);
    let r = body(m, &mut f);
    m.functions[i] = f;
    r
}
