//! Licm — direct port of `dampf.mir.Licm`, restricted to the no-load variant.
//!
//! An instruction whose operands are all defined outside a loop gives the same value every
//! round, so it moves to the pre-header. Only cheap, side-effect-free instructions move
//! (arithmetic except mul/div, casts, ptr-adds). Comparisons stay with their branches.
//!
//! Scope: slice-3 does NOT port Gvn, so the load-movability variant (which depends on
//! `Gvn.locate` and alias analysis) is omitted. `run(f)` here corresponds to Java's
//! `Licm.run(MFunction f)`, i.e. `run(null, f, null)` — loads stay in the loop. The loop
//! machinery and the speculation widening via branch hints are kept.

use crate::cfg;
use crate::loops::{self, Loop};
use crate::mir::*;
use std::collections::HashSet;

/// Returns whether anything moved.
pub fn run(f: &mut Function) -> bool {
    let idom = cfg::idoms(f);
    let mut changed = false;
    let loops = loops::find(f);
    for lp in &loops {
        let Some(pre) = preheader(f, lp) else { continue };
        // Blocks whose execution every round of the loop reaches (dominate every latch).
        let mut every: HashSet<BlockId> = HashSet::new();
        for b in &lp.blocks {
            let all = lp.latches.iter().all(|l| loops::dominates(*b, *l, &idom));
            if all {
                every.insert(*b);
            }
        }
        // Blocks we're willing to speculate work from: every + the likely branch successors
        // of speculatable blocks (DAMPF_LIKELY / DAMPF_UNLIKELY hints).
        let mut speculate: HashSet<BlockId> = every.clone();
        let loop_set: HashSet<BlockId> = lp.blocks.iter().copied().collect();
        loop {
            let mut grew = false;
            let snapshot: Vec<BlockId> = speculate.iter().copied().collect();
            for b in snapshot {
                let Some(tid) = f.terminator(b) else { continue };
                if let Op::Branch { if_true, if_false, hint } = &f.nodes[tid.0].op {
                    let likely = match hint {
                        BranchHint::True => Some(*if_true),
                        BranchHint::False => Some(*if_false),
                        BranchHint::None => None,
                    };
                    if let Some(lb) = likely {
                        if loop_set.contains(&lb) && speculate.insert(lb) {
                            grew = true;
                        }
                    }
                }
            }
            if !grew { break; }
        }

        // Move invariant movable instructions. Use a nested fixpoint because moving one
        // instruction (an add) can make a dependent one (a ptradd) invariant.
        loop {
            let mut moved_any = false;
            // Snapshot (block, instruction) pairs so we don't hold a borrow while mutating.
            let candidates: Vec<(BlockId, InstrId)> = lp.blocks.iter()
                .filter(|b| speculate.contains(b))
                .flat_map(|b| f.blocks[b.0].instrs.iter().copied().map(move |iid| (*b, iid)))
                .collect();
            for (b, iid) in candidates {
                if !is_movable_for(f, iid) { continue; }
                if !invariant(f, iid, &loop_set) { continue; }
                let _ = b;
                // Move: remove from current block, insert before pre's terminator.
                let pre_tid = f.terminator(pre).expect("preheader has no terminator");
                f.remove_from_block(iid);
                let node = f.nodes[iid.0].clone();
                // insert_before expects a fresh Instr, but we want to re-insert the same InstrId.
                // Manually splice.
                let (_, pos_in_pre) = f.position(pre_tid);
                f.nodes[iid.0].block = Some(pre);
                f.blocks[pre.0].instrs.insert(pos_in_pre, iid);
                let _ = node;
                moved_any = true;
                changed = true;
            }
            if !moved_any { break; }
        }
    }
    changed
}

fn preheader(f: &Function, lp: &Loop) -> Option<BlockId> {
    let mut pre: Option<BlockId> = None;
    let loop_set: HashSet<BlockId> = lp.blocks.iter().copied().collect();
    for p in &f.blocks[lp.head.0].preds {
        if loop_set.contains(p) { continue; }
        if pre.is_some() { return None; } // two ways in
        pre = Some(*p);
    }
    let pre = pre?;
    let tid = f.terminator(pre)?;
    if let Op::Jump { target } = &f.nodes[tid.0].op {
        if *target == lp.head {
            return Some(pre);
        }
    }
    None
}

fn movable(op: &Op) -> bool {
    match op {
        Op::Bin(b) => match b {
            BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Abds => true,
            BinOp::Shl | BinOp::Lshr | BinOp::Ashr => false, // needs operand check (constant shift)
            _ => false,
        },
        Op::Cast(_) => true,
        Op::PtrAdd => true,
        _ => false,
    }
}

/// Specialisation of `movable` that also permits shifts by a constant amount.
fn is_movable_for(f: &Function, iid: InstrId) -> bool {
    let node = &f.nodes[iid.0];
    match &node.op {
        Op::Bin(b) if matches!(b, BinOp::Shl | BinOp::Lshr | BinOp::Ashr) => {
            matches!(&node.ops[1], Value::Const { .. })
        }
        other => movable(other),
    }
}

fn invariant(f: &Function, iid: InstrId, loop_set: &HashSet<BlockId>) -> bool {
    let ops = &f.nodes[iid.0].ops;
    for v in ops {
        if let Value::Instr(d) = v {
            if let Some(b) = f.nodes[d.0].block {
                if loop_set.contains(&b) {
                    return false;
                }
            }
        }
    }
    true
}

// Replace `movable(op)` with `is_movable_for(f, iid)` by inlining at the call site.
//
// (Rust note: the simple predicate on `&Op` does not see the instruction's operands, so a
// shl/lshr/ashr test needs the full `Instr`. We keep the small wrapper to make the intent
// explicit; the main loop uses it below.)
