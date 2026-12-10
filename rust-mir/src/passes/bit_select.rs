//! BitSelect — direct port of `dampf.mir.BitSelect`.
//!
//! Rewrites `(x & M) ? K : 0` with `M` and `K` single bits as `x & M`, shifted from `M`'s
//! place to `K`'s; `(x & M) ? 0 : K` the same, with the bit inverted first. In MIR this is a
//! branch on `cmp ne (and x, M), 0` and a φ of `K` and 0 in the merge; the φ becomes the
//! masked bit, and the branch, now without a reason, goes away in `Simplify`.

use crate::cfg;
use crate::mir::*;
use std::collections::HashMap;

/// Returns whether anything changed.
pub fn run(f: &mut Function) -> bool {
    let idom = cfg::idoms(f);
    let mut replaced: HashMap<InstrId, Value> = HashMap::new();
    let block_ids: Vec<BlockId> = (0..f.blocks.len()).map(BlockId).collect();
    for j in block_ids {
        let instrs: Vec<InstrId> = f.blocks[j.0].instrs.clone();
        for iid in instrs {
            // Stop at the first non-phi in the block (phis come first).
            if !matches!(&f.nodes[iid.0].op, Op::Phi { .. }) {
                break;
            }
            let d = idom.get(&j).copied();
            if let Some(v) = select(f, iid, j, d) {
                replaced.insert(iid, v);
            }
        }
    }
    cfg::replace_uses(f, &replaced);
    for iid in replaced.keys() {
        f.remove_from_block(*iid);
    }
    !replaced.is_empty()
}

fn is_int(t: MType) -> bool {
    matches!(t, MType::I1 | MType::I8 | MType::I16 | MType::I32)
}

