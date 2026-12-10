//! Simplify — direct port of `dampf.mir.Simplify`.
//!
//! Constant folding and algebraic identities, canonical forms (C1, C2, C3, C9, C10 — see the
//! Java comment), branch/switch folding, block merging, jump threading. Runs first in every
//! optimizer round.
//!
//! The pass works on one function in isolation. The replacement map it builds is applied in
//! one shot via [`crate::cfg::replace_uses`] at the end of the pass; the trivial-phi cleanup
//! runs to fixed point because replacing a phi's operand can make a dependent phi trivial too.

use crate::cfg;
use crate::interpret;
use crate::mir::*;
use dampf_rs::source::SourcePos;
use std::collections::HashMap;

/// Returns whether anything changed.
pub fn run(f: &mut Function) -> bool {
    let mut replaced: HashMap<InstrId, Value> = HashMap::new();
    let mut changed = false;
    for bi in 0..f.blocks.len() {
        let bid = BlockId(bi);
        let snapshot: Vec<InstrId> = f.blocks[bid.0].instrs.clone();
        for iid in snapshot {
            resolve(f, iid, &replaced);
            if let Some(r) = simplify_one(f, iid) {
                replaced.insert(iid, r);
            }
        }
        if fold_terminator(f, bid) {
            changed = true;
        }
        if narrow_switch(f, bid) {
            changed = true;
        }
    }
    cfg::replace_uses(f, &replaced);
    if cfg::remove_unreachable(f) {
        changed = true;
    }
    // Trivial-phi cleanup to fixed point.
    loop {
        let mut trivial: HashMap<InstrId, Value> = HashMap::new();
        for bi in 0..f.blocks.len() {
            for iid in f.blocks[bi].instrs.clone() {
                if matches!(f.nodes[iid.0].op, Op::Phi { .. }) {
                    if let Some(v) = same_operand(f, iid) {
                        trivial.insert(iid, v);
                    }
                }
            }
        }
        if trivial.is_empty() { break; }
        cfg::replace_uses(f, &trivial);
        for iid in trivial.keys() {
            f.remove_from_block(*iid);
        }
        changed = true;
    }
    if merge_blocks(f) { changed = true; }
    if thread_jumps(f) { changed = true; }
    if thread_constants(f) { changed = true; }
    changed || !replaced.is_empty()
}

// ---------------------------------------------------------- per-instruction dispatch

fn simplify_one(f: &mut Function, iid: InstrId) -> Option<Value> {
    match &f.nodes[iid.0].op {
        Op::Bin(_) => bin(f, iid),
        Op::Cmp(_) => cmp_rule(f, iid),
        Op::PtrAdd => ptr_add(f, iid),
        _ => None,
    }
}

fn resolve(f: &mut Function, iid: InstrId, replaced: &HashMap<InstrId, Value>) {
    let n = f.nodes[iid.0].ops.len();
    for k in 0..n {
        let mut cur = f.nodes[iid.0].ops[k].clone();
        while let Value::Instr(d) = &cur {
            match replaced.get(d) {
                Some(next) => cur = next.clone(),
                None => break,
            }
        }
        if !Value::same(&cur, &f.nodes[iid.0].ops[k]) {
            f.nodes[iid.0].ops[k] = cur;
        }
    }
}

// ---------------------------------------------------------- bin

