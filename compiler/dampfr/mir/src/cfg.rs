//! Control flow graph helpers for passes. Direct port of `dampf.mir.Cfg`.
//!
//! All helpers operate on a single `Function`. Edge changes keep predecessor lists and phi
//! operand lists coherent so the verifier passes after each one.

use crate::mir::*;
use dampfr_frontend::collections::{HashMap, HashSet};

/// Removes one `from → to` edge: the predecessor entry and the phi operands that came along it.
/// Panics if `from` is not in `to.preds`.
pub fn remove_edge(f: &mut Function, from: BlockId, to: BlockId) {
    let k = f.blocks[to.0].preds.iter().position(|p| *p == from)
        .expect("from is not a predecessor of to");
    f.blocks[to.0].preds.remove(k);
    // Drop the matching phi operand from every phi in `to`.
    for iid in f.blocks[to.0].instrs.clone() {
        if let Op::Phi { from: ref mut phi_from } = f.nodes[iid.0].op {
            if let Some(j) = phi_from.iter().position(|b| *b == from) {
                phi_from.remove(j);
                f.nodes[iid.0].ops.remove(j);
            }
        } else {
            // Phis are at the front; stop at the first non-phi.
            break;
        }
    }
}

/// Replaces `block`'s terminator by a jump to `target`. The other outgoing edges go.
/// Panics if `target` is not a successor of `block`.
pub fn jump_to(f: &mut Function, block: BlockId, target: BlockId) {
    let old_tid = f.terminator(block).expect("block has no terminator");
    let succs = f.successors_of(old_tid);
    if !succs.contains(&target) {
        panic!("{:?} is not a successor of {:?}", target, block);
    }
    let pos = f.nodes[old_tid.0].pos.clone();
    // Collect the non-target successors, counting each occurrence; each must shed one pred edge.
    for s in &succs {
        if *s != target {
            remove_edge(f, block, *s);
        }
    }
    // But if `target` appears more than once (e.g. a branch's then == else or a switch with
    // duplicates), the remaining pred edge to target would be incorrect for the new Jump
    // (which contributes one). Reduce target's pred edges from `block` to exactly one.
    let target_count = succs.iter().filter(|s| **s == target).count();
    if target_count > 1 {
        let to_remove = target_count - 1;
        for _ in 0..to_remove {
            remove_edge(f, block, target);
        }
    }
    let new_term = Instr {
        op: Op::Jump { target },
        ty: MType::Void,
        ops: vec![],
        pos,
        block: Some(block),
    };
    // Replace the last instr in place; preds for `target` already carry the right count.
    let n = f.blocks[block.0].instrs.len();
    let new_id = InstrId(f.nodes.len());
    f.nodes.push(new_term);
    f.nodes[old_tid.0].block = None;
    f.blocks[block.0].instrs[n - 1] = new_id;
}

