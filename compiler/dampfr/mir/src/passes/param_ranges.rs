//! ParamRanges. Direct port of `dampf.mir.ParamRanges`.
//!
//! An integer parameter lies in the join of its argument's range at every call site; dampf
//! sees the whole program (C calls are all direct), so the module's calls are all there are.
//! A function without calls (the entry function) is left as it is. Callers are handled
//! before callees (no recursion → no call-graph cycles), so a caller's own parameter ranges
//! are known when its arguments are evaluated. A range the callee's parameter already has
//! stays as far as it holds too.
//!
//! The result lands in [`crate::mir::Function::param_known`] — the same side-channel Java's
//! `Value.Param#known` carries, read by the Ranges analysis and SplitWords.

use crate::analysis::ranges::{self, Range, Ranges};
use crate::mir::{InstrId, Module, Op, ParamId};
use dampfr_frontend::collections::{HashMap, HashSet};

/// Runs ParamRanges on `m`. Returns whether any parameter got a narrower range.
pub fn run(m: &mut Module) -> bool {
    // Build call sites per callee (index into `m.functions`) and the forward call graph.
    let mut sites: HashMap<usize, Vec<(usize, InstrId)>> = HashMap::default();
    let mut callees: HashMap<usize, HashSet<usize>> = HashMap::default();
    for (fi, f) in m.functions.iter().enumerate() {
        for b in &f.blocks {
            for iid in &b.instrs {
                if let Op::Call { callee } = &f.nodes[iid.0].op {
                    if let Some(gi) = m.by_name.get(callee).copied() {
                        sites.entry(gi).or_default().push((fi, *iid));
                        callees.entry(fi).or_default().insert(gi);
                    }
                }
            }
        }
    }

    // Callers before callees: reverse of a postorder over the call edges.
    let n = m.functions.len();
    let mut post: Vec<usize> = Vec::with_capacity(n);
    let mut seen: HashSet<usize> = HashSet::default();
    for i in 0..n {
        postorder(i, &callees, &mut seen, &mut post);
    }

    let mut ranges_by_caller: HashMap<usize, Ranges> = HashMap::default();
    let mut changed = false;
    for &fi in post.iter().rev() {
        let empty: Vec<(usize, InstrId)> = Vec::new();
        let calls = sites.get(&fi).unwrap_or(&empty);
        if calls.is_empty() || m.functions[fi].is_asm {
            continue;
        }
        let params = m.functions[fi].params.clone();
        for (k, p) in params.iter().enumerate() {
            if !ranges::is_int(p.ty) {
                continue;
            }
            // Join the caller-side range of the k-th argument at each call site.
            let mut joined: Option<Range> = None;
            for (ci, call_iid) in calls {
                let caller_ranges = ranges_by_caller
                    .entry(*ci)
                    .or_insert_with(|| Ranges::analyze(&m.functions[*ci]));
                let caller = &m.functions[*ci];
                let arg = caller.nodes[call_iid.0].ops[k].clone();
                let call_block = caller.nodes[call_iid.0].block.expect("call has a block");
                let Some(r) = caller_ranges.at(caller, &arg, call_block) else {
                    continue; // the call is never reached
                };
                joined = Some(match joined {
                    Some(j) => j.join(&r),
                    None => r,
                });
            }
            let Some(mut r) = joined else { continue };
            let pid = ParamId(k);
            let prior = m.functions[fi].param_known.get(&pid).copied();
            if let Some(prev) = prior {
                r = r.meet(&prev).unwrap_or(prev);
            }
            let all = ranges::full(p.ty);
            if r == all || Some(r) == prior {
                continue;
            }
            m.functions[fi].param_known.insert(pid, r);
            // The callee's own cached Ranges (if any) is now stale.
            ranges_by_caller.remove(&fi);
            changed = true;
        }
    }
    changed
}

fn postorder(
    i: usize,
    callees: &HashMap<usize, HashSet<usize>>,
    seen: &mut HashSet<usize>,
    out: &mut Vec<usize>,
) {
    if !seen.insert(i) {
        return;
    }
    if let Some(cs) = callees.get(&i) {
        let mut v: Vec<usize> = cs.iter().copied().collect();
        v.sort(); // deterministic
        for g in v {
            postorder(g, callees, seen, out);
        }
    }
    out.push(i);
}
