//! Licm — direct port of `dampf.mir.Licm`.
//!
//! An instruction whose operands are all defined outside a loop gives the same value every
//! round, so it moves to the pre-header. Only cheap, side-effect-free instructions move
//! (arithmetic except mul/div, casts, ptr-adds). Comparisons stay with their branches.
//!
//! The `run_with_loads` entry point is Java's `run(m, f, writes)`: a load moves too when
//! nothing in the loop may write what it reads (alias analysis via [`crate::passes::gvn`]),
//! the load is not volatile, and either it sits in the loop head or its base is a Global /
//! a known slot offset. The no-load `run(f)` mirrors Java's `run(MFunction f)`.

use crate::cfg;
use crate::loops::{self, Loop};
use crate::mir::*;
use crate::passes::gvn;
use dampfr_frontend::collections::HashMap;
use dampfr_frontend::collections::HashSet;

/// Returns whether anything moved. Loads stay in the loop (no alias information).
pub fn run(f: &mut Function) -> bool {
    run_impl(f, None, None)
}

/// Full variant: a load may hoist too when alias analysis clears it.
///
/// `writes` maps function index → whether that function may write memory, as produced by
/// [`crate::passes::gvn::writes_memory`]. The caller owns the module so we don't double-borrow.
pub fn run_with_loads(m: &Module, f: &mut Function, writes: &HashMap<usize, bool>) -> bool {
    run_impl(f, Some(m), Some(writes))
}

fn run_impl(f: &mut Function, m: Option<&Module>, writes: Option<&HashMap<usize, bool>>) -> bool {
    let idom = cfg::idoms(f);
    let mut changed = false;
    let loops = loops::find(f);
    for lp in &loops {
        let Some(pre) = preheader(f, lp) else { continue };
        let mut every: HashSet<BlockId> = HashSet::default();
        for b in &lp.blocks {
            let all = lp.latches.iter().all(|l| loops::dominates(*b, *l, &idom));
            if all { every.insert(*b); }
        }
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
                        if loop_set.contains(&lb) && speculate.insert(lb) { grew = true; }
                    }
                }
            }
            if !grew { break; }
        }

        loop {
            let mut moved_any = false;
            let candidates: Vec<(BlockId, InstrId)> = lp.blocks.iter()
                .filter(|b| speculate.contains(b))
                .flat_map(|b| f.blocks[b.0].instrs.iter().copied().map(move |iid| (*b, iid)))
                .collect();
            for (b, iid) in candidates {
                let in_every = every.contains(&b);
                let is_load_candidate = in_every
                    && matches!(f.nodes[iid.0].op, Op::Load { is_volatile: false })
                    && m.is_some() && writes.is_some()
                    && invariant(f, iid, &loop_set)
                    && load_movable(f, iid, b, lp, m.unwrap(), writes.unwrap());
                let is_pure_candidate = is_movable_for(f, iid) && invariant(f, iid, &loop_set);
                if !is_load_candidate && !is_pure_candidate { continue; }
                let pre_tid = f.terminator(pre).expect("preheader has no terminator");
                f.remove_from_block(iid);
                let (_, pos_in_pre) = f.position(pre_tid);
                f.nodes[iid.0].block = Some(pre);
                f.blocks[pre.0].instrs.insert(pos_in_pre, iid);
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
        if pre.is_some() { return None; }
        pre = Some(*p);
    }
    let pre = pre?;
    let tid = f.terminator(pre)?;
    if let Op::Jump { target } = &f.nodes[tid.0].op {
        if *target == lp.head { return Some(pre); }
    }
    None
}

fn movable(op: &Op) -> bool {
    match op {
        Op::Bin(b) => matches!(b,
            BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Abds),
        Op::Cast(_) => true,
        Op::PtrAdd => true,
        _ => false,
    }
}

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
    for v in &f.nodes[iid.0].ops {
        if let Value::Instr(d) = v {
            if let Some(b) = f.nodes[d.0].block {
                if loop_set.contains(&b) { return false; }
            }
        }
    }
    true
}

/// Whether a load can move out of the loop: no store/copy/writing-call in the loop may
/// overlap it, and reading once before the loop starts is safe (head-only, or address is a
/// named global / known slot offset).
fn load_movable(
    f: &Function,
    iid: InstrId,
    b: BlockId,
    lp: &Loop,
    m: &Module,
    writes: &HashMap<usize, bool>,
) -> bool {
    let node = &f.nodes[iid.0];
    let addr = node.ops[0].clone();
    let at = gvn::locate(f, &addr);
    let size = node.ty.size();
    // Outside the head, the loop may not run; the load's address must be in a named object
    // whose read is safe anywhere — a global, or a named base with an exact offset.
    if matches!(node.op, Op::Load { is_volatile: true }) { return false; }
    if b != lp.head {
        let base_is_global = matches!(at.base, Value::GlobalAddr(_));
        let named_exact = at.exact && matches!(at.base, Value::GlobalAddr(_) | Value::SlotAddr(_));
        if !base_is_global && !named_exact { return false; }
    }
    for x in &lp.blocks {
        for i in &f.blocks[x.0].instrs {
            let n = &f.nodes[i.0];
            let writes_it = match &n.op {
                Op::Store { .. } => {
                    let s_size = n.ops[1].ty(f).size();
                    gvn::may_overlap(f, &n.ops[0], s_size, &addr, size)
                }
                Op::Copy { .. } => true,
                Op::Call { callee } => match m.by_name.get(callee) {
                    Some(ci) => *writes.get(ci).unwrap_or(&true),
                    None => true,
                },
                _ => false,
            };
            if writes_it { return false; }
        }
    }
    true
}
