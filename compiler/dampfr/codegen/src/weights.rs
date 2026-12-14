//! Rust port of `dampf.backend.Weights`: how often a MIR block runs, for decisions that weigh
//! cycles (K1 of docs/archive/compiler-flaws.md).
//!
//! Three ways to weigh a block:
//! * [`of`] — the profile's count where there is one, else 8 to the power of the block's loop
//!   depth.
//! * [`estimated`] — a region-flow estimate: a loop head runs [`TRIPS`] times per entry, a
//!   branch's successors share the entry weight equally. For the parts of loops in
//!   RegisterChoice (not yet ported).
//! * [`estimate`] — the raw per-block estimate without the profile override, as a `BlockId →
//!   weight` map.
//!
//! The LIR-block weighting ([`for_lir_blocks`], [`lir_loops`]) is deferred until the selector
//! lands and produces real LIR; those entry points are plumbed by the Rust `LFunction` already
//! but are left out of this slice. They match Java's `Weights.of(LFunction, Map)` and
//! `Weights.loops(MFunction, LFunction)` and will land alongside selection.

use dampfr_mir::loops::{self, Loop};
use dampfr_mir::mir::{BlockId, Function};
use dampfr_frontend::collections::HashMap;
use std::collections::VecDeque;

/// How often a loop's head runs per entry, without a profile.
pub const TRIPS: f64 = 8.0;

/// Weight of each MIR block by name: the profile count where `counts` names it, else `8 ^ depth`.
///
/// `counts` returns `None` for a block whose profile count is not known.
pub fn of<F>(f: &Function, counts: F) -> HashMap<String, f64>
where
    F: Fn(&str) -> Option<i64>,
{
    let loops = loops::find(f);
    let mut depth: HashMap<BlockId, u32> = HashMap::default();
    for l in &loops {
        for &b in &l.blocks {
            *depth.entry(b).or_insert(0) += 1;
        }
    }
    let mut out = HashMap::default();
    for (i, b) in f.blocks.iter().enumerate() {
        let n = counts(&b.name);
        let w = match n {
            Some(k) => k as f64,
            None => 8f64.powi(depth.get(&BlockId(i)).copied().unwrap_or(0) as i32),
        };
        out.insert(b.name.clone(), w);
    }
    out
}

/// As [`of`], with the per-block estimate from [`estimate`] in place of the loop-depth weight.
pub fn estimated<F>(f: &Function, counts: F) -> HashMap<String, f64>
where
    F: Fn(&str) -> Option<i64>,
{
    let est = estimate(f);
    let mut out = HashMap::default();
    for (i, b) in f.blocks.iter().enumerate() {
        let n = counts(&b.name);
        let w = match n {
            Some(k) => k as f64,
            None => est.get(&BlockId(i)).copied().unwrap_or(1.0),
        };
        out.insert(b.name.clone(), w);
    }
    out
}