fn bin(f: &mut Function, iid: InstrId) -> Option<Value> {
    let (op, ty, pos) = match &f.nodes[iid.0] {
        Instr { op: Op::Bin(b), ty, pos, .. } => (*b, *ty, pos.clone()),
        _ => return None,
    };
    let x = f.nodes[iid.0].ops[0].clone();
    let y = f.nodes[iid.0].ops[1].clone();

    // Constant fold.
    if let (Value::Const { bits: kx, .. }, Value::Const { bits: ky, .. }) = (&x, &y) {
        if is_div_or_rem(op) && *ky == 0 {
            return None; // C says undefined; leave as is.
        }
        return Some(Value::Const { ty, bits: interpret::bin(op, ty, *kx, *ky) });
    }

    let ones = ty.wrap(-1);
    if let Value::Const { bits: c, .. } = &y {
        let c = *c;
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Or | BinOp::Xor
            | BinOp::Shl | BinOp::Lshr | BinOp::Ashr => {
                if c == 0 { return Some(x); }
            }
            BinOp::And => {
                if c == 0 { return Some(y.clone()); }
                if c == ones { return Some(x); }
            }
            BinOp::Mul | BinOp::Udiv | BinOp::Sdiv => {
                if c == 1 { return Some(x); }
                if c == 0 && op == BinOp::Mul { return Some(y.clone()); }
            }
            _ => {}
        }
    }

    // C10: (x >> k) << k and (x >> k) * 2^k keep bits ≥ k of x (i.e. `x & -2^k`).
    if op == BinOp::Shl || op == BinOp::Mul {
        if let Value::Const { bits: k, .. } = &y {
            if let Value::Instr(r_iid) = &x {
                if let Op::Bin(r_op) = &f.nodes[r_iid.0].op {
                    if *r_op == BinOp::Lshr || *r_op == BinOp::Ashr {
                        if let Value::Const { bits: rk, .. } = &f.nodes[r_iid.0].ops[1] {
                            let shift: i32 = if op == BinOp::Shl {
                                *k as i32
                            } else if (*k as u64).count_ones() == 1 {
                                (*k as u64).trailing_zeros() as i32
                            } else {
                                -1
                            };
                            if shift == *rk as i32 && shift > 0 && (shift as u32) < ty.bits() {
                                let mask = ty.wrap(-(1i64 << shift));
                                let r_x = f.nodes[r_iid.0].ops[0].clone();
                                let new_id = f.insert_before(iid, Instr {
                                    op: Op::Bin(BinOp::And), ty,
                                    ops: vec![r_x, Value::Const { ty, bits: mask }],
                                    pos: pos.clone(), block: None,
                                });
                                return Some(Value::Instr(new_id));
                            }
                        }
                    }
                }
            }
        }
    }

    // C10: (x & m) | (x & ~m) etc. == x
    if matches!(op, BinOp::Add | BinOp::Or | BinOp::Xor) {
        if let (Value::Instr(xm), Value::Instr(yn)) = (&x, &y) {
            let xnode = &f.nodes[xm.0];
            let ynode = &f.nodes[yn.0];
            if matches!(xnode.op, Op::Bin(BinOp::And))
                && matches!(ynode.op, Op::Bin(BinOp::And))
                && Value::same(&xnode.ops[0], &ynode.ops[0])
            {
                if let (Value::Const { bits: mk, .. }, Value::Const { bits: nk, .. })
                    = (&xnode.ops[1], &ynode.ops[1])
                {
                    if (*mk & *nk) == 0 && ty.wrap(*mk | *nk) == ones {
                        return Some(xnode.ops[0].clone());
                    }
                }
            }
        }
    }

    // C1: x - c is x + (-c).
    if op == BinOp::Sub {
        if let Value::Const { bits: k, .. } = &y {
            let neg = ty.wrap(-(*k));
            let new_id = f.insert_before(iid, Instr {
                op: Op::Bin(BinOp::Add), ty,
                ops: vec![x, Value::Const { ty, bits: neg }],
                pos, block: None,
            });
            return Some(Value::Instr(new_id));
        }
    }

    // 0 on the left: absorb or disappear.
    if let Value::Const { bits: 0, .. } = &x {
        match op {
            BinOp::Add | BinOp::Or | BinOp::Xor => return Some(y),
            BinOp::And | BinOp::Mul | BinOp::Shl | BinOp::Lshr | BinOp::Ashr =>
                return Some(x),
            _ => {}
        }
    }

    // x op x (not for undef): sub/xor → 0; and/or → x.
    if Value::same(&x, &y) && !matches!(x, Value::Undef(_)) {
        match op {
            BinOp::Sub | BinOp::Xor => return Some(Value::Const { ty, bits: 0 }),
            BinOp::And | BinOp::Or => return Some(x),
            _ => {}
        }
    }

    // C2: a commutative op has the constant on the right.
    if matches!(x, Value::Const { .. }) && commutative(op) {
        let new_id = f.insert_before(iid, Instr {
            op: Op::Bin(op), ty,
            ops: vec![y, x], pos, block: None,
        });
        return Some(Value::Instr(new_id));
    }
    None
}

fn commutative(op: BinOp) -> bool {
    matches!(op, BinOp::Add | BinOp::Mul | BinOp::And | BinOp::Or | BinOp::Xor)
}

fn is_div_or_rem(op: BinOp) -> bool {
    matches!(op, BinOp::Udiv | BinOp::Sdiv | BinOp::Urem | BinOp::Srem)
}

// ---------------------------------------------------------- ptradd

