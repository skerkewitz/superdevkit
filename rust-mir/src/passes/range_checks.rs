//! RangeChecks — direct port of `dampf.mir.RangeChecks`.
//!
//! Merges chains of equality / inequality branches that test one value against neighbouring
//! constants into one range check: `x == 2 || x == 3` is `(x - 2) <u 2`, or, where the values
//! are an aligned block of a power of two, `(x & ~1) == 2`. In MIR the `||` is control flow
//! between two branches on the same value; the merger replaces the first branch's compare
//! with the range check and makes the second block unreachable.

use crate::cfg;
use crate::mir::*;

/// Returns whether anything changed.
pub fn run(f: &mut Function) -> bool {
    let mut changed = false;
    let mut again = true;
    while again {
        again = false;
        let block_ids: Vec<BlockId> = (0..f.blocks.len()).map(BlockId).collect();
        for a in block_ids {
            if a.0 >= f.blocks.len() {
                continue;
            }
            if merge(f, a) {
                again = true;
                changed = true;
            }
        }
        if again {
            cfg::remove_unreachable(f);
        }
    }
    changed
}

#[derive(Clone)]
struct Test {
    x: Value,
    lo: i64,
    hi: i64,
    inside: bool,
}

fn merge(f: &mut Function, a: BlockId) -> bool {
    let Some(a_term_id) = f.terminator(a) else { return false };
    let (a_cond, a_if_true, a_if_false, a_pos) = match &f.nodes[a_term_id.0] {
        Instr { op: Op::Branch { if_true, if_false, .. }, ops, pos, .. } => {
            (ops[0].clone(), *if_true, *if_false, pos.clone())
        }
        _ => return false,
    };
    if a_if_true == a_if_false {
        return false;
    }
    let ta = match test_of(f, &a_cond) { Some(t) => t, None => return false };
    let in_block = if ta.inside { a_if_true } else { a_if_false };
    let b = if ta.inside { a_if_false } else { a_if_true };

    if b == a || f.blocks[b.0].preds.len() != 1 || f.blocks[b.0].instrs.len() != 2 {
        return false;
    }
    let c2_id = f.blocks[b.0].instrs[0];
    let br2_id = f.blocks[b.0].instrs[1];
    if !matches!(&f.nodes[c2_id.0].op, Op::Cmp(_)) {
        return false;
    }
    let (b_cond, b_if_true, b_if_false) = match &f.nodes[br2_id.0] {
        Instr { op: Op::Branch { if_true, if_false, .. }, ops, .. } => {
            (ops[0].clone(), *if_true, *if_false)
        }
        _ => return false,
    };
    match &b_cond {
        Value::Instr(id) if *id == c2_id => {}
        _ => return false,
    }
    if b_if_true == b_if_false {
        return false;
    }
    if used_elsewhere(f, c2_id, br2_id) {
        return false;
    }
    let tb = match test_of(f, &b_cond) { Some(t) => t, None => return false };
    if !Value::same(&tb.x, &ta.x) {
        return false;
    }
    let in2 = if tb.inside { b_if_true } else { b_if_false };
    let out = if tb.inside { b_if_false } else { b_if_true };
    if in2 != in_block || out == in_block || out == a || out == b {
        return false;
    }
    if ta.lo.max(tb.lo) > ta.hi.min(tb.hi) + 1 {
        return false;
    }
    let lo = ta.lo.min(tb.lo);
    let hi = ta.hi.max(tb.hi);
    let t = ta.x.ty(f);
    let count = hi - lo + 1;
    if count >= 1i64 << t.bits() {
        return false;
    }

    // Phis in `in` must get the same value from a and from b. Java uses reference identity
    // (`p.op(ai) != p.op(bi)`) here: for records like `Value.Const` a fresh instance is built
    // per lowering site, so two phi arms with the same literal are different objects and the
    // check fails. We mirror that: only Instr and Param are reused in Java (one object per
    // definition / parameter slot), so treat those as identity; everything else diverges.
    for iid in f.blocks[in_block.0].instrs.clone() {
        let node = &f.nodes[iid.0];
        let Op::Phi { from } = &node.op else { break };
        let ai = match from.iter().position(|bb| *bb == a) { Some(i) => i, None => return false };
        let bi = match from.iter().position(|bb| *bb == b) { Some(i) => i, None => return false };
        let same = match (&node.ops[ai], &node.ops[bi]) {
            (Value::Instr(x), Value::Instr(y)) => x == y,
            (Value::Param(x), Value::Param(y)) => x == y,
            _ => false,
        };
        if !same {
            return false;
        }
    }

    // Build the new check, inserted before a's terminator.
    let check_id: InstrId = if (count as u64).count_ones() == 1 && lo.rem_euclid(count) == 0 {
        let and_id = f.insert_before(a_term_id, Instr {
            op: Op::Bin(BinOp::And), ty: t,
            ops: vec![ta.x.clone(), Value::Const { ty: t, bits: t.wrap(!(count - 1)) }],
            pos: a_pos.clone(), block: None,
        });
        f.insert_before(a_term_id, Instr {
            op: Op::Cmp(Pred::Eq), ty: MType::I1,
            ops: vec![Value::Instr(and_id), Value::Const { ty: t, bits: lo }],
            pos: a_pos.clone(), block: None,
        })
    } else {
        let mut v = ta.x.clone();
        if lo != 0 {
            let sub_id = f.insert_before(a_term_id, Instr {
                op: Op::Bin(BinOp::Add), ty: t,
                ops: vec![v, Value::Const { ty: t, bits: t.wrap(-lo) }],
                pos: a_pos.clone(), block: None,
            });
            v = Value::Instr(sub_id);
        }
        f.insert_before(a_term_id, Instr {
            op: Op::Cmp(Pred::Ult), ty: MType::I1,
            ops: vec![v, Value::Const { ty: t, bits: count }],
            pos: a_pos.clone(), block: None,
        })
    };

    // Cut the a → b edge (drops the matching phi operand in b, which is harmless since b
    // will go via remove_unreachable).
    cfg::remove_edge(f, a, b);

    // In-place swap: build the new terminator, put it where the old one sat, clear the old.
    let new_term = Instr {
        op: Op::Branch { if_true: in_block, if_false: out, hint: BranchHint::None },
        ty: MType::Void,
        ops: vec![Value::Instr(check_id)],
        pos: a_pos,
        block: Some(a),
    };
    let new_id = InstrId(f.nodes.len());
    f.nodes.push(new_term);
    let n = f.blocks[a.0].instrs.len();
    f.blocks[a.0].instrs[n - 1] = new_id;
    f.nodes[a_term_id.0].block = None;

    // a's old successors were {in, b}; new are {in, out}. The `in` edge stays (no pred list
    // change; phi operands in `in` unchanged). The `out` edge is new: add a to out.preds and
    // give every phi in `out` a new operand copied from b's.
    //
    // (`a → b` is already gone via remove_edge above, so b.preds does not list a any more.)
    f.blocks[out.0].preds.push(a);
    let b_phi_sources: Vec<InstrId> = f.blocks[out.0].instrs.clone();
    for iid in b_phi_sources {
        let node = &f.nodes[iid.0];
        let Op::Phi { from } = &node.op else { break };
        // b was a pred of out before this call; find its index and copy that operand for a.
        let b_idx = from.iter().position(|bb| *bb == b)
            .expect("b was a pred of out and so has a phi operand");
        let v_from_b = node.ops[b_idx].clone();
        // Append a and its operand.
        if let Op::Phi { from } = &mut f.nodes[iid.0].op {
            from.push(a);
        }
        f.nodes[iid.0].ops.push(v_from_b);
    }
    true
}

