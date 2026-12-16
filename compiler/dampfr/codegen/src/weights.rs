//! Rust port of `dampf.backend.Weights`: how often a MIR block runs, for decisions that weigh
//! cycles (K1 of docs/archive/compiler-flaws.md).
//!
//! Three ways to weigh a block:
//! * [`of`] — the profile's count where there is one, else 8 to the power of the block's loop
//!   depth.
//! * [`estimated`] — a region-flow estimate: a loop head runs [`TRIPS`] times per entry, a
//!   branch's successors share the entry weight equally. For the parts of loops in
//!   [`crate::backend::register_choice`].
//! * [`estimate`] — the raw per-block estimate without the profile override, as a `BlockId →
//!   weight` map.
//!
//! The weights and loops of LIR blocks (Java's `Weights.of(LFunction, Map)` and
//! `Weights.loops(MFunction, LFunction)`) are in [`crate::backend::mir_codegen`].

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
mod tests;
