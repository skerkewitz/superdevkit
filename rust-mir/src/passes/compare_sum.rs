//! CompareSum. Direct port of `dampf.mir.CompareSum`.
//!
//! A branch on a 32-bit comparison of 16-bit values, one of them plus a constant, becomes a
//! test whether the sum fits a 16-bit value, which goes straight to the known answer if not,
//! and a 16-bit comparison if it does. Exact for all inputs. Branches that leave a loop are
//! left alone (the loop passes read them).

use crate::loops;
use crate::mir::*;
use std::collections::HashMap;

/// `a P (b + K)` in the comparison, `a` a 16-bit value.
#[derive(Clone)]
struct Form {
    pred: Pred,
    a: Value,
    b: Value,
    k: i64,
}

/// Runs CompareSum on `f`. Returns whether anything changed.
pub fn run(f: &mut Function) -> bool {
    // Count uses of every instruction (operand occurrences).
    let mut uses: HashMap<InstrId, usize> = HashMap::new();
    for b in &f.blocks {
        for iid in &b.instrs {
            for v in &f.nodes[iid.0].ops {
                if let Value::Instr(d) = v {
                    *uses.entry(*d).or_insert(0) += 1;
                }
            }
        }
    }
    let loops = loops::find(f);
    let mut changed = false;
    let block_ids: Vec<BlockId> = (0..f.blocks.len()).map(BlockId).collect();
    for b in block_ids {
        if b.0 >= f.blocks.len() {
            continue;
        }
        let Some(tid) = f.terminator(b) else { continue };
        let (if_true, if_false, br_pos) = match &f.nodes[tid.0] {
            Instr {
                op: Op::Branch { if_true, if_false, .. },
                pos,
                ..
            } => (*if_true, *if_false, pos.clone()),
            _ => continue,
        };
        if if_true == if_false {
            continue;
        }
        let cmp_iid = match &f.nodes[tid.0].ops[0] {
            Value::Instr(iid) => *iid,
            _ => continue,
        };
        let cmp_node = &f.nodes[cmp_iid.0];
        if !matches!(cmp_node.op, Op::Cmp(_)) {
            continue;
        }
        if cmp_node.block != Some(b) || uses.get(&cmp_iid).copied().unwrap_or(0) != 1 {
            continue;
        }
        if leaves_loop(b, if_true, if_false, &loops) {
            continue;
        }
        let Some(form) = form_of(f, cmp_iid) else { continue };
        split(f, b, tid, cmp_iid, &form, if_true, if_false, br_pos);
        changed = true;
    }
    changed
}

fn leaves_loop(b: BlockId, ift: BlockId, iff: BlockId, loops: &[loops::Loop]) -> bool {
    for l in loops {
        if l.blocks.contains(&b) && (!l.blocks.contains(&ift) || !l.blocks.contains(&iff)) {
            return true;
        }
    }
    false
}

fn form_of(f: &Function, cmp_iid: InstrId) -> Option<Form> {
    let n = &f.nodes[cmp_iid.0];
    let Op::Cmp(pred) = n.op else { return None };
    if n.ops[0].ty(f) != MType::I32 {
        return None;
    }
    let supported = matches!(
        pred,
        Pred::Eq | Pred::Ne | Pred::Slt | Pred::Sle | Pred::Sgt | Pred::Sge
    );
    if !supported {
        return None;
    }
    if let Some(form) = form_direction(f, pred, &n.ops[0], &n.ops[1]) {
        return Some(form);
    }
    form_direction(f, mirror(pred), &n.ops[1], &n.ops[0])
}

fn form_direction(f: &Function, p: Pred, left: &Value, right: &Value) -> Option<Form> {
    let a = narrow(f, left)?;
    let Value::Instr(sum_iid) = right else { return None };
    let s = &f.nodes[sum_iid.0];
    if !matches!(s.op, Op::Bin(BinOp::Add)) {
        return None;
    }
    let (Value::Const { bits: k_bits, .. }, Value::Instr(x_iid)) = (&s.ops[1], &s.ops[0]) else {
        return None;
    };
    let x = &f.nodes[x_iid.0];
    let Op::Cast(CastKind::Sext) = x.op else { return None };
    if x.ops[0].ty(f) != MType::I16 {
        return None;
    }
    let k_i32 = MType::I32.signed(*k_bits);
    if k_i32 == 0 || k_i32 < -0x7FFF || k_i32 > 0x7FFF {
        return None;
    }
    Some(Form {
        pred: p,
        a,
        b: x.ops[0].clone(),
        k: k_i32,
    })
}

/// 16-bit value of a sign extension or a constant that fits.
fn narrow(f: &Function, v: &Value) -> Option<Value> {
    if let Value::Instr(iid) = v {
        let x = &f.nodes[iid.0];
        if let Op::Cast(CastKind::Sext) = x.op {
            if x.ops[0].ty(f) == MType::I16 {
                return Some(x.ops[0].clone());
            }
        }
    }
    if let Value::Const { bits, .. } = v {
        let c = MType::I32.signed(*bits);
        if c >= -0x8000 && c <= 0x7FFF {
            return Some(Value::Const {
                ty: MType::I16,
                bits: MType::I16.wrap(c),
            });
        }
    }
    None
}

