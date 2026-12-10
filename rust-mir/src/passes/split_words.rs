//! SplitWords — direct port of `dampf.mir.SplitWords`.
//!
//! 32-bit values that are only loaded, combined bit by bit and stored become two 16-bit
//! halves. AND/OR/XOR do not carry between halves, so `hash ^= key` on two u32 is two
//! independent 16-bit operations. The SNES is a 16-bit CPU and the halves are no more
//! expensive than two u16 would be.
//!
//! A web of value-producing instructions is split only if every operand and every user can
//! take the halves:
//! - operands must be constants, zero-extensions of a 16-bit value, or other web members;
//! - users must be stores, truncations, `lshr 16`, EQ/NE comparisons, phis in the web, or
//!   other web members.
//!
//! A phi that carries a `phi_known` range (Java's `Instr.Phi.known` guard) is not eligible:
//! Induction / PointerOffsets set it on a phi that has already been reasoned about, so the
//! halves would break the range-bearing contract they established with downstream passes.

use crate::cfg;
use crate::mir::*;
use std::collections::{HashMap, HashSet};

/// Returns whether anything changed.
pub fn run(f: &mut Function) -> bool {
    let removed = cfg::remove_unreachable(f);
    // Build the users map and the candidate set.
    let mut users: HashMap<InstrId, Vec<InstrId>> = HashMap::new();
    let mut web: HashSet<InstrId> = HashSet::new();
    for bi in 0..f.blocks.len() {
        for iid in f.blocks[bi].instrs.clone() {
            for v in f.nodes[iid.0].ops.clone() {
                if let Value::Instr(d) = v {
                    users.entry(d).or_default().push(iid);
                }
            }
            if candidate(f, iid) {
                web.insert(iid);
            }
        }
    }
    // Shrink web until fixpoint: drop entries whose operands or users don't fit.
    loop {
        let before = web.len();
        let drop: Vec<InstrId> = web
            .iter()
            .copied()
            .filter(|i| !operands_fit(f, *i, &web) || !users_fit(f, *i, &web, &users))
            .collect();
        for d in drop {
            web.remove(&d);
        }
        if web.len() == before {
            break;
        }
    }
    if web.is_empty() {
        return removed;
    }

    let order = cfg::reverse_postorder(f);
    // Per-InstrId pair of (lo_half_value, hi_half_value).
    let mut halves: HashMap<InstrId, (Value, Value)> = HashMap::new();
    let mut phi_members: Vec<InstrId> = Vec::new();

    // First pass: allocate empty phi halves (their operands fill in later).
    for &bid in &order {
        for iid in f.blocks[bid.0].instrs.clone() {
            if web.contains(&iid) && matches!(f.nodes[iid.0].op, Op::Phi { .. }) {
                let pos = f.nodes[iid.0].pos.clone();
                let lo = f.add(bid, Instr {
                    op: Op::Phi { from: vec![] }, ty: MType::I16,
                    ops: vec![], pos: pos.clone(), block: None,
                });
                let hi = f.add(bid, Instr {
                    op: Op::Phi { from: vec![] }, ty: MType::I16,
                    ops: vec![], pos, block: None,
                });
                halves.insert(iid, (Value::Instr(lo), Value::Instr(hi)));
                phi_members.push(iid);
            }
        }
    }

    // Second pass: split loads and bin ops. Insertion is before the original instruction, so
    // operand uses (via Value::Instr) later resolve through `halves` — the old instr stays
    // around momentarily but will be removed at the end of the pass.
    for &bid in &order {
        for iid in f.blocks[bid.0].instrs.clone() {
            if !web.contains(&iid) {
                continue;
            }
            if matches!(f.nodes[iid.0].op, Op::Phi { .. }) {
                continue;
            }
            let node_op = f.nodes[iid.0].op.clone();
            let pos = f.nodes[iid.0].pos.clone();
            match &node_op {
                Op::Load { .. } => {
                    let ptr = f.nodes[iid.0].ops[0].clone();
                    let lo = f.insert_before(iid, Instr {
                        op: Op::Load { is_volatile: false }, ty: MType::I16,
                        ops: vec![ptr.clone()], pos: pos.clone(), block: None,
                    });
                    let high_ptr = f.insert_before(iid, Instr {
                        op: Op::PtrAdd, ty: MType::Ptr,
                        ops: vec![ptr, Value::Const { ty: MType::I16, bits: 2 }],
                        pos: pos.clone(), block: None,
                    });
                    let hi = f.insert_before(iid, Instr {
                        op: Op::Load { is_volatile: false }, ty: MType::I16,
                        ops: vec![Value::Instr(high_ptr)], pos, block: None,
                    });
                    halves.insert(iid, (Value::Instr(lo), Value::Instr(hi)));
                }
                Op::Bin(bop) => {
                    let a = f.nodes[iid.0].ops[0].clone();
                    let b = f.nodes[iid.0].ops[1].clone();
                    let a_lo = half(f, &a, 0, &halves);
                    let a_hi = half(f, &a, 1, &halves);
                    let b_lo = half(f, &b, 0, &halves);
                    let b_hi = half(f, &b, 1, &halves);
                    let lo = f.insert_before(iid, Instr {
                        op: Op::Bin(*bop), ty: MType::I16,
                        ops: vec![a_lo, b_lo], pos: pos.clone(), block: None,
                    });
                    let hi = f.insert_before(iid, Instr {
                        op: Op::Bin(*bop), ty: MType::I16,
                        ops: vec![a_hi, b_hi], pos, block: None,
                    });
                    halves.insert(iid, (Value::Instr(lo), Value::Instr(hi)));
                }
                _ => panic!("cannot split instruction kind"),
            }
        }
    }

    // Fill phi halves with their incoming operands.
    for phi_iid in &phi_members {
        let (from_list, op_values) = match &f.nodes[phi_iid.0].op {
            Op::Phi { from } => (from.clone(), f.nodes[phi_iid.0].ops.clone()),
            _ => unreachable!(),
        };
        let (lo_val, hi_val) = halves[phi_iid].clone();
        let lo_id = match lo_val { Value::Instr(i) => i, _ => unreachable!() };
        let hi_id = match hi_val { Value::Instr(i) => i, _ => unreachable!() };
        for (pred, operand) in from_list.iter().zip(op_values.iter()) {
            let lo_half = half(f, operand, 0, &halves);
            let hi_half = half(f, operand, 1, &halves);
            if let Op::Phi { from } = &mut f.nodes[lo_id.0].op {
                from.push(*pred);
            }
            f.nodes[lo_id.0].ops.push(lo_half);
            if let Op::Phi { from } = &mut f.nodes[hi_id.0].op {
                from.push(*pred);
            }
            f.nodes[hi_id.0].ops.push(hi_half);
            // The destination block's `preds` list already has the predecessor from the
            // original phi — do not add again.
        }
    }

    // Now rewrite users of web members that aren't in the web themselves.
    let mut replaced: HashMap<InstrId, Value> = HashMap::new();
    let web_vec: Vec<InstrId> = web.iter().copied().collect();
    for i in &web_vec {
        let us: Vec<InstrId> = users.get(i).cloned().unwrap_or_default();
        for u in us {
            if web.contains(&u) {
                continue;
            }
            let (lo, hi) = halves[i].clone();
            let u_op = f.nodes[u.0].op.clone();
            let u_pos = f.nodes[u.0].pos.clone();
            match &u_op {
                Op::Store { .. } => {
                    let ptr = f.nodes[u.0].ops[0].clone();
                    f.insert_before(u, Instr {
                        op: Op::Store { is_volatile: false }, ty: MType::Void,
                        ops: vec![ptr.clone(), lo.clone()], pos: u_pos.clone(), block: None,
                    });
                    let high_ptr = f.insert_before(u, Instr {
                        op: Op::PtrAdd, ty: MType::Ptr,
                        ops: vec![ptr, Value::Const { ty: MType::I16, bits: 2 }],
                        pos: u_pos.clone(), block: None,
                    });
                    f.insert_before(u, Instr {
                        op: Op::Store { is_volatile: false }, ty: MType::Void,
                        ops: vec![Value::Instr(high_ptr), hi.clone()], pos: u_pos, block: None,
                    });
                    // The original store is removed below (after `replaced` processing).
                    f.remove_from_block(u);
                }
                Op::Cmp(_) => {
                    if !replaced.contains_key(&u) {
                        let v = equality(f, u, &halves);
                        replaced.insert(u, v);
                    }
                }
                Op::Cast(k) => {
                    let new_val = if *k == CastKind::Trunc && f.nodes[u.0].ty == MType::I16 {
                        lo
                    } else {
                        let trunc = f.insert_before(u, Instr {
                            op: Op::Cast(CastKind::Trunc), ty: f.nodes[u.0].ty,
                            ops: vec![lo], pos: u_pos, block: None,
                        });
                        Value::Instr(trunc)
                    };
                    replaced.insert(u, new_val);
                }
                Op::Bin(_) => {
                    // lshr 16 — extract the high half, zero-extended back to I32.
                    let ext = f.insert_before(u, Instr {
                        op: Op::Cast(CastKind::Zext), ty: MType::I32,
                        ops: vec![hi], pos: u_pos, block: None,
                    });
                    replaced.insert(u, Value::Instr(ext));
                }
                _ => panic!("cannot read halves in user instruction"),
            }
        }
    }

    cfg::replace_uses(f, &replaced);
    for iid in replaced.keys() {
        f.remove_from_block(*iid);
    }
    for iid in &web_vec {
        f.remove_from_block(*iid);
    }
    true
}