/// `ptradd p, 0` is `p`; `ptradd (ptradd @g, a), b` with `b` a variable becomes
/// `ptradd @g, a + b` (C9); same with constants folded together.
fn ptr_add(f: &mut Function, iid: InstrId) -> Option<Value> {
    let p0 = f.nodes[iid.0].ops[0].clone();
    let p1 = f.nodes[iid.0].ops[1].clone();
    let pos = f.nodes[iid.0].pos.clone();
    if let Value::Const { bits: 0, .. } = &p1 {
        return Some(p0);
    }
    // Case: outer offset is a variable, inner is a ptradd with a known base.
    let p1_is_const = matches!(p1, Value::Const { .. });
    if !p1_is_const {
        if let Value::Instr(inner_iid) = &p0 {
            if let Op::PtrAdd = &f.nodes[inner_iid.0].op {
                let inner_base = f.nodes[inner_iid.0].ops[0].clone();
                let inner_off = f.nodes[inner_iid.0].ops[1].clone();
                let inner_is_fixed_base = matches!(inner_base, Value::GlobalAddr(_) | Value::SlotAddr(_));
                if inner_is_fixed_base && inner_off.ty(f) == p1.ty(f) {
                    let sum_id = f.insert_before(iid, Instr {
                        op: Op::Bin(BinOp::Add), ty: inner_off.ty(f),
                        ops: vec![inner_off, p1], pos: pos.clone(), block: None,
                    });
                    let new_id = f.insert_before(iid, Instr {
                        op: Op::PtrAdd, ty: MType::Ptr,
                        ops: vec![inner_base, Value::Instr(sum_id)], pos, block: None,
                    });
                    return Some(Value::Instr(new_id));
                }
            }
        }
    }
    // Case: both offsets are constants in the same type: fold.
    if let (Value::Const { ty: kt, bits: k_bits }, Value::Instr(inner_iid)) = (&p1, &p0) {
        if let Op::PtrAdd = &f.nodes[inner_iid.0].op {
            let inner_base = f.nodes[inner_iid.0].ops[0].clone();
            let inner_off = f.nodes[inner_iid.0].ops[1].clone();
            if let Value::Const { ty: jt, bits: j_bits } = &inner_off {
                if kt == jt {
                    let sum = kt.signed(*k_bits) + jt.signed(*j_bits);
                    if *kt == MType::I32 || (-0x8000..0x8000).contains(&sum) {
                        let new_id = f.insert_before(iid, Instr {
                            op: Op::PtrAdd, ty: MType::Ptr,
                            ops: vec![inner_base, Value::Const { ty: *kt, bits: *k_bits + *j_bits }],
                            pos, block: None,
                        });
                        return Some(Value::Instr(new_id));
                    }
                }
            }
        }
    }
    None
}

// ---------------------------------------------------------- cmp

fn cmp_rule(f: &mut Function, iid: InstrId) -> Option<Value> {
    let pred = match &f.nodes[iid.0].op {
        Op::Cmp(p) => *p,
        _ => return None,
    };
    let x = f.nodes[iid.0].ops[0].clone();
    let y = f.nodes[iid.0].ops[1].clone();

    if let (Value::Const { bits: kx, .. }, Value::Const { bits: ky, .. }) = (&x, &y) {
        return Some(truth(interpret::cmp(pred, x.ty(f), *kx, *ky)));
    }
    if Value::same(&x, &y) && !matches!(x, Value::Undef(_)) {
        return Some(truth(matches!(pred, Pred::Eq | Pred::Ule | Pred::Uge | Pred::Sle | Pred::Sge)));
    }
    if let Value::Const { bits: 0, .. } = &y {
        if pred == Pred::Ult { return Some(truth(false)); }
        if pred == Pred::Uge { return Some(truth(true)); }
    }
    if x.ty(f) == MType::Ptr {
        if let Some(v) = offsets(f, iid) {
            return Some(v);
        }
    }
    canonical(f, iid)
}

fn truth(b: bool) -> Value {
    Value::Const { ty: MType::I1, bits: if b { 1 } else { 0 } }
}

fn swap_pred(p: Pred) -> Pred {
    match p {
        Pred::Ult => Pred::Ugt, Pred::Ugt => Pred::Ult,
        Pred::Ule => Pred::Uge, Pred::Uge => Pred::Ule,
        Pred::Slt => Pred::Sgt, Pred::Sgt => Pred::Slt,
        Pred::Sle => Pred::Sge, Pred::Sge => Pred::Sle,
        p => p,
    }
}

