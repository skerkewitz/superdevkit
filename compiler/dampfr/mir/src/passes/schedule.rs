//! Schedule — direct port of `dampf.mir.Schedule`.
//!
//! Orders the instructions of each block for the 65816's single accumulator: a value only one
//! later same-block instruction reads moves right before that user, so the code generator can
//! hand it over in A without a store. A value only phis read moves to the end of its block,
//! so a counter the block reads first stays the counter throughout.
//!
//! Load movement is constrained: a load never moves past a copy/call/volatile access, nor
//! past a store that may touch the same bytes (overlap decided by `fixed` + `disjoint`).

use crate::mir::*;
use crate::snes_target;
use dampfr_frontend::collections::HashMap;

/// Returns whether anything moved.
pub fn run(f: &mut Function) -> bool {
    // Count operand uses per instruction; record the single user and whether every user is a phi.
    let mut uses: HashMap<InstrId, usize> = HashMap::default();
    let mut user: HashMap<InstrId, InstrId> = HashMap::default();
    let mut only_phis: HashMap<InstrId, bool> = HashMap::default();
    for b in &f.blocks {
        for iid in &b.instrs {
            let node = &f.nodes[iid.0];
            for v in &node.ops {
                if let Value::Instr(d) = v {
                    *uses.entry(*d).or_insert(0) += 1;
                    user.insert(*d, *iid);
                    let is_phi = matches!(&node.op, Op::Phi { .. });
                    let cur = only_phis.get(d).copied().unwrap_or(true);
                    only_phis.insert(*d, cur && is_phi);
                }
            }
        }
    }

    let mut changed = false;
    for bi in 0..f.blocks.len() {
        let bid = BlockId(bi);
        let mut moved = true;
        let n = f.blocks[bid.0].instrs.len();
        let mut rounds = 0;
        let max_rounds = 4 * n + 1;
        while moved && rounds < max_rounds {
            moved = false;
            rounds += 1;
            let is = f.blocks[bid.0].instrs.clone();
            let is_len = is.len();
            for kr in 0..is_len.saturating_sub(1) {
                let k = is_len - 2 - kr; // iterate from is_len-2 down to 0
                let i = is[k];
                if !movable(&f.nodes[i.0]) || uses.get(&i).copied().unwrap_or(0) != 1 {
                    continue;
                }
                let u = user[&i];
                let u_block = f.nodes[u.0].block;
                if u_block != Some(bid) || matches!(&f.nodes[u.0].op, Op::Phi { .. }) {
                    continue;
                }
                let is_now = &f.blocks[bid.0].instrs;
                let at = match is_now.iter().position(|j| *j == u) {
                    Some(p) => p,
                    None => continue,
                };
                if matches!(&f.nodes[u.0].op, Op::Store { .. }) {
                    if let Some(load_iid) = loaded_value(f, u, bid, &uses) {
                        if i != load_iid {
                            continue; // the loaded value owns the slot before the store
                        }
                    }
                }
                if at == k + 1 {
                    continue; // already in place
                }
                if matches!(&f.nodes[i.0].op, Op::Load { .. }) {
                    if !clear(f, &f.blocks[bid.0].instrs, k + 1, at, i) {
                        continue;
                    }
                }
                let instrs = &mut f.blocks[bid.0].instrs;
                instrs.remove(k);
                instrs.insert(at - 1, i);
                moved = true;
                changed = true;
            }
        }
        changed |= to_end(f, bid, &only_phis);
    }
    changed
}

/// A value only phis read (a loop's step, read along the back edge) moves to the end of its
/// block, before the compare feeding the branch.
fn to_end(f: &mut Function, bid: BlockId, only_phis: &HashMap<InstrId, bool>) -> bool {
    let instrs = &mut f.blocks[bid.0].instrs;
    if instrs.is_empty() { return false; }
    let mut end = instrs.len() - 1; // terminator
    if end > 0 {
        let prev = instrs[end - 1];
        let term = instrs[end];
        if matches!(&f.nodes[prev.0].op, Op::Cmp(_)) {
            if f.nodes[term.0].ops.iter().any(|v| matches!(v, Value::Instr(j) if *j == prev)) {
                end -= 1;
            }
        }
    }
    let mut changed = false;
    if end == 0 { return changed; }
    let mut k = end - 1;
    loop {
        let i = f.blocks[bid.0].instrs[k];
        if matches!(&f.nodes[i.0].op, Op::Bin(_)) && only_phis.get(&i).copied().unwrap_or(false) {
            if k == end - 1 {
                if end == 0 { break; }
                end -= 1;
            } else {
                let instrs = &mut f.blocks[bid.0].instrs;
                instrs.remove(k);
                instrs.insert(end - 1, i);
                if end == 0 { break; }
                end -= 1;
                changed = true;
            }
        }
        if k == 0 { break; }
        k -= 1;
    }
    changed
}