/// c, an EQ or NE of two 32-bit values, on their halves: zero exactly if every half is equal.
fn equality(
    f: &mut Function,
    c: InstrId,
    halves: &HashMap<InstrId, (Value, Value)>,
) -> Value {
    let pred = match &f.nodes[c.0].op {
        Op::Cmp(p) => *p,
        _ => unreachable!(),
    };
    let pos = f.nodes[c.0].pos.clone();
    let a = f.nodes[c.0].ops[0].clone();
    let b = f.nodes[c.0].ops[1].clone();
    let lo = difference(f, c, &a, &b, 0, halves);
    let hi = difference(f, c, &a, &b, 1, halves);
    let any = if let Value::Const { bits: 0, .. } = &lo {
        hi
    } else if let Value::Const { bits: 0, .. } = &hi {
        lo
    } else {
        let or = f.insert_before(c, Instr {
            op: Op::Bin(BinOp::Or), ty: MType::I16,
            ops: vec![lo, hi], pos: pos.clone(), block: None,
        });
        Value::Instr(or)
    };
    let new_cmp = f.insert_before(c, Instr {
        op: Op::Cmp(pred), ty: MType::I1,
        ops: vec![any, Value::Const { ty: MType::I16, bits: 0 }], pos, block: None,
    });
    Value::Instr(new_cmp)
}