fn canonical(f: &mut Function, iid: InstrId) -> Option<Value> {
    let (mut pred, pos) = match &f.nodes[iid.0] {
        Instr { op: Op::Cmp(p), pos, .. } => (*p, pos.clone()),
        _ => return None,
    };
    let orig_x = f.nodes[iid.0].ops[0].clone();
    let orig_y = f.nodes[iid.0].ops[1].clone();
    let (mut x, mut y) = (orig_x.clone(), orig_y.clone());
    if matches!(x, Value::Const { .. }) && !matches!(y, Value::Const { .. }) {
        std::mem::swap(&mut x, &mut y);
        pred = swap_pred(pred);
    }
    let (y_ty, y_bits) = match &y {
        Value::Const { ty, bits } => (*ty, *bits),
        _ => {
            if Value::same(&x, &orig_x) {
                return None;
            }
            // operands swapped but y is still not a constant → just emit the swapped cmp
            let new_id = f.insert_before(iid, Instr {
                op: Op::Cmp(pred), ty: MType::I1,
                ops: vec![x, y], pos, block: None,
            });
            return Some(Value::Instr(new_id));
        }
    };
    if x.ty(f) == MType::Ptr {
        if Value::same(&x, &orig_x) { return None; }
        let new_id = f.insert_before(iid, Instr {
            op: Op::Cmp(pred), ty: MType::I1,
            ops: vec![x, y], pos, block: None,
        });
        return Some(Value::Instr(new_id));
    }

    let t = x.ty(f);
    let signed = matches!(pred, Pred::Slt | Pred::Sle | Pred::Sgt | Pred::Sge);
    let mut v = if signed { t.signed(y_bits) } else { t.wrap(y_bits) };
    let bits = t.bits();
    let max: i64 = if signed { (1i64 << (bits - 1)) - 1 } else { (1i64 << bits) - 1 };
    let least: i64 = if signed { -(1i64 << (bits - 1)) } else { 0 };

    match pred {
        Pred::Sgt | Pred::Ugt => {
            if v == max { return Some(truth(false)); }
            pred = if pred == Pred::Sgt { Pred::Sge } else { Pred::Uge };
            v += 1;
        }
        Pred::Sle | Pred::Ule => {
            if v == max { return Some(truth(true)); }
            pred = if pred == Pred::Sle { Pred::Slt } else { Pred::Ult };
            v += 1;
        }
        _ => {}
    }
    match pred {
        Pred::Sge | Pred::Uge => {
            if v == least { return Some(truth(true)); }
            if v == least + 1 {
                pred = Pred::Ne;
                v = least;
            }
        }
        Pred::Slt | Pred::Ult => {
            if v == least { return Some(truth(false)); }
            if v == least + 1 {
                pred = Pred::Eq;
                v = least;
            }
        }
        _ => {}
    }

    let nk = Value::Const { ty: t, bits: t.wrap(v) };
    let same_as_orig = Value::same(&x, &orig_x)
        && pred == match &f.nodes[iid.0].op { Op::Cmp(p) => *p, _ => unreachable!() }
        && match &nk {
            Value::Const { bits: nb, .. } => *nb == y_bits,
            _ => false,
        };
    if same_as_orig { return None; }
    let _ = y_ty;
    let new_id = f.insert_before(iid, Instr {
        op: Op::Cmp(pred), ty: MType::I1,
        ops: vec![x, nk], pos, block: None,
    });
    Some(Value::Instr(new_id))
}

/// C6: two pointers in the same global or frame slot compare as their 16-bit offsets, unsigned.
fn offsets(f: &mut Function, iid: InstrId) -> Option<Value> {
    let pred = match &f.nodes[iid.0].op { Op::Cmp(p) => *p, _ => return None };
    if matches!(pred, Pred::Slt | Pred::Sle | Pred::Sgt | Pred::Sge) { return None; }
    let pos = f.nodes[iid.0].pos.clone();
    let x = f.nodes[iid.0].ops[0].clone();
    let y = f.nodes[iid.0].ops[1].clone();
    let mut a: Vec<Value> = Vec::new();
    let mut b: Vec<Value> = Vec::new();
    let ba = base(f, x, &mut a)?;
    let bb = base(f, y, &mut b)?;
    if !Value::same(&ba, &bb) { return None; }
    if !matches!(ba, Value::GlobalAddr(_) | Value::SlotAddr(_)) { return None; }
    let a_sum = sum(f, &a, iid);
    let b_sum = sum(f, &b, iid);
    let new_id = f.insert_before(iid, Instr {
        op: Op::Cmp(pred), ty: MType::I1,
        ops: vec![a_sum, b_sum], pos, block: None,
    });
    Some(Value::Instr(new_id))
}