/// Moves every edge `p → from` to `p → to`: `p`'s terminator is rewritten accordingly. Returns
/// the number of edges moved (0 if `p`'s terminator cannot be changed — e.g. Ret, Unreachable).
pub fn retarget(f: &mut Function, p: BlockId, from: BlockId, to: BlockId) -> usize {
    let old_tid = f.terminator(p).expect("block has no terminator");
    let pos = f.nodes[old_tid.0].pos.clone();
    let old_ops = f.nodes[old_tid.0].ops.clone();
    let new_op: Option<(Op, Vec<Value>)> = match &f.nodes[old_tid.0].op {
        Op::Jump { target } if *target == from => Some((Op::Jump { target: to }, vec![])),
        Op::Jump { target: _ } => return 0, // target != from: no edges to move
        Op::Branch { if_true, if_false, hint } => {
            let new_t = if *if_true == from { to } else { *if_true };
            let new_f = if *if_false == from { to } else { *if_false };
            Some((Op::Branch { if_true: new_t, if_false: new_f, hint: *hint }, old_ops.clone()))
        }
        Op::Switch { cases, targets, otherwise } => {
            let new_otherwise = if *otherwise == from { to } else { *otherwise };
            let new_targets: Vec<BlockId> = targets.iter()
                .map(|b| if *b == from { to } else { *b }).collect();
            Some((
                Op::Switch { cases: cases.clone(), targets: new_targets, otherwise: new_otherwise },
                old_ops.clone(),
            ))
        }
        Op::Ret | Op::Unreachable => None,
        _ => None,
    };
    let Some((new_op_kind, new_ops)) = new_op else { return 0; };

    let edges = f.successors_of(old_tid).iter().filter(|s| **s == from).count();
    if edges == 0 {
        return 0;
    }

    // Remove `edges` pred entries from `from`, add `edges` pred entries to `to`.
    for _ in 0..edges {
        let k = f.blocks[from.0].preds.iter().position(|q| *q == p)
            .expect("p not in from.preds");
        f.blocks[from.0].preds.remove(k);
        f.blocks[to.0].preds.push(p);
    }

    let new_term = Instr {
        op: new_op_kind, ty: MType::Void, ops: new_ops, pos, block: Some(p),
    };
    let n = f.blocks[p.0].instrs.len();
    let new_id = InstrId(f.nodes.len());
    f.nodes.push(new_term);
    f.nodes[old_tid.0].block = None;
    f.blocks[p.0].instrs[n - 1] = new_id;
    edges
}

/// Blocks reachable from `entry` following successors.
pub fn reachable(f: &Function) -> HashSet<BlockId> {
    let mut seen: HashSet<BlockId> = HashSet::default();
    let mut work: Vec<BlockId> = vec![f.entry()];
    while let Some(b) = work.pop() {
        if seen.insert(b) {
            if let Some(t) = f.terminator(b) {
                for s in f.successors_of(t) {
                    work.push(s);
                }
            }
        }
    }
    seen
}

/// Removes blocks control can never reach. Returns whether any were removed.
pub fn remove_unreachable(f: &mut Function) -> bool {
    remove_unreachable_renumbering(f).is_some()
}

/// [`remove_unreachable`] for a caller that keeps block ids of its own: the blocks that stay move
/// up, and the result has the new id of each by its old one (`None`: nothing was removed).
pub fn remove_unreachable_renumbering(f: &mut Function) -> Option<HashMap<BlockId, BlockId>> {
    let live = reachable(f);
    let dead: Vec<BlockId> = (0..f.blocks.len()).map(BlockId).filter(|b| !live.contains(b)).collect();
    if dead.is_empty() {
        return None;
    }
    // First, cut edges from dead blocks to any live successors (shed their phi operands).
    for d in &dead {
        if let Some(t) = f.terminator(*d) {
            for s in f.successors_of(t) {
                if live.contains(&s) {
                    remove_edge(f, *d, s);
                }
            }
        }
    }
    // Compact the block list, remapping BlockIds inside instruction ops and preds lists.
    let mut new_index: HashMap<BlockId, BlockId> = HashMap::default();
    let mut new_blocks: Vec<Block> = Vec::new();
    for (i, b) in f.blocks.drain(..).enumerate() {
        let old = BlockId(i);
        if live.contains(&old) {
            new_index.insert(old, BlockId(new_blocks.len()));
            new_blocks.push(b);
        }
    }
    f.blocks = new_blocks;
    // Remap preds.
    for b in &mut f.blocks {
        for p in &mut b.preds { *p = new_index[p]; }
    }
    // Remap instruction operand block refs (phi.from, jump.target, branch.{if_true,if_false},
    // switch.{targets,otherwise}). Also fix node.block for every node still in use.
    for n in &mut f.nodes {
        if let Some(b) = &mut n.block {
            match new_index.get(b) {
                Some(nb) => *b = *nb,
                None => n.block = None,
            }
        }
        match &mut n.op {
            Op::Jump { target } => {
                if let Some(nb) = new_index.get(target) { *target = *nb; }
            }
            Op::Branch { if_true, if_false, .. } => {
                if let Some(nb) = new_index.get(if_true) { *if_true = *nb; }
                if let Some(nb) = new_index.get(if_false) { *if_false = *nb; }
            }
            Op::Switch { targets, otherwise, .. } => {
                for t in targets.iter_mut() {
                    if let Some(nb) = new_index.get(t) { *t = *nb; }
                }
                if let Some(nb) = new_index.get(otherwise) { *otherwise = *nb; }
            }
            Op::Phi { from } => {
                for b in from.iter_mut() {
                    if let Some(nb) = new_index.get(b) { *b = *nb; }
                }
            }
            _ => {}
        }
    }
    Some(new_index)
}