fn difference(
    f: &mut Function,
    at: InstrId,
    a: &Value,
    b: &Value,
    w: usize,
    halves: &HashMap<InstrId, (Value, Value)>,
) -> Value {
    let ah = half(f, a, w, halves);
    let bh = half(f, b, w, halves);
    if let Value::Const { bits: 0, .. } = &bh {
        return ah;
    }
    if let Value::Const { bits: 0, .. } = &ah {
        return bh;
    }
    let pos = f.nodes[at.0].pos.clone();
    let xor = f.insert_before(at, Instr {
        op: Op::Bin(BinOp::Xor), ty: MType::I16,
        ops: vec![ah, bh], pos, block: None,
    });
    Value::Instr(xor)
}

/// A 32-bit load (non-volatile), AND/OR/XOR, or phi.
fn candidate(f: &Function, iid: InstrId) -> bool {
    let i = &f.nodes[iid.0];
    if i.ty != MType::I32 {
        return false;
    }
    match &i.op {
        Op::Load { is_volatile } => !*is_volatile,
        Op::Bin(b) => matches!(b, BinOp::And | BinOp::Or | BinOp::Xor),
        Op::Phi { .. } => !f.phi_known.contains_key(&iid),
        _ => false,
    }
}

fn operands_fit(f: &Function, iid: InstrId, web: &HashSet<InstrId>) -> bool {
    if matches!(f.nodes[iid.0].op, Op::Load { .. }) {
        return true;
    }
    for v in &f.nodes[iid.0].ops {
        if !has_halves(f, v, web) {
            return false;
        }
    }
    true
}