fn base(f: &Function, mut v: Value, offsets: &mut Vec<Value>) -> Option<Value> {
    loop {
        if let Value::Instr(iid) = &v {
            if let Op::PtrAdd = &f.nodes[iid.0].op {
                let o = f.nodes[iid.0].ops[1].clone();
                if o.ty(f) != MType::I16 { return None; }
                offsets.push(o);
                v = f.nodes[iid.0].ops[0].clone();
                continue;
            }
        }
        break;
    }
    Some(v)
}

fn sum(f: &mut Function, offsets: &[Value], at: InstrId) -> Value {
    let pos = f.nodes[at.0].pos.clone();
    let mut k: i64 = 0;
    let mut s: Option<Value> = None;
    for v in offsets {
        if let Value::Const { bits, .. } = v {
            k += *bits;
        } else {
            s = Some(match s {
                None => v.clone(),
                Some(prev) => {
                    let id = f.insert_before(at, Instr {
                        op: Op::Bin(BinOp::Add), ty: MType::I16,
                        ops: vec![prev, v.clone()], pos: pos.clone(), block: None,
                    });
                    Value::Instr(id)
                }
            });
        }
    }
    let kc = Value::Const { ty: MType::I16, bits: MType::I16.wrap(k) };
    match s {
        None => kc,
        Some(prev) if MType::I16.wrap(k) == 0 => prev,
        Some(prev) => {
            let id = f.insert_before(at, Instr {
                op: Op::Bin(BinOp::Add), ty: MType::I16,
                ops: vec![prev, kc], pos, block: None,
            });
            Value::Instr(id)
        }
    }
}

// ---------------------------------------------------------- terminator folding

fn fold_terminator(f: &mut Function, bid: BlockId) -> bool {
    let Some(tid) = f.terminator(bid) else { return false };
    match f.nodes[tid.0].op.clone() {
        Op::Branch { if_true, if_false, .. } => {
            if if_true == if_false {
                cfg::jump_to(f, bid, if_true);
                return true;
            }
            if let Value::Const { bits, .. } = &f.nodes[tid.0].ops[0] {
                let target = if *bits != 0 { if_true } else { if_false };
                cfg::jump_to(f, bid, target);
                return true;
            }
            false
        }
        Op::Switch { cases, targets, otherwise } => {
            let op0 = f.nodes[tid.0].ops[0].clone();
            if let Value::Const { ty, bits } = &op0 {
                let mut target = otherwise;
                // Wrap both sides: Java stores Const bits already wrapped to the type, so its
                // compare `type.wrap(case) == const.bits` is wrapped-vs-wrapped. Rust stores
                // literals unwrapped, so the value could be a signed i64 — wrap it too.
                let b = ty.wrap(*bits);
                for (k, c) in cases.iter().enumerate() {
                    if ty.wrap(*c) == b {
                        target = targets[k];
                        break;
                    }
                }
                cfg::jump_to(f, bid, target);
                return true;
            }
            false
        }
        _ => false,
    }
}

// ---------------------------------------------------------- switch narrowing

fn narrow_switch(f: &mut Function, bid: BlockId) -> bool {
    let Some(tid) = f.terminator(bid) else { return false };
    let (cases, cast_kind, from_ty, operand_src) = match &f.nodes[tid.0].op {
        Op::Switch { cases, .. } => {
            let op0 = &f.nodes[tid.0].ops[0];
            if op0.ty(f) != MType::I32 { return false; }
            let Value::Instr(c_iid) = op0 else { return false };
            let (ck, from) = match &f.nodes[c_iid.0].op {
                Op::Cast(k) if matches!(k, CastKind::Zext | CastKind::Sext) => {
                    let from = f.nodes[c_iid.0].ops[0].ty(f);
                    (*k, from)
                }
                _ => return false,
            };
            if !matches!(from, MType::I8 | MType::I16) { return false; }
            (cases.clone(), ck, from, f.nodes[c_iid.0].ops[0].clone())
        }
        _ => return false,
    };
    let from_bits = from_ty.bits();
    let lo: i64 = if cast_kind == CastKind::Zext { 0 } else { -(1i64 << (from_bits - 1)) };
    let hi: i64 = if cast_kind == CastKind::Zext {
        (1i64 << from_bits) - 1
    } else {
        (1i64 << (from_bits - 1)) - 1
    };
    for k in &cases {
        let v = MType::I32.signed(MType::I32.wrap(*k));
        if v < lo || v > hi { return false; }
    }
    // Swap the switch operand for `operand_src` directly if from == I16, or a Trunc to I16.
    let new_operand = if from_ty == MType::I16 {
        operand_src
    } else {
        let pos = f.nodes[tid.0].pos.clone();
        let id = f.insert_before(tid, Instr {
            op: Op::Cast(cast_kind), ty: MType::I16,
            ops: vec![operand_src], pos, block: None,
        });
        Value::Instr(id)
    };
    f.nodes[tid.0].ops[0] = new_operand;
    true
}