/// Per-block estimate without the profile override: a loop head runs [`TRIPS`] times per entry,
/// branches share their entry weight equally.
///
/// Each region (the function, each loop) is a graph without cycles once its back edges are left
/// out and its inner loops are collapsed into one block each; a block's share is the sum of what
/// its predecessors in the region pass on. Where a region still has a cycle (a loop with two
/// entries), its blocks keep the loop depth's weight (via `None` from the region dataflow;
/// callers fall back to `8^depth` through [`estimated`]).
pub fn estimate(f: &Function) -> HashMap<BlockId, f64> {
    let loops = loops::find(f); // innermost first
    // innermost: for each block, the smallest loop that contains it, or None.
    let mut innermost: HashMap<BlockId, usize> = HashMap::default();
    for (li, l) in loops.iter().enumerate() {
        for &b in &l.blocks {
            innermost.entry(b).or_insert(li);
        }
    }
    // parent: for each loop, the next loop that contains all its blocks.
    let mut parent: HashMap<usize, usize> = HashMap::default();
    for i in 0..loops.len() {
        for j in (i + 1)..loops.len() {
            let o = &loops[j];
            if o.blocks.len() > loops[i].blocks.len()
                && loops[i].blocks.iter().all(|b| o.blocks.contains(b))
            {
                parent.insert(i, j);
                break;
            }
        }
    }
    // share[r] → map of block → fraction of r's runs.
    let mut share: Vec<Option<HashMap<BlockId, f64>>> = vec![None; loops.len() + 1];
    let root = loops.len(); // sentinel for the function's region
    let regions: Vec<Option<usize>> = std::iter::once(None).chain(loops.iter().enumerate().map(|(i, _)| Some(i))).collect();

    for &r in &regions {
        let loop_id = r;
        let start = match loop_id {
            None => BlockId(0),
            Some(li) => loops[li].head,
        };
        let mut edges: HashMap<BlockId, Vec<BlockId>> = HashMap::default();
        let mut probs: HashMap<BlockId, Vec<f64>> = HashMap::default();
        let mut indegree: HashMap<BlockId, i32> = HashMap::default();

        for (bi, _block) in f.blocks.iter().enumerate() {
            let bid = BlockId(bi);
            let in_loop = innermost.get(&bid).copied();
            // Is `bid` a node in the current region?
            //
            // A block whose innermost loop equals the current loop is a leaf node of the region.
            // A block that is the head of some inner loop whose parent is the current loop is an
            // inner-loop node of the region. (All blocks of that inner loop collapse to its head
            // from the region's perspective.)
            let is_leaf = in_loop == loop_id;
            let is_inner_head = match in_loop {
                Some(li) => bid == loops[li].head && parent.get(&li).copied() == loop_id,
                None => false,
            };
            if !(is_leaf || is_inner_head) {
                continue;
            }
            indegree.entry(bid).or_insert(0);

            // The edges leaving this node in the region.
            let targets: Vec<BlockId> = if is_inner_head {
                // An inner loop: its exits share its runs.
                let inner_id = in_loop.unwrap();
                let inner = &loops[inner_id];
                let mut t: Vec<BlockId> = Vec::new();
                for &x in &inner.blocks {
                    let tgt = f.terminator(x).map(|id| f.successors_of(id)).unwrap_or_default();
                    for s in tgt {
                        if !inner.blocks.contains(&s) {
                            t.push(s);
                        }
                    }
                }
                t
            } else if let Some(id) = f.terminator(bid) {
                f.successors_of(id)
            } else {
                Vec::new()
            };

            let mut to: Vec<BlockId> = Vec::new();
            let mut p: Vec<f64> = Vec::new();
            for s in &targets {
                if let Some(rep) = representative(*s, loop_id, &innermost, &parent, &loops) {
                    if rep != start {
                        to.push(rep);
                        p.push(1.0 / targets.len() as f64);
                        *indegree.entry(rep).or_insert(0) += 1;
                    }
                }
            }
            edges.insert(bid, to);
            probs.insert(bid, p);
        }

        // Dataflow: push shares from start forward until stable.
        let mut got: HashMap<BlockId, f64> = HashMap::default();
        got.insert(start, 1.0);
        let mut ready: VecDeque<BlockId> = VecDeque::new();
        for (bi, _b) in f.blocks.iter().enumerate() {
            let bid = BlockId(bi);
            if indegree.contains_key(&bid) && (bid == start || indegree[&bid] == 0) {
                ready.push_back(bid);
            }
        }
        indegree.insert(start, 0);

        while let Some(b) = ready.pop_front() {
            let to = edges.get(&b).cloned().unwrap_or_default();
            let probs_b = probs.get(&b).cloned().unwrap_or_default();
            for (k, s) in to.iter().enumerate() {
                let w = got.get(&b).copied().unwrap_or(0.0) * probs_b[k];
                *got.entry(*s).or_insert(0.0) += w;
                let d = indegree.entry(*s).or_insert(0);
                *d -= 1;
                if *d == 0 {
                    ready.push_back(*s);
                }
            }
        }

        let has_cycle = indegree.values().any(|&d| d > 0);
        let region_slot = match loop_id {
            None => root,
            Some(li) => li,
        };
        share[region_slot] = if has_cycle { None } else { Some(got) };
    }

    let mut out: HashMap<BlockId, f64> = HashMap::default();
    for (bi, _b) in f.blocks.iter().enumerate() {
        let bid = BlockId(bi);
        let own_region = innermost.get(&bid).copied();
        let own_slot = match own_region {
            None => root,
            Some(li) => li,
        };
        let own = share[own_slot].as_ref();
        let mut w = match own {
            Some(map) => map.get(&bid).copied().unwrap_or(0.0),
            None => 1.0,
        };
        let mut l = own_region;
        while let Some(li) = l {
            let up_region = parent.get(&li).copied();
            let up_slot = match up_region {
                None => root,
                Some(p) => p,
            };
            let up = share[up_slot].as_ref();
            let up_w = match up {
                Some(map) => map.get(&loops[li].head).copied().unwrap_or(0.0),
                None => 1.0,
            };
            w *= TRIPS * up_w;
            l = up_region;
        }
        out.insert(bid, w);
    }
    out
}