fn select(f: &mut Function, p_id: InstrId, j: BlockId, d: Option<BlockId>) -> Option<Value> {
    let d = d?;
    if d == j {
        return None; // idom of entry is itself; a phi at the entry has no branch to decode
    }
    // Snapshot of the phi.
    let (p_ty, p_pos, p_from, p_ops) = match &f.nodes[p_id.0] {
        Instr { op: Op::Phi { from }, ty, pos, ops, .. } => (*ty, pos.clone(), from.clone(), ops.clone()),
        _ => return None,
    };
    if p_from.len() != 2 || !is_int(p_ty) || p_ty == MType::I1 {
        return None;
    }
    // The idom's terminator must be a non-degenerate branch on `cmp eq/ne (and x, mask), 0`.
    let d_term = f.terminator(d)?;
    let (br_if_true, br_if_false, br_cond) = match &f.nodes[d_term.0] {
        Instr { op: Op::Branch { if_true, if_false, .. }, ops, .. } => (*if_true, *if_false, ops[0].clone()),
        _ => return None,
    };
    if br_if_true == br_if_false {
        return None;
    }
    let Value::Instr(cmp_id) = &br_cond else { return None };
    let (c_pred, c_ops) = match &f.nodes[cmp_id.0] {
        Instr { op: Op::Cmp(p), ops, .. } => (*p, ops.clone()),
        _ => return None,
    };
    if c_pred != Pred::Eq && c_pred != Pred::Ne {
        return None;
    }
    // c.op(1) must be const zero.
    let Value::Const { bits: z_bits, .. } = &c_ops[1] else { return None };
    if *z_bits != 0 {
        return None;
    }
    // c.op(0) must be `and x, mask` with mask a single-bit constant.
    let Value::Instr(m_id) = &c_ops[0] else { return None };
    let (m_ty, m_ops, m_pos) = match &f.nodes[m_id.0] {
        Instr { op: Op::Bin(BinOp::And), ty, ops, pos, .. } => (*ty, ops.clone(), pos.clone()),
        _ => return None,
    };
    let _ = m_pos;
    let Value::Const { bits: mask_bits, .. } = &m_ops[1] else { return None };
    if (*mask_bits as u64).count_ones() != 1 {
        return None;
    }
    let mask_bits = *mask_bits;

    // Which successor is "the bit is set"?
    let (set, clear) = if c_pred == Pred::Ne {
        (br_if_true, br_if_false)
    } else {
        (br_if_false, br_if_true)
    };

    let mut when_set: Option<Value> = None;
    let mut when_clear: Option<Value> = None;
    for k in 0..2 {
        let from_blk = p_from[k];
        let from_is_d = from_blk == d;
        let arm = if from_is_d {
            if br_if_true == j { br_if_true } else { br_if_false }
        } else {
            from_blk
        };
        if !from_is_d {
            // The predecessor must be a one-instruction jump block whose only pred is d.
            let preds = &f.blocks[from_blk.0].preds;
            if preds.len() != 1 || preds[0] != d {
                return None;
            }
            if f.blocks[from_blk.0].instrs.len() != 1 {
                return None;
            }
            let only = f.blocks[from_blk.0].instrs[0];
            if !matches!(&f.nodes[only.0].op, Op::Jump { .. }) {
                return None;
            }
        }
        let is_set = if from_is_d { set == j } else { arm == set };
        let is_clear = if from_is_d { clear == j } else { arm == clear };
        if is_set == is_clear {
            return None;
        }
        if is_set {
            when_set = Some(p_ops[k].clone());
        } else {
            when_clear = Some(p_ops[k].clone());
        }
    }
    let when_set = when_set?;
    let when_clear = when_clear?;

    // K when set and 0 when clear (no inversion), or the other way (inverted).
    let one_bit = |v: &Value, zero: bool| -> Option<i64> {
        match v {
            Value::Const { bits, .. } if zero && *bits == 0 => Some(0),
            Value::Const { bits, .. } if !zero && (*bits as u64).count_ones() == 1 => Some(*bits),
            _ => None,
        }
    };
    let (k_const_bits, inverted) = if let (Some(k), Some(_)) = (one_bit(&when_set, false), one_bit(&when_clear, true)) {
        (k, false)
    } else if let (Some(k), Some(_)) = (one_bit(&when_clear, false), one_bit(&when_set, true)) {
        (k, true)
    } else {
        return None;
    };

    let from_bit = (mask_bits as u64).trailing_zeros() as i64;
    let to_bit = (k_const_bits as u64).trailing_zeros() as i64;
    let tm = m_ty;
    let tp = p_ty;
    let wide = if tm.bits() >= tp.bits() { tm } else { tp };
    let at = first_non_phi(f, j);

    let mut v: Value = Value::Instr(*m_id);
    if inverted {
        let xor_id = f.insert_before(at, Instr {
            op: Op::Bin(BinOp::Xor), ty: tm,
            ops: vec![v, Value::Const { ty: tm, bits: mask_bits }],
            pos: p_pos.clone(), block: None,
        });
        v = Value::Instr(xor_id);
    }
    if wide != tm {
        let cast_id = f.insert_before(at, Instr {
            op: Op::Cast(CastKind::Zext), ty: wide,
            ops: vec![v], pos: p_pos.clone(), block: None,
        });
        v = Value::Instr(cast_id);
    }
    if to_bit > from_bit {
        let shl_id = f.insert_before(at, Instr {
            op: Op::Bin(BinOp::Shl), ty: wide,
            ops: vec![v, Value::Const { ty: wide, bits: to_bit - from_bit }],
            pos: p_pos.clone(), block: None,
        });
        v = Value::Instr(shl_id);
    } else if to_bit < from_bit {
        let lshr_id = f.insert_before(at, Instr {
            op: Op::Bin(BinOp::Lshr), ty: wide,
            ops: vec![v, Value::Const { ty: wide, bits: from_bit - to_bit }],
            pos: p_pos.clone(), block: None,
        });
        v = Value::Instr(lshr_id);
    }
    if wide != tp {
        let trunc_id = f.insert_before(at, Instr {
            op: Op::Cast(CastKind::Trunc), ty: tp,
            ops: vec![v], pos: p_pos.clone(), block: None,
        });
        v = Value::Instr(trunc_id);
    }
    Some(v)
}

fn first_non_phi(f: &Function, b: BlockId) -> InstrId {
    for iid in &f.blocks[b.0].instrs {
        if !matches!(&f.nodes[iid.0].op, Op::Phi { .. }) {
            return *iid;
        }
    }
    panic!("{:?} has no terminator", b);
}