// ---------------------------------------------------------- phi triviality

fn same_operand(f: &Function, phi_iid: InstrId) -> Option<Value> {
    let (from, ops) = match &f.nodes[phi_iid.0] {
        Instr { op: Op::Phi { from }, ops, .. } => (from.clone(), ops.clone()),
        _ => return None,
    };
    let _ = from;
    let mut same: Option<Value> = None;
    for v in ops {
        if let Value::Instr(iid) = &v { if *iid == phi_iid { continue; } }
        if let Some(s) = &same {
            if Value::same(s, &v) { continue; }
            return None;
        }
        same = Some(v);
    }
    same
}

// ---------------------------------------------------------- merge single-pred successors

fn merge_blocks(f: &mut Function) -> bool {
    let mut changed = false;
    let mut bi = 0;
    while bi < f.blocks.len() {
        let b = BlockId(bi);
        loop {
            // Current terminator of `b` must be a Jump whose target has exactly one pred (b),
            // and the target is not the entry nor `b` itself.
            let Some(tid) = f.terminator(b) else { break };
            let Op::Jump { target } = &f.nodes[tid.0].op.clone() else { break };
            let target = *target;
            if target == b || target == f.entry() { break; }
            if f.blocks[target.0].preds.len() != 1 { break; }

            // Dissolve phis in target: each has a single operand (from b).
            let phis: Vec<InstrId> = f.blocks[target.0].instrs.iter()
                .take_while(|i| matches!(f.nodes[i.0].op, Op::Phi { .. }))
                .copied().collect();
            let mut map: HashMap<InstrId, Value> = HashMap::new();
            for phi_id in &phis {
                let op0 = f.nodes[phi_id.0].ops[0].clone();
                map.insert(*phi_id, op0);
                f.remove_from_block(*phi_id);
            }
            cfg::replace_uses(f, &map);

            // Drop the Jump terminator from b.
            let old_jump = f.blocks[b.0].instrs.pop().unwrap();
            f.nodes[old_jump.0].block = None;
            // Move target's instrs into b, updating block pointers.
            let target_instrs = std::mem::take(&mut f.blocks[target.0].instrs);
            for iid in target_instrs {
                f.nodes[iid.0].block = Some(b);
                f.blocks[b.0].instrs.push(iid);
            }
            // Update preds of successors (replace `target` by `b`), and replace in any phi
            // operand lists in those successors.
            let succs_of_b: Vec<BlockId> = {
                let last = *f.blocks[b.0].instrs.last().unwrap();
                f.successors_of(last)
            };
            for succ in succs_of_b {
                for p in &mut f.blocks[succ.0].preds {
                    if *p == target { *p = b; }
                }
                for iid in f.blocks[succ.0].instrs.clone() {
                    if let Op::Phi { from } = &mut f.nodes[iid.0].op {
                        for q in from.iter_mut() {
                            if *q == target { *q = b; }
                        }
                    }
                }
            }
            // Mark target as dead by clearing its instrs and then compacting via
            // remove_unreachable (it has no preds after this).
            f.blocks[target.0].preds.clear();
            changed = true;
        }
        bi += 1;
    }
    if changed {
        cfg::remove_unreachable(f);
    }
    changed
}

// ---------------------------------------------------------- thread single-jump blocks

