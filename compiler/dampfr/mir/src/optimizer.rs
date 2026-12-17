//! MIR optimizer — port of `dampf.mir.Optimizer`, pass by pass in its order. Every pass goes through
//! a [`PassLimit`]. Returns (dampf.mir.Returns) is not part of this pipeline in Java either —
//! Selection calls it just before code generation.
//!
//! Gvn and Licm take `&Module` plus `&mut Function`. We pull the function out of the module
//! with `std::mem::replace`, run the passes, and put it back. The module's `by_name` map is
//! unchanged by the swap, which is all these passes read from the module side.

use dampfr_frontend::collections::HashMap;

use crate::dead_code;
use crate::mir::{Function, MType, Module};
use crate::pass_limit::PassLimit;
use crate::passes::{
    abs_diff, bit_select, byte_loads, collapse, compare_sum, const_loads, dead_loops, gvn,
    index_params, induction, inline, licm, narrow, param_ranges, pointer_offsets, pointer_params,
    range_checks, range_narrow, schedule, simplify, sink_compares, split_words, strength_reduce,
};
use crate::verifier;

/// Runs the MIR optimization pipeline on `m` in place, in the same order as
/// `dampf.mir.Optimizer.run`. Panics via the verifier if a pass left the module in a broken state.
pub fn run(m: &mut Module) {
    run_limited(m, &PassLimit::none());
}

/// [`run`], where `limit` counts the applications of the passes and stops them at its limit.
pub fn run_limited(m: &mut Module, limit: &PassLimit) {
    run_all(m, limit, true, false);
}

/// [`run_limited`] with the verifier after every pass, not only at the end, for the tests: a broken module panics
/// in the pass that broke it. With `inline` false the passes do not inline, for the tests of single passes. Java's
/// `Optimizer.run(m, true, inline, limit)`.
pub fn run_verified(m: &mut Module, inline: bool, limit: &PassLimit) {
    run_all(m, limit, inline, true);
}

/// [`run_verified`] without inlining or a limit: Java's `Optimizer.run(m, true, false)`.
pub fn run_without_inlining(m: &mut Module) {
    run_verified(m, false, &PassLimit::none());
}

fn run_all(m: &mut Module, limit: &PassLimit, inline: bool, verify_each: bool) {
    let mut r = Run { writes: gvn::writes_memory(m), const_loads: false, limit, verify_each };

    r.functions(m);
    // a parameter's range from its call sites reaches every pass that asks for ranges
    if r.module(m, "ParamRanges", param_ranges::run) {
        r.functions(m);
    }
    // a freshly inlined function is simplified before its callers decide to inline it
    let mut again = inline && limit.allows() && inline::run(m, |m, i| r.function(m, i), limit);
    again |= r.module(m, "PointerParams", pointer_params::run);
    again |= r.module(m, "IndexParams", index_params::run);
    // loads from constant objects are folded only from here on: before inlining, a callee made
    // smaller by them changes which functions are inlined
    r.const_loads = true;
    again |= r.module(m, "ConstLoads", |m| {
        let mut folded = false;
        for i in 0..m.functions.len() {
            folded |= !m.functions[i].is_asm && with_module(m, i, const_loads::run);
        }
        folded
    });
    if again {
        r.functions(m);
        // pointers that became offsets in callers may now reach more callees
        if r.module(m, "PointerParams", pointer_params::run) {
            r.functions(m);
        }
        if r.module(m, "ParamRanges", param_ranges::run) {
            r.functions(m);
        }
    }
    // 32-bit values split into 16-bit halves; then 32-bit comparisons with a sum, after the loop
    // passes, which read the tests of their loops
    for (name, pass) in [("SplitWords", split_words::run as Pass), ("CompareSum", compare_sum::run)] {
        for i in 0..m.functions.len() {
            if r.pass(m, i, name, pass) {
                r.function(m, i);
            }
        }
    }
    for i in 0..m.functions.len() {
        r.pass(m, i, "SinkCompares", sink_compares::run);
        r.pass(m, i, "Schedule", schedule::run);
    }

    verifier::verify(m);
}

type Pass = fn(&mut Function) -> bool;

/// One run of the passes over a module.
struct Run<'a> {
    /// Which functions may write memory: passes never add a store, a copy or a call, so this stays
    /// true while they run.
    writes: HashMap<usize, bool>,
    /// Whether the passes fold loads from constant objects.
    const_loads: bool,
    limit: &'a PassLimit,
    /// Whether the verifier runs after every pass, not only at the end.
    verify_each: bool,
}

impl Run<'_> {
    fn functions(&self, m: &mut Module) {
        for i in 0..m.functions.len() {
            self.function(m, i);
        }
    }

    /// The passes on one function, until nothing changes, at most 20 rounds.
    fn function(&self, m: &mut Module, i: usize) {
        let writes = &self.writes;
        let mut changed = true;
        let mut round = 0;
        while changed && round < 20 {
            changed = self.pass(m, i, "Simplify", simplify::run);
            if self.const_loads {
                changed |= self.pass_with_module(m, i, "ConstLoads", const_loads::run);
            }
            changed |= self.pass(m, i, "RangeChecks", range_checks::run);
            changed |= self.pass(m, i, "BitSelect", bit_select::run);
            changed |= self.pass(m, i, "AbsDiff", abs_diff::run);
            changed |= self.pass(m, i, "ByteLoads", byte_loads::run);
            changed |= self.pass(m, i, "Narrow", narrow::run);
            changed |= self.pass(m, i, "RangeNarrow", range_narrow::run);
            changed |= self.pass_with_module(m, i, "Licm", |m, f| licm::run_with_loads(m, f, writes));
            changed |= self.pass(m, i, "Induction", induction::run);
            changed |= self.pass_with_module(m, i, "PointerOffsets", pointer_offsets::run);
            changed |= self.pass(m, i, "StrengthReduce", strength_reduce::run);
            changed |= self.pass_with_module(m, i, "Gvn", |m, f| gvn::run(m, f, writes));
            changed |= self.pass(m, i, "DeadCode", dead_code::run);
            changed |= self.pass(m, i, "DeadLoops", dead_loops::run);
            changed |= self.pass(m, i, "Collapse", collapse::run);
            round += 1;
        }
    }

    fn pass(&self, m: &mut Module, i: usize, name: &str, run: Pass) -> bool {
        self.pass_with_module(m, i, name, |_, f| run(f))
    }

    /// A stand-in for hand-written assembly has nothing to look into.
    fn pass_with_module(&self, m: &mut Module, i: usize, name: &str, run: impl FnOnce(&Module, &mut Function) -> bool) -> bool {
        if m.functions[i].is_asm {
            return false;
        }
        let changed = with_module(m, i, |m, f| {
            let function = f.name.clone();
            self.limit.apply(name, &function, || run(m, f))
        });
        if self.verify_each {
            // (with the function back in the module, where its calls of itself find it)
            verifier::verify_fn(m, &m.functions[i]);
        }
        changed
    }

    fn module(&self, m: &mut Module, name: &str, run: impl FnOnce(&mut Module) -> bool) -> bool {
        let changed = self.limit.apply(name, "the module", || run(m));
        if changed && self.verify_each {
            verifier::verify(m);
        }
        changed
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