/// Reverse postorder of the reachable blocks.
pub fn reverse_postorder(f: &Function) -> Vec<BlockId> {
    let mut post: Vec<BlockId> = Vec::new();
    let mut seen: HashSet<BlockId> = HashSet::default();
    let mut stack: Vec<(BlockId, usize)> = vec![(f.entry(), 0)];
    seen.insert(f.entry());
    while let Some((b, k)) = stack.last().copied() {
        let succ: Vec<BlockId> = match f.terminator(b) {
            Some(t) => f.successors_of(t),
            None => Vec::new(),
        };
        if k < succ.len() {
            stack.last_mut().unwrap().1 = k + 1;
            let s = succ[k];
            if seen.insert(s) {
                stack.push((s, 0));
            }
        } else {
            post.push(b);
            stack.pop();
        }
    }
    post.reverse();
    post
}

/// Immediate dominators (Cooper/Harvey/Kennedy). Each reachable block maps to its idom; the
/// entry maps to itself.
pub fn idoms(f: &Function) -> HashMap<BlockId, BlockId> {
    let rpo = reverse_postorder(f);
    let order: HashMap<BlockId, usize> = rpo.iter().enumerate().map(|(i, b)| (*b, i)).collect();
    let mut idom: HashMap<BlockId, BlockId> = HashMap::default();
    idom.insert(f.entry(), f.entry());
    let mut changed = true;
    while changed {
        changed = false;
        for &b in &rpo {
            if b == f.entry() { continue; }
            let mut d: Option<BlockId> = None;
            for p in &f.blocks[b.0].preds {
                if !idom.contains_key(p) { continue; }
                d = Some(match d {
                    None => *p,
                    Some(cur) => intersect(*p, cur, &idom, &order),
                });
            }
            if let Some(d) = d {
                if idom.get(&b) != Some(&d) {
                    idom.insert(b, d);
                    changed = true;
                }
            }
        }
    }
    idom
}

fn intersect(mut a: BlockId, mut b: BlockId, idom: &HashMap<BlockId, BlockId>, order: &HashMap<BlockId, usize>) -> BlockId {
    while a != b {
        while order[&a] > order[&b] { a = idom[&a]; }
        while order[&b] > order[&a] { b = idom[&b]; }
    }
    a
}

/// The dominator tree as children lists, in reverse postorder.
pub fn dom_children(f: &Function, idom: &HashMap<BlockId, BlockId>) -> HashMap<BlockId, Vec<BlockId>> {
    let mut children: HashMap<BlockId, Vec<BlockId>> = HashMap::default();
    for b in reverse_postorder(f) {
        children.entry(b).or_default();
        if b != f.entry() {
            children.entry(idom[&b]).or_default().push(b);
        }
    }
    children
}

/// Replaces operand instructions by the values the pass decided to use instead (follows
/// chains). Mirrors `DeadCode.replaceUses`.
pub fn replace_uses(f: &mut Function, replaced: &HashMap<InstrId, Value>) {
    if replaced.is_empty() { return; }
    for n in &mut f.nodes {
        for op in &mut n.ops {
            let mut cur = op.clone();
            while let Value::Instr(iid) = &cur {
                match replaced.get(iid) {
                    Some(next) => cur = next.clone(),
                    None => break,
                }
            }
            // Only overwrite if chain actually moved.
            if !Value::same(&cur, op) {
                *op = cur;
            }
        }
    }
}