fn thread_jumps(f: &mut Function) -> bool {
    let mut changed = false;
    let ids: Vec<BlockId> = (0..f.blocks.len()).map(BlockId).collect();
    for e in ids {
        if e == f.entry() { continue; }
        let instrs = &f.blocks[e.0].instrs;
        if instrs.len() != 1 { continue; }
        let tid = instrs[0];
        let Op::Jump { target } = &f.nodes[tid.0].op.clone() else { continue };
        let t = *target;
        if t == e { continue; }
        let t_has_phis = f.blocks[t.0].instrs.first()
            .map(|i| matches!(f.nodes[i.0].op, Op::Phi { .. })).unwrap_or(false);
        let preds: Vec<BlockId> = f.blocks[e.0].preds.clone();
        for p in preds {
            if p == e { continue; }
            if t_has_phis && f.blocks[t.0].preds.contains(&p) { continue; }
            let edges = cfg::retarget(f, p, e, t);
            if edges == 0 { continue; }
            // For every phi in t, add `edges` operands using the value previously supplied for `e`.
            let phis: Vec<InstrId> = f.blocks[t.0].instrs.iter()
                .take_while(|i| matches!(f.nodes[i.0].op, Op::Phi { .. }))
                .copied().collect();
            for phi_id in phis {
                let value_for_e = {
                    if let Op::Phi { from } = &f.nodes[phi_id.0].op {
                        let k = from.iter().position(|b| *b == e).expect("e not in phi");
                        f.nodes[phi_id.0].ops[k].clone()
                    } else { unreachable!() }
                };
                for _ in 0..edges {
                    if let Op::Phi { from } = &mut f.nodes[phi_id.0].op {
                        from.push(p);
                    }
                    f.nodes[phi_id.0].ops.push(value_for_e.clone());
                }
            }
            changed = true;
        }
    }
    if changed {
        cfg::remove_unreachable(f);
    }
    changed
}

// ---------------------------------------------------------- thread constant-feed phi-decides branches

/// A block that only decides a branch from a phi (`phi; cmp ne %phi, 0; br`) is skipped by a
/// predecessor that feeds the phi a constant — that pred already knows the branch target.
fn thread_constants(f: &mut Function) -> bool {
    let mut changed = false;
    let ids: Vec<BlockId> = (0..f.blocks.len()).map(BlockId).collect();
    for b in ids {
        if b == f.entry() { continue; }
        if b.0 >= f.blocks.len() { continue; }
        let Some(tid) = f.terminator(b) else { continue };
        let Op::Branch { if_true, if_false, .. } = &f.nodes[tid.0].op.clone() else { continue };
        let (if_true, if_false) = (*if_true, *if_false);

        let (phi_id, cmp_id): (InstrId, Option<InstrId>) = match &f.nodes[tid.0].ops[0] {
            Value::Instr(cond_iid) => {
                if let Op::Phi { .. } = &f.nodes[cond_iid.0].op {
                    if f.nodes[cond_iid.0].block != Some(b) { continue; }
                    (*cond_iid, None)
                } else if let Op::Cmp(_) = &f.nodes[cond_iid.0].op {
                    if f.nodes[cond_iid.0].block != Some(b) { continue; }
                    let left = &f.nodes[cond_iid.0].ops[0];
                    let right = &f.nodes[cond_iid.0].ops[1];
                    let (Value::Instr(phi_iid), Value::Const { .. }) = (left, right) else { continue };
                    if !matches!(f.nodes[phi_iid.0].op, Op::Phi { .. }) { continue; }
                    if f.nodes[phi_iid.0].block != Some(b) { continue; }
                    (*phi_iid, Some(*cond_iid))
                } else { continue; }
            }
            _ => continue,
        };
        if !only_decides(f, b, cmp_id) { continue; }

        // For each phi slot k whose predecessor pred brings a constant and a single edge to b,
        // retarget pred's edges past b.
        let from_pairs: Vec<(BlockId, Value)> = {
            if let Op::Phi { from } = &f.nodes[phi_id.0].op {
                from.iter().zip(f.nodes[phi_id.0].ops.iter()).map(|(p, v)| (*p, v.clone())).collect()
            } else { Vec::new() }
        };
        let preds_snapshot = f.blocks[b.0].preds.clone();
        let mut done = false;
        for (k, (pred, val)) in from_pairs.iter().enumerate() {
            if !matches!(val, Value::Const { .. }) { continue; }
            if *pred == b { continue; }
            if preds_snapshot.iter().filter(|p| **p == *pred).count() != 1 { continue; }
            let const_bits = match val { Value::Const { bits, .. } => *bits, _ => unreachable!() };
            let phi_ty = f.nodes[phi_id.0].ty;
            let taken = match cmp_id {
                None => const_bits != 0,
                Some(cid) => {
                    let (c_pred, c_rhs) = match (&f.nodes[cid.0].op, &f.nodes[cid.0].ops[1]) {
                        (Op::Cmp(p), Value::Const { bits, .. }) => (*p, *bits),
                        _ => continue,
                    };
                    interpret::cmp(c_pred, phi_ty, const_bits, c_rhs)
                }
            };
            let target = if taken { if_true } else { if_false };
            if target == b { continue; }
            // If the target has phis and already includes `pred`, skip — the retargeting would
            // need a per-edge phi operand we can't synthesize.
            if f.blocks[target.0].preds.contains(pred) {
                let has_phi = f.blocks[target.0].instrs.first()
                    .map(|i| matches!(f.nodes[i.0].op, Op::Phi { .. })).unwrap_or(false);
                if has_phi { continue; }
            }
            // Incoming values for target's phis along the new pred->target edge.
            let incoming: Vec<Value> = {
                let phi_ids: Vec<InstrId> = f.blocks[target.0].instrs.iter()
                    .take_while(|i| matches!(f.nodes[i.0].op, Op::Phi { .. })).copied().collect();
                let mut v: Vec<Value> = Vec::new();
                for tp in phi_ids {
                    let k_in_target = if let Op::Phi { from } = &f.nodes[tp.0].op {
                        from.iter().position(|q| *q == b)
                    } else { None };
                    let from_b = match k_in_target {
                        Some(k) => f.nodes[tp.0].ops[k].clone(),
                        None => Value::Undef(f.nodes[tp.0].ty),
                    };
                    let resolved = match &from_b {
                        Value::Instr(bp_iid) if matches!(f.nodes[bp_iid.0].op, Op::Phi { .. })
                            && f.nodes[bp_iid.0].block == Some(b) => {
                            if let Op::Phi { from } = &f.nodes[bp_iid.0].op {
                                let kp = from.iter().position(|q| *q == *pred).expect("pred not in bp");
                                f.nodes[bp_iid.0].ops[kp].clone()
                            } else { unreachable!() }
                        }
                        _ => from_b,
                    };
                    v.push(resolved);
                }
                v
            };
            if cfg::retarget(f, *pred, b, target) != 1 { continue; }
            // Append the incoming operands to target's phis.
            let tphis: Vec<InstrId> = f.blocks[target.0].instrs.iter()
                .take_while(|i| matches!(f.nodes[i.0].op, Op::Phi { .. })).copied().collect();
            for (n, tp) in tphis.iter().enumerate() {
                if let Op::Phi { from } = &mut f.nodes[tp.0].op {
                    from.push(*pred);
                }
                f.nodes[tp.0].ops.push(incoming[n].clone());
            }
            // Drop pred from b's phis.
            let b_phis: Vec<InstrId> = f.blocks[b.0].instrs.iter()
                .take_while(|i| matches!(f.nodes[i.0].op, Op::Phi { .. })).copied().collect();
            for bp in b_phis {
                let drop: Vec<usize> = if let Op::Phi { from } = &f.nodes[bp.0].op {
                    from.iter().enumerate().filter_map(|(j, q)| if *q == *pred { Some(j) } else { None }).collect()
                } else { Vec::new() };
                for j in drop.into_iter().rev() {
                    if let Op::Phi { from } = &mut f.nodes[bp.0].op { from.remove(j); }
                    f.nodes[bp.0].ops.remove(j);
                }
            }
            changed = true;
            done = true;
            let _ = k;
            break; // phi's operands changed: look again next round
        }
        let _ = done;
    }
    if changed { cfg::remove_unreachable(f); }
    changed
}

