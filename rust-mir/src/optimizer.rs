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
    abs_diff, bit_select, byte_loads, collapse, compare_sum, const_loads, dead_loops, gvn,
    index_params, induction, inline, licm, narrow, param_ranges, pointer_offsets, pointer_params,
    range_checks, range_narrow, schedule, simplify, sink_compares, split_words, strength_reduce,
};
use crate::verifier;

/// Runs the MIR optimization pipeline on `m` in place, in the same order as
/// `dampf.mir.Optimizer.run`. Returns once the pipeline is done; panics via the verifier if a
/// pass left the module in a broken state.
pub fn run(m: &mut Module) {
    let writes = gvn::writes_memory(m);

    // Per-function main loop — Java's `r.functions()`. ConstLoads disabled; Java gates it on
    // the module-level `constLoads` flag that is set below.
    for i in 0..m.functions.len() {
        function_rounds(m, i, &writes, false);
    }

    // ParamRanges: narrows each parameter's known range from its call-site arguments. If
    // any range narrowed, rerun the per-function loop so the narrower ranges reach every
    // Ranges-driven pass (matches Java's `if (r.module(...)) r.functions();`).
    if param_ranges::run(m) {
        for i in 0..m.functions.len() {
            function_rounds(m, i, &writes, false);
        }
    }
    // Inline (module-level, which also re-runs the per-function loop). The callback
    // simplifies a freshly-inlined function before its callers decide to inline it, as
    // LLVM's inliner does; matching Java's `r::function` pass loop.
    let writes_ref = &writes;
    let mut again = inline::run(m, |mm, f| simplify_function(mm, f, writes_ref));
    if pointer_params::run(m) {
        again = true;
    }
    if index_params::run(m) {
        again = true;
    }

    // Module-level ConstLoads: fold constant loads across every function. Java sets the
    // `constLoads` flag to true here so later per-function rounds also call ConstLoads.
    for i in 0..m.functions.len() {
        if !m.functions[i].is_asm && with_module(m, i, |mm, f| const_loads::run(mm, f)) {
            again = true;
        }
    }
    if again {
        for i in 0..m.functions.len() {
            function_rounds(m, i, &writes, true);
        }
        // Pointers that became offsets in callers may now reach more callees.
        if pointer_params::run(m) {
            for i in 0..m.functions.len() {
                function_rounds(m, i, &writes, true);
            }
        }
        if param_ranges::run(m) {
            for i in 0..m.functions.len() {
                function_rounds(m, i, &writes, true);
            }
        }
    }

    // 32-bit values split into 16-bit halves; re-run the main loop on any function that split.
    for i in 0..m.functions.len() {
        if !m.functions[i].is_asm && split_words::run(&mut m.functions[i]) {
            function_rounds(m, i, &writes, true);
        }
    }

    // CompareSum on each function (outside the main loop; the loop passes read the compare).
    // Rerun the inner function loop on any function CompareSum changed — matches Java's
    // `if (r.pass("CompareSum", f, ...)) r.function(f);`, so the leftover 32-bit sext/add of
    // the original compare are DCE'd and the SLE/SGE limit test is canonicalised to SLT/SGT.
    for i in 0..m.functions.len() {
        if !m.functions[i].is_asm && compare_sum::run(&mut m.functions[i]) {
            function_rounds(m, i, &writes, true);
        }
    }

    // Last: SinkCompares + Schedule on every function.
    for f in m.functions.iter_mut().filter(|f| !f.is_asm) {
        sink_compares::run(f);
        schedule::run(f);
    }

    verifier::verify(m);
}

/// Runs every per-function pass of Java's inner loop on function `i` of `m` until nothing
/// changes, up to 20 rounds. The passes that still need porting are marked in place.
/// `const_loads_enabled` matches Java's `constLoads` flag: ConstLoads only fires in the
/// per-function rounds after the module-level ConstLoads block has run.
fn function_rounds(
    m: &mut Module,
    i: usize,
    writes: &std::collections::HashMap<usize, bool>,
    const_loads_enabled: bool,
) {
    if m.functions[i].is_asm {
        return;   // a stand-in for hand-written assembly: nothing to look into
    }
    let mut changed = true;
    let mut round = 0;
    while changed && round < 20 {
        changed = simplify::run(&mut m.functions[i]);
        if const_loads_enabled {
            changed |= with_module(m, i, |mm, f| const_loads::run(mm, f));
        }
        changed |= range_checks::run(&mut m.functions[i]);
        changed |= bit_select::run(&mut m.functions[i]);
        changed |= abs_diff::run(&mut m.functions[i]);
        changed |= byte_loads::run(&mut m.functions[i]);
        changed |= narrow::run(&mut m.functions[i]);
        changed |= range_narrow::run(&mut m.functions[i]);
        changed |= with_module(m, i, |mm, f| licm::run_with_loads(mm, f, writes));
        changed |= induction::run(&mut m.functions[i]);
        changed |= with_module(m, i, |mm, f| pointer_offsets::run(mm, f));
        changed |= strength_reduce::run(&mut m.functions[i]);
        changed |= with_module(m, i, |mm, f| gvn::run(mm, f, writes));
        changed |= dead_code::run(&mut m.functions[i]);
        changed |= dead_loops::run(&mut m.functions[i]);
        changed |= collapse::run(&mut m.functions[i]);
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

/// Simplify-after-inline hook. Runs the per-function pass loop on `m.functions[i]`
/// (ConstLoads off, matching Java's state when Inline calls back). After Inline finishes,
/// the caller loop reruns `function_rounds` on every function — so this callback only
/// matches what Java's `r::function` does for each freshly-inlined caller.
fn simplify_function(
    m: &mut Module,
    i: usize,
    writes: &std::collections::HashMap<usize, bool>,
) {
    function_rounds(m, i, writes, false);
}