fn test_of(f: &Function, c: &Value) -> Option<Test> {
    let Value::Instr(cmp_id) = c else { return None };
    let (pred, mut x, mut k) = match &f.nodes[cmp_id.0] {
        Instr { op: Op::Cmp(p), ops, .. } => (*p, ops[0].clone(), ops[1].clone()),
        _ => return None,
    };
    let mut pred_swapped = false;
    if matches!(&x, Value::Const { .. }) && !matches!(&k, Value::Const { .. }) {
        std::mem::swap(&mut x, &mut k);
        pred_swapped = true;
    }
    let kc_bits = match &k {
        Value::Const { bits, .. } => *bits,
        _ => return None,
    };
    if matches!(&x, Value::Const { .. }) {
        return None;
    }
    let xt = x.ty(f);
    if xt != MType::I8 && xt != MType::I16 {
        return None;
    }
    match pred {
        Pred::Eq | Pred::Ne => {
            let inside = matches!(pred, Pred::Eq);
            if let Value::Instr(m_id) = &x {
                let mnode = &f.nodes[m_id.0];
                if let Op::Bin(BinOp::And) = &mnode.op {
                    let non_const_left = !matches!(&mnode.ops[0], Value::Const { .. });
                    if let Value::Const { bits: mask_bits, .. } = &mnode.ops[1] {
                        if non_const_left {
                            let width = 1i64 << xt.bits();
                            let n = width - *mask_bits;
                            if (n as u64).count_ones() == 1 && n > 1 && kc_bits.rem_euclid(n) == 0 {
                                return Some(Test {
                                    x: mnode.ops[0].clone(),
                                    lo: kc_bits,
                                    hi: kc_bits + n - 1,
                                    inside,
                                });
                            }
                        }
                    }
                }
            }
            Some(Test { x, lo: kc_bits, hi: kc_bits, inside })
        }
        Pred::Ult | Pred::Uge => {
            // Java reads cmp.op(1) directly; if the constant wasn't already on the right,
            // the pattern doesn't apply (and kc_bits == 0 is excluded either way).
            if pred_swapped || kc_bits == 0 {
                return None;
            }
            let n = kc_bits;
            let inside = matches!(pred, Pred::Ult);
            if let Value::Instr(s_id) = &x {
                let snode = &f.nodes[s_id.0];
                if let Op::Bin(BinOp::Add) = &snode.op {
                    let non_const_left = !matches!(&snode.ops[0], Value::Const { .. });
                    if let Value::Const { bits: l_bits, .. } = &snode.ops[1] {
                        if non_const_left {
                            let lo = xt.wrap(-*l_bits);
                            let hi = lo + n - 1;
                            return if hi < 1i64 << xt.bits() {
                                Some(Test { x: snode.ops[0].clone(), lo, hi, inside })
                            } else {
                                None
                            };
                        }
                    }
                }
            }
            Some(Test { x, lo: 0, hi: n - 1, inside })
        }
        _ => None,
    }
}

fn used_elsewhere(f: &Function, c: InstrId, br: InstrId) -> bool {
    for b in &f.blocks {
        for iid in &b.instrs {
            if *iid != br {
                for v in &f.nodes[iid.0].ops {
                    if let Value::Instr(j) = v {
                        if *j == c {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}