/// `b` holds only phis, the cmp (if any) and its branch; its values are used only in `b`.
fn only_decides(f: &Function, b: BlockId, cmp: Option<InstrId>) -> bool {
    for iid in &f.blocks[b.0].instrs {
        let node = &f.nodes[iid.0];
        if !matches!(node.op, Op::Phi { .. }) && Some(*iid) != cmp && !node.op.is_terminator() {
            return false;
        }
    }
    for other in &f.blocks {
        for iid in &other.instrs {
            let node = &f.nodes[iid.0];
            for (k, v) in node.ops.iter().enumerate() {
                if let Value::Instr(d) = v {
                    if f.nodes[d.0].block == Some(b) && node.block != Some(b) {
                        // A target's phi may read b's phi along b's edge: that's the case
                        // we handle.
                        let is_target_phi_reading_b_phi = match &node.op {
                            Op::Phi { from } => {
                                from.get(k).copied() == Some(b)
                                    && matches!(f.nodes[d.0].op, Op::Phi { .. })
                            }
                            _ => false,
                        };
                        if !is_target_phi_reading_b_phi {
                            return false;
                        }
                    }
                }
            }
        }
    }
    true
}

/// Re-export so `SourcePos` doesn't need an explicit `use` at each test site.
fn _pos_usage(_p: &SourcePos) {}