fn mirror(p: Pred) -> Pred {
    match p {
        Pred::Slt => Pred::Sgt,
        Pred::Sle => Pred::Sge,
        Pred::Sgt => Pred::Slt,
        Pred::Sge => Pred::Sle,
        _ => p,
    }
}

fn outcome(p: Pred, above: bool) -> bool {
    match p {
        Pred::Ne => true,
        Pred::Slt | Pred::Sle => above,
        Pred::Sgt | Pred::Sge => !above,
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn split(
    f: &mut Function,
    b: BlockId,
    br_tid: InstrId,
    cmp_iid: InstrId,
    form: &Form,
    t_blk: BlockId,
    e_blk: BlockId,
    br_pos: dampf_rs::source::SourcePos,
) {
    let cmp_pos = f.nodes[cmp_iid.0].pos.clone();
    // Create a new block `fits` (name hint matches Java).
    let fits = f.new_block(Some("fits"));

    // Drop b from t_blk and e_blk's preds and repoint phis from b → fits. The `fits` entry is
    // added back when we `f.add(fits, branch)` below (it updates successor preds), matching
    // Java's `s.preds().remove(b)` + `fits.add(new Branch(..., t, e, ...))`.
    for s in [t_blk, e_blk] {
        if let Some(k) = f.blocks[s.0].preds.iter().position(|p| *p == b) {
            f.blocks[s.0].preds.remove(k);
        }
        let phi_ids: Vec<InstrId> = f.blocks[s.0]
            .instrs
            .iter()
            .copied()
            .take_while(|iid| matches!(f.nodes[iid.0].op, Op::Phi { .. }))
            .collect();
        for phi in phi_ids {
            let n = &mut f.nodes[phi.0];
            if let Op::Phi { from } = &mut n.op {
                if let Some(j) = from.iter().position(|p| *p == b) {
                    from[j] = fits;
                }
            }
        }
    }

    // In `fits`: sum = add(b, K16), test = cmp(pred, a, sum), branch(test, t, e).
    let sum_v = Value::Const {
        ty: MType::I16,
        bits: MType::I16.wrap(form.k),
    };
    let sum_instr = Instr {
        op: Op::Bin(BinOp::Add),
        ty: MType::I16,
        ops: vec![form.b.clone(), sum_v],
        pos: cmp_pos.clone(),
        block: None,
    };
    let sum_id = f.add(fits, sum_instr);
    let test_instr = Instr {
        op: Op::Cmp(form.pred),
        ty: MType::I1,
        ops: vec![form.a.clone(), Value::Instr(sum_id)],
        pos: cmp_pos.clone(),
        block: None,
    };
    let test_id = f.add(fits, test_instr);
    let branch_instr = Instr {
        op: Op::Branch {
            if_true: t_blk,
            if_false: e_blk,
            hint: BranchHint::None,
        },
        ty: MType::Void,
        ops: vec![Value::Instr(test_id)],
        pos: br_pos.clone(),
        block: None,
    };
    f.add(fits, branch_instr);

    // Remove old branch and compare from `b`. Java's b.remove(br); b.remove(c); — the branch
    // has no successor edges from b in rust-mir's bookkeeping any more either (we repointed
    // t and e's preds manually above).
    f.blocks[b.0].instrs.retain(|iid| *iid != br_tid && *iid != cmp_iid);
    f.nodes[br_tid.0].block = None;
    f.nodes[cmp_iid.0].block = None;

    // Add `inRange = cmp(pred16, b, limit16)` and `branch(inRange, fits, known)` in `b`.
    let above = form.k > 0;
    let limit_i = if above { 0x7FFF - form.k } else { -0x8000 - form.k };
    let in_range_pred = if above { Pred::Sle } else { Pred::Sge };
    let in_range_instr = Instr {
        op: Op::Cmp(in_range_pred),
        ty: MType::I1,
        ops: vec![
            form.b.clone(),
            Value::Const {
                ty: MType::I16,
                bits: MType::I16.wrap(limit_i),
            },
        ],
        pos: cmp_pos.clone(),
        block: None,
    };
    let in_range_id = f.add(b, in_range_instr);
    let known_blk = if outcome(form.pred, above) { t_blk } else { e_blk };
    let new_branch = Instr {
        op: Op::Branch {
            if_true: fits,
            if_false: known_blk,
            hint: BranchHint::None,
        },
        ty: MType::Void,
        ops: vec![Value::Instr(in_range_id)],
        pos: br_pos.clone(),
        block: None,
    };
    f.add(b, new_branch);

    // The known block's phis get an operand from b that equals what fits passes.
    let phi_ids: Vec<InstrId> = f.blocks[known_blk.0]
        .instrs
        .iter()
        .copied()
        .take_while(|iid| matches!(f.nodes[iid.0].op, Op::Phi { .. }))
        .collect();
    for phi in phi_ids {
        let fits_idx = {
            let Op::Phi { from } = &f.nodes[phi.0].op else { continue };
            match from.iter().position(|p| *p == fits) {
                Some(k) => k,
                None => continue,
            }
        };
        let val = f.nodes[phi.0].ops[fits_idx].clone();
        let n = &mut f.nodes[phi.0];
        if let Op::Phi { from } = &mut n.op {
            from.push(b);
        }
        n.ops.push(val);
    }
}