/// A split-eligible operand: a constant, a web member, or a zero-extension of a 16-bit value.
fn has_halves(f: &Function, v: &Value, web: &HashSet<InstrId>) -> bool {
    match v {
        Value::Const { .. } => true,
        Value::Instr(iid) => {
            if web.contains(iid) {
                return true;
            }
            if let Op::Cast(CastKind::Zext) = &f.nodes[iid.0].op {
                if let Some(op) = f.nodes[iid.0].ops.first() {
                    return op.ty(f) == MType::I16;
                }
            }
            false
        }
        _ => false,
    }
}

fn users_fit(
    f: &Function,
    iid: InstrId,
    web: &HashSet<InstrId>,
    users: &HashMap<InstrId, Vec<InstrId>>,
) -> bool {
    let empty = Vec::new();
    for u in users.get(&iid).unwrap_or(&empty) {
        let unode = &f.nodes[u.0];
        let fits = match &unode.op {
            Op::Store { is_volatile } => {
                if *is_volatile {
                    false
                } else {
                    // The stored value must be our value, and the pointer must not be.
                    matches!(&unode.ops[1], Value::Instr(j) if *j == iid)
                        && !matches!(&unode.ops[0], Value::Instr(j) if *j == iid)
                }
            }
            Op::Cast(k) => {
                matches!(k, CastKind::Trunc)
                    && (unode.ty == MType::I16 || unode.ty == MType::I8)
            }
            Op::Bin(b) => {
                if web.contains(u) {
                    true
                } else {
                    // lshr 16 reading our value.
                    *b == BinOp::Lshr
                        && matches!(&unode.ops[0], Value::Instr(j) if *j == iid)
                        && matches!(&unode.ops[1], Value::Const { bits: 16, .. })
                }
            }
            Op::Phi { .. } => web.contains(u),
            Op::Cmp(pred) => {
                (*pred == Pred::Eq || *pred == Pred::Ne)
                    && has_halves(f, &unode.ops[0], web)
                    && has_halves(f, &unode.ops[1], web)
            }
            _ => false,
        };
        if !fits {
            return false;
        }
    }
    true
}

/// Half `w` (0 low, 1 high) of a value.
fn half(
    f: &Function,
    v: &Value,
    w: usize,
    halves: &HashMap<InstrId, (Value, Value)>,
) -> Value {
    match v {
        Value::Const { bits, .. } => {
            let shifted = (*bits as u64) >> (16 * w);
            Value::Const { ty: MType::I16, bits: (shifted & 0xFFFF) as i64 }
        }
        Value::Instr(iid) => {
            if let Some((lo, hi)) = halves.get(iid) {
                return if w == 0 { lo.clone() } else { hi.clone() };
            }
            // A zext of a 16-bit value not in the web: low half is the operand, high half is 0.
            if let Op::Cast(CastKind::Zext) = &f.nodes[iid.0].op {
                if w == 0 {
                    return f.nodes[iid.0].ops[0].clone();
                } else {
                    return Value::Const { ty: MType::I16, bits: 0 };
                }
            }
            panic!("half: no halves for instr {:?}", iid);
        }
        _ => panic!("half: unsupported value"),
    }
}