/// For a way into `s`, the node of region `loop_id` that it reaches: `s` itself when its
/// innermost loop is the region, the head of the inner loop it lies in, or `None` when `s`
/// lies outside the region.
fn representative(
    s: BlockId,
    loop_id: Option<usize>,
    innermost: &HashMap<BlockId, usize>,
    parent: &HashMap<usize, usize>,
    loops: &[Loop],
) -> Option<BlockId> {
    let mut l = innermost.get(&s).copied();
    if l == loop_id {
        return Some(s);
    }
    while let Some(li) = l {
        if parent.get(&li).copied() == loop_id {
            return Some(loops[li].head);
        }
        l = parent.get(&li).copied();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use dampfr_frontend::source::SourcePos;
    use dampfr_mir::mir::{BranchHint, Instr, MType, Op, Value};
    use std::rc::Rc;

    fn mk_fn(name: &str) -> Function {
        Function::new(name.to_string(), MType::Void, None)
    }

    fn pos() -> SourcePos {
        SourcePos { file: Rc::new("t.c".to_string()), line: 1, col: 1 }
    }

    fn jump(target: BlockId) -> Instr {
        Instr { op: Op::Jump { target }, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None }
    }

    fn ret() -> Instr {
        Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None }
    }

    fn branch(if_true: BlockId, if_false: BlockId, cond: Value) -> Instr {
        Instr {
            op: Op::Branch { if_true, if_false, hint: BranchHint::None },
            ty: MType::Void,
            ops: vec![cond],
            pos: pos(),
            block: None,
        }
    }

    #[test]
    fn single_block_has_weight_one() {
        let mut f = mk_fn("f");
        let b0 = f.new_block(Some("entry"));
        assert_eq!(b0, BlockId(0));
        f.add(b0, ret());
        let w = of(&f, |_| None);
        assert_eq!(w.get("b0_entry"), Some(&1.0));
    }

    #[test]
    fn simple_loop_gets_depth_one_weight() {
        // entry -> head <-> body, head -> exit.
        let mut f = mk_fn("f");
        let entry = f.new_block(Some("entry"));
        let head = f.new_block(Some("head"));
        let body = f.new_block(Some("body"));
        let exit = f.new_block(Some("exit"));
        let cond = Value::constant(MType::I1, 1);
        f.add(entry, jump(head));
        f.add(head, branch(body, exit, cond));
        f.add(body, jump(head));
        f.add(exit, ret());
        let w = of(&f, |_| None);
        assert_eq!(w.get(&f.blocks[entry.0].name.clone() as &str), Some(&1.0));
        assert_eq!(w.get(&f.blocks[head.0].name.clone() as &str), Some(&8.0));
        assert_eq!(w.get(&f.blocks[body.0].name.clone() as &str), Some(&8.0));
        assert_eq!(w.get(&f.blocks[exit.0].name.clone() as &str), Some(&1.0));
    }

    #[test]
    fn profile_count_overrides_depth_weight() {
        let mut f = mk_fn("f");
        let entry = f.new_block(Some("entry"));
        f.add(entry, ret());
        let w = of(&f, |n| if n == "b0_entry" { Some(42) } else { None });
        assert_eq!(w.get(&f.blocks[entry.0].name.clone() as &str), Some(&42.0));
    }

    #[test]
    fn estimate_on_straight_line_is_one() {
        let mut f = mk_fn("f");
        let entry = f.new_block(None);
        let mid = f.new_block(None);
        let end = f.new_block(None);
        f.add(entry, jump(mid));
        f.add(mid, jump(end));
        f.add(end, ret());
        let e = estimate(&f);
        assert_eq!(e[&entry], 1.0);
        assert_eq!(e[&mid], 1.0);
        assert_eq!(e[&end], 1.0);
    }

    #[test]
    fn estimate_branch_shares_entry_weight_equally() {
        let mut f = mk_fn("f");
        let entry = f.new_block(None);
        let yes = f.new_block(None);
        let no = f.new_block(None);
        let join = f.new_block(None);
        let cond = Value::constant(MType::I1, 1);
        f.add(entry, branch(yes, no, cond));
        f.add(yes, jump(join));
        f.add(no, jump(join));
        f.add(join, ret());
        let e = estimate(&f);
        assert_eq!(e[&entry], 1.0);
        assert!((e[&yes] - 0.5).abs() < 1e-9);
        assert!((e[&no] - 0.5).abs() < 1e-9);
        assert!((e[&join] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn estimated_loop_head_runs_trips_times() {
        // Same shape as simple_loop_gets_depth_one_weight.
        let mut f = mk_fn("f");
        let entry = f.new_block(None);
        let head = f.new_block(None);
        let body = f.new_block(None);
        let exit = f.new_block(None);
        let cond = Value::constant(MType::I1, 1);
        f.add(entry, jump(head));
        f.add(head, branch(body, exit, cond));
        f.add(body, jump(head));
        f.add(exit, ret());
        let w = estimated(&f, |_| None);
        // head runs TRIPS times, body shares TRIPS/2 per entry (since head has 2 successors: body
        // + exit). Entry stays at 1.
        assert!((w[&f.blocks[entry.0].name] - 1.0).abs() < 1e-9);
        assert!((w[&f.blocks[head.0].name] - TRIPS).abs() < 1e-9);
        // body = (TRIPS trips of head) * (prob 0.5 from head -> body) = TRIPS * 0.5 = 4.
        assert!((w[&f.blocks[body.0].name] - TRIPS * 0.5).abs() < 1e-9);
        // exit stays at 1 (the loop's exits share the loop's runs).
        assert!((w[&f.blocks[exit.0].name] - 1.0).abs() < 1e-9);
    }

}
