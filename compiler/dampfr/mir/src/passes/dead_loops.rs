//! Dead loops. Direct port of `dampf.mir.DeadLoops`.
//!
//! Removes a loop (catalogue H) whose body has no store, copy, call or volatile load, whose
//! values nobody reads outside, and which dampf can prove ends: one way out, and the number
//! of head runs is bounded from constants, or from [`Ranges`] on start and bound. The ways
//! in then go straight to where the loop went, with the values its exit phis took from
//! outside the loop.

use crate::analysis::counted_loops::{self, Constants, CountedLoops, Oracle, UNKNOWN};
use crate::analysis::ranges::{Range, Ranges};
use crate::cfg;
use crate::dead_code;
use crate::loops;
use crate::mir::*;
use dampfr_frontend::collections::{HashMap, HashSet};

/// Runs DeadLoops on `f`. Returns whether a loop went.
pub fn run(f: &mut Function) -> bool {
    let mut changed = false;
    let mut again = true;
    while again {
        again = false;
        let idom = cfg::idoms(f);
        let loops = CountedLoops::find(f);
        for i in 0..loops.len() {
            let head_i = loops[i].head();
            // Nested: any other loop whose head lies inside loops[i] — the inner one was not
            // proved finite (it would have gone first: innermost loops come first), so
            // neither is this one.
            let mut nested = false;
            for (j, other) in loops.iter().enumerate() {
                if j != i && loops[i].blocks().contains(&other.head()) {
                    let _ = head_i;
                    nested = true;
                    break;
                }
            }
            if !nested && remove(f, &loops[i], &idom) {
                changed = true;
                again = true;
                break;
            }
        }
    }
    changed
}

/// Tries to remove one loop. Returns whether it went.
fn remove(
    f: &mut Function,
    looop: &counted_loops::Loop,
    idom: &HashMap<BlockId, BlockId>,
) -> bool {
    let in_set: HashSet<BlockId> = looop.blocks().iter().copied().collect();

    // Body: only Jump/Branch terminators, no instruction with an effect.
    for &b in looop.blocks() {
        let iids = f.blocks[b.0].instrs.clone();
        for iid in iids {
            let n = &f.nodes[iid.0];
            if n.op.is_terminator() {
                if !matches!(n.op, Op::Jump { .. } | Op::Branch { .. }) {
                    return false;
                }
            } else if dead_code::has_effect(n) {
                return false;
            }
        }
    }

    // No value of the loop is used outside the loop.
    for b in 0..f.blocks.len() {
        let bid = BlockId(b);
        if in_set.contains(&bid) {
            continue;
        }
        for iid in &f.blocks[b].instrs {
            for op in &f.nodes[iid.0].ops {
                if let Value::Instr(d) = op {
                    if let Some(db) = f.nodes[d.0].block {
                        if in_set.contains(&db) {
                            return false;
                        }
                    }
                }
            }
        }
    }

    // One way out of the loop.
    let mut exit: Option<BlockId> = None;
    let mut to: Option<BlockId> = None;
    for &b in looop.blocks() {
        let Some(tid) = f.terminator(b) else { continue };
        for s in f.successors_of(tid) {
            if !in_set.contains(&s) {
                if exit.is_some() {
                    return false;
                }
                exit = Some(b);
                to = Some(s);
            }
        }
    }
    let Some(exit) = exit else { return false };
    let to_block = to.unwrap();

    // The exit block ends with a Branch with distinct successors.
    let exit_tid = f.terminator(exit).expect("exit has a terminator");
    match &f.nodes[exit_tid.0].op {
        Op::Branch { if_true, if_false, .. } if if_true != if_false => {}
        _ => return false,
    }

    // The exit dominates every latch.
    for &latch in looop.latches() {
        if !loops::dominates(exit, latch, idom) {
            return false;
        }
    }

    // One way out, and the head runs a bounded number of times (constants, or ranges).
    if looop.exits.is_empty() {
        return false;
    }
    let runs_c = looop.runs(&Constants, f);
    let runs_r = if runs_c == UNKNOWN {
        let ranges = Ranges::analyze(f);
        let oracle = RangesOracle { r: &ranges, f };
        looop.runs(&oracle, f)
    } else {
        runs_c
    };
    if runs_c == UNKNOWN && runs_r == UNKNOWN {
        return false;
    }

    // Ways in: predecessors of the head that are outside the loop.
    let head = looop.head();
    let mut outside: Vec<BlockId> = Vec::new();
    for p in &f.blocks[head.0].preds {
        if !in_set.contains(p) && !outside.contains(p) {
            outside.push(*p);
        }
    }
    if outside.is_empty() {
        return false;
    }

    // Phis in `to` and the value each took from the exit edge.
    let mut phis: Vec<InstrId> = Vec::new();
    for iid in &f.blocks[to_block.0].instrs {
        if matches!(f.nodes[iid.0].op, Op::Phi { .. }) {
            phis.push(*iid);
        } else {
            break;
        }
    }
    let mut from_exit: Vec<Value> = Vec::with_capacity(phis.len());
    for &phi in &phis {
        let Op::Phi { from } = &f.nodes[phi.0].op else { unreachable!() };
        let idx = from
            .iter()
            .position(|b| *b == exit)
            .expect("exit is a pred of to");
        from_exit.push(f.nodes[phi.0].ops[idx].clone());
    }

    // The ways in go where the loop went.
    for &p in &outside {
        let edges = cfg::retarget(f, p, head, to_block);
        if edges == 0 {
            return false; // cannot happen for jumps/branches; nothing has changed yet then
        }
        // `cfg::retarget` already extended `to.preds` with `edges` copies of `p`. The phis
        // need matching operands in the same order.
        for _ in 0..edges {
            for (k, &phi) in phis.iter().enumerate() {
                let n = &mut f.nodes[phi.0];
                if let Op::Phi { from } = &mut n.op {
                    from.push(p);
                }
                n.ops.push(from_exit[k].clone());
            }
        }
    }
    cfg::remove_unreachable(f);
    true
}

/// Ranges-based oracle for `CountedLoops`.
struct RangesOracle<'a> {
    r: &'a Ranges,
    f: &'a Function,
}
impl<'a> Oracle for RangesOracle<'a> {
    fn at(&self, v: &Value, b: BlockId, unsigned: bool) -> Option<Range> {
        if unsigned {
            self.r.at_unsigned(self.f, v, b)
        } else {
            self.r.at(self.f, v, b)
        }
    }
}
