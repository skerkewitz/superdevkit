//! AbsDiff — direct port of `dampf.mir.AbsDiff`.
//!
//! The absolute difference of two signed 16-bit values as one instruction, `abds a, b`: a φ
//! that chooses `a - b` on the side where `a >= b` and `b - a` on the other. Also recognises
//! absolute value `v < 0 ? -v : v` as `abds v, 0`. The branch, now without a reason, goes
//! away in `Simplify`.

use crate::cfg;
use crate::mir::*;
use dampfr_frontend::collections::HashMap;

/// Returns whether anything changed.
pub fn run(f: &mut Function) -> bool {
    let idom = cfg::idoms(f);
    let mut replaced: HashMap<InstrId, Value> = HashMap::default();
    let block_ids: Vec<BlockId> = (0..f.blocks.len()).map(BlockId).collect();
    for j in block_ids {
        let instrs: Vec<InstrId> = f.blocks[j.0].instrs.clone();
        for iid in instrs {
            if !matches!(&f.nodes[iid.0].op, Op::Phi { .. }) {
                break;
            }
            let d = idom.get(&j).copied();
            if let Some(v) = abs_diff(f, iid, j, d) {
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

fn abs_diff(f: &mut Function, p_id: InstrId, j: BlockId, d: Option<BlockId>) -> Option<Value> {
    let d = d?;
    if d == j {
        return None;
    }
    let (p_ty, p_pos, p_from, p_ops) = match &f.nodes[p_id.0] {
        Instr { op: Op::Phi { from }, ty, pos, ops, .. } => (*ty, pos.clone(), from.clone(), ops.clone()),
        _ => return None,
    };
    if p_from.len() != 2 || p_ty != MType::I16 {
        return None;
    }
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
    if c_ops[0].ty(f) != MType::I16 {
        return None;
    }
    // a, b with "true means a >= b".
    let (a, b) = match c_pred {
        Pred::Sgt | Pred::Sge => (c_ops[0].clone(), c_ops[1].clone()),
        Pred::Slt | Pred::Sle => (c_ops[1].clone(), c_ops[0].clone()),
        _ => return None,
    };

    let mut when_true: Option<Value> = None;
    let mut when_false: Option<Value> = None;
    for k in 0..2 {
        let from = p_from[k];
        let op_val = p_ops[k].clone();
        let on_true = if from == d {
            br_if_true == j
        } else {
            let preds = &f.blocks[from.0].preds;
            if preds.len() != 1 || preds[0] != d {
                return None;
            }
            // The from-block must be one Jump instruction, or compute `op_val` then jump.
            let only_computes = {
                let instrs = &f.blocks[from.0].instrs;
                if instrs.is_empty() {
                    false
                } else if instrs.len() == 1 && matches!(&f.nodes[instrs[0].0].op, Op::Jump { .. }) {
                    true
                } else if instrs.len() == 2 && matches!(&f.nodes[instrs[1].0].op, Op::Jump { .. }) {
                    matches!(&op_val, Value::Instr(id) if *id == instrs[0])
                } else {
                    false
                }
            };
            if !only_computes {
                return None;
            }
            br_if_true == from
        };
        if on_true {
            when_true = Some(op_val);
        } else {
            when_false = Some(op_val);
        }
    }
    let when_true = when_true?;
    let when_false = when_false?;
    if !difference(f, &when_true, &a, &b) || !difference(f, &when_false, &b, &a) {
        return None;
    }
    let at = first_non_phi(f, j);
    // |a - b| = |b - a|: a constant second, as the code generator wants it.
    let (lhs, rhs) = if matches!(&a, Value::Const { .. }) { (b, a) } else { (a, b) };
    let new_id = f.insert_before(at, Instr {
        op: Op::Bin(BinOp::Abds), ty: MType::I16,
        ops: vec![lhs, rhs], pos: p_pos, block: None,
    });
    Some(Value::Instr(new_id))
}

/// `v` is `x - y` (or `x` itself if `y` is 0).
fn difference(f: &Function, v: &Value, x: &Value, y: &Value) -> bool {
    if let Value::Const { bits: 0, .. } = y {
        if Value::same(v, x) {
            return true;
        }
    }
    let Value::Instr(iid) = v else { return false };
    let node = &f.nodes[iid.0];
    if !matches!(&node.op, Op::Bin(BinOp::Sub)) {
        return false;
    }
    same_val(&node.ops[0], x) && same_val(&node.ops[1], y)
}

fn same_val(a: &Value, b: &Value) -> bool {
    Value::same(a, b)
}

fn first_non_phi(f: &Function, b: BlockId) -> InstrId {
    for iid in &f.blocks[b.0].instrs {
        if !matches!(&f.nodes[iid.0].op, Op::Phi { .. }) {
            return *iid;
        }
    }
    panic!("{:?} has no terminator", b);
}