/// A store's value — if it is a load that nothing else reads and the store's address is a
/// pointer + variable (sum computed in A): the load goes right before the store, after the
/// address, and is handed over in A. For a known-base address (global/slot) this heuristic
/// doesn't apply — the order can be whatever frees a counter register.
fn loaded_value(
    f: &Function,
    store_iid: InstrId,
    bid: BlockId,
    uses: &HashMap<InstrId, usize>,
) -> Option<InstrId> {
    let sop0 = f.nodes[store_iid.0].ops.first()?;
    let sop1 = f.nodes[store_iid.0].ops.get(1)?;
    // Address must be a PtrAdd with non-constant offset and non-fixed base.
    let sum_in_a = if let Value::Instr(p) = sop0 {
        if let Op::PtrAdd = &f.nodes[p.0].op {
            let base = &f.nodes[p.0].ops[0];
            let off = &f.nodes[p.0].ops[1];
            !matches!(off, Value::Const { .. })
                && !matches!(base, Value::GlobalAddr(_) | Value::SlotAddr(_))
        } else { false }
    } else { false };
    if !sum_in_a { return None; }
    // Value must be a movable load from the same block with exactly one use.
    if let Value::Instr(l) = sop1 {
        let l_node = &f.nodes[l.0];
        if matches!(l_node.op, Op::Load { is_volatile: false })
            && l_node.block == Some(bid)
            && movable(l_node)
            && uses.get(l).copied().unwrap_or(0) == 1 {
            return Some(*l);
        }
    }
    None
}

fn movable(node: &Instr) -> bool {
    match &node.op {
        Op::Bin(_) | Op::Cmp(_) | Op::Cast(_) | Op::PtrAdd => true,
        Op::Load { is_volatile } => !*is_volatile,
        _ => false,
    }
}

/// No instruction in `instrs[from..to)` may change the memory the load reads.
fn clear(f: &Function, instrs: &[InstrId], from: usize, to: usize, load_iid: InstrId) -> bool {
    let load_addr = &f.nodes[load_iid.0].ops[0];
    let load_size = f.nodes[load_iid.0].ty.size();
    for k in from..to {
        let iid = instrs[k];
        let node = &f.nodes[iid.0];
        match &node.op {
            Op::Store { is_volatile } => {
                let store_addr = &node.ops[0];
                let store_val_size = node.ops[1].ty(f).size();
                if !*is_volatile && disjoint(f, load_addr, load_size, store_addr, store_val_size) {
                    continue;
                }
                if *is_volatile && fixed(f, load_addr).is_some() && is_register(f, store_addr) {
                    continue;
                }
                return false;
            }
            Op::Copy { .. } | Op::Call { .. } => return false,
            Op::Load { is_volatile } if *is_volatile => return false,
            _ => {}
        }
    }
    true
}

/// A pointer made from a constant (inttoptr of Const) that is a plain register.
fn is_register(f: &Function, address: &Value) -> bool {
    let Value::Instr(iid) = address else { return false };
    let node = &f.nodes[iid.0];
    let Op::Cast(k) = &node.op else { return false };
    if *k != CastKind::IntToPtr { return false; }
    let Value::Const { bits, .. } = &node.ops[0] else { return false };
    snes_target::is_plain_register(*bits)
}

/// A global and a constant offset: an address known at link time.
fn fixed(f: &Function, address: &Value) -> Option<(String, i64)> {
    match address {
        Value::GlobalAddr(s) => Some((s.clone(), 0)),
        Value::Instr(iid) => {
            let node = &f.nodes[iid.0];
            if let Op::PtrAdd = &node.op {
                let base = &node.ops[0];
                let off = &node.ops[1];
                if let (Value::GlobalAddr(s), Value::Const { ty, bits, .. }) = (base, off) {
                    return Some((s.clone(), ty.signed(*bits)));
                }
            }
            None
        }
        _ => None,
    }
}

/// Do the load and the store touch different bytes?
fn disjoint(f: &Function, load_addr: &Value, load_size: i32, store_addr: &Value, store_size: i32) -> bool {
    let Some(a) = fixed(f, load_addr) else { return false };
    let Some(b) = fixed(f, store_addr) else { return false };
    if a.0 != b.0 { return true; }
    a.1 + load_size as i64 <= b.1 || b.1 + store_size as i64 <= a.1
}
