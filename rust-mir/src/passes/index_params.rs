//! Scaled index parameters. Direct port of `dampf.mir.IndexParams`.
//!
//! A byte parameter whose only uses are `zext` then `mul` by one constant C becomes a 16-bit
//! product; callers multiply at the call site, and the multiplication inside the callee goes.
//! Unsigned comparisons with constants or with another parameter scaled by the same C come
//! along, taking the scaled values. Like [`super::pointer_params`] it needs every call.
//!
//! The scaled parameter carries `param.known = 0..255 * scale`, matching Java.

use crate::dead_code;
use crate::mir::*;
use crate::passes::pointer_params;
use crate::range::Range;
use std::collections::HashMap;

struct Plan {
    param_idx: usize,
    scale: i64,
    products: Vec<InstrId>, // i16 Mul instructions whose result is the scaled byte
    compares: Vec<InstrId>, // Cmp instructions that read this param
}

/// Runs IndexParams on `m`. Returns whether anything changed.
pub fn run(m: &mut Module) -> bool {
    let mut sites: HashMap<String, Vec<(usize, InstrId)>> = HashMap::new();
    for (ci, f) in m.functions.iter().enumerate() {
        for b in &f.blocks {
            for iid in &b.instrs {
                if let Op::Call { callee } = &f.nodes[iid.0].op {
                    sites.entry(callee.clone()).or_default().push((ci, *iid));
                }
            }
        }
    }
    let mut changed = false;
    let n = m.functions.len();
    for fi in 0..n {
        let f_name = m.functions[fi].name.clone();
        let callers = sites.get(&f_name).cloned().unwrap_or_default();
        if callers.is_empty() || pointer_params::is_asm(&m.functions[fi]) {
            continue;
        }
        // Plans in parameter order (Java uses a LinkedHashMap).
        let params_len = m.functions[fi].params.len();
        let mut plans: Vec<Plan> = Vec::new();
        for pi in 0..params_len {
            if m.functions[fi].params[pi].ty != MType::I8 {
                continue;
            }
            let Some(plan) = plan_of(&m.functions[fi], pi) else { continue };
            plans.push(plan);
        }
        // A compare between two parameters needs both scaled by the same C; drop until stable.
        loop {
            let mut dropped = false;
            let mut keep: Vec<bool> = vec![true; plans.len()];
            for (i, plan) in plans.iter().enumerate() {
                if !keep[i] {
                    continue;
                }
                for &cmp_iid in &plan.compares {
                    let other = other_operand(&m.functions[fi], cmp_iid, plan.param_idx);
                    if let Value::Param(q) = other {
                        if q.0 == plan.param_idx {
                            continue;
                        }
                        let matched = plans
                            .iter()
                            .enumerate()
                            .any(|(j, p)| keep[j] && p.param_idx == q.0 && p.scale == plan.scale);
                        if !matched {
                            keep[i] = false;
                            dropped = true;
                            break;
                        }
                    }
                }
            }
            if !dropped {
                break;
            }
            let mut idx = 0;
            plans.retain(|_| {
                let k = keep[idx];
                idx += 1;
                k
            });
        }
        if plans.is_empty() {
            continue;
        }
        // Replace the plans one by one. We keep the parameter indices stable (param list
        // is updated in place, not shrunk).
        let plan_param_idxs: Vec<usize> = plans.iter().map(|p| p.param_idx).collect();
        for plan in &plans {
            let f = &mut m.functions[fi];
            // Build a Value::Param aliased to i16 at position plan.param_idx. We overwrite
            // the param slot with i16; cmp/calls that read Value::Param(plan.param_idx) now
            // see i16 directly.
            let old_name = f.params[plan.param_idx].name.clone();
            f.params[plan.param_idx] = Param {
                name: old_name,
                ty: MType::I16,
            };
            f.param_known.insert(
                ParamId(plan.param_idx),
                Range::new(0, 255 * plan.scale),
            );
            // Mul products become the i16 Param directly.
            let mut replaced: HashMap<InstrId, Value> = HashMap::new();
            for mul in &plan.products {
                replaced.insert(*mul, Value::Param(ParamId(plan.param_idx)));
            }
            crate::cfg::replace_uses(f, &replaced);
            // Compares: for each operand that references a scaled param, keep it (already
            // retyped); for const operands, multiply by scale.
            for &cmp_iid in &plan.compares {
                for j in 0..2 {
                    let op_j = f.nodes[cmp_iid.0].ops[j].clone();
                    match op_j {
                        Value::Param(q) => {
                            if !plan_param_idxs.contains(&q.0) && q.0 == plan.param_idx {
                                // Already retyped to i16 above.
                            }
                            // Other params in the plan set are retyped by their own iteration.
                        }
                        Value::Const { bits, .. } => {
                            f.nodes[cmp_iid.0].ops[j] = Value::Const {
                                ty: MType::I16,
                                bits: bits * plan.scale,
                            };
                        }
                        _ => {}
                    }
                }
            }
        }

        // Rewrite callers: each call site's arg at plan.param_idx becomes the scaled i16.
        for plan in &plans {
            for (caller_idx, call_iid) in &callers {
                let arg = m.functions[*caller_idx].nodes[call_iid.0].ops[plan.param_idx].clone();
                let product = match arg {
                    Value::Const { bits, .. } => Value::Const {
                        ty: MType::I16,
                        bits: bits * plan.scale,
                    },
                    other => {
                        let f = &mut m.functions[*caller_idx];
                        let pos = f.nodes[call_iid.0].pos.clone();
                        let z_instr = Instr {
                            op: Op::Cast(CastKind::Zext),
                            ty: MType::I16,
                            ops: vec![other],
                            pos: pos.clone(),
                            block: None,
                        };
                        let z_id = f.insert_before(*call_iid, z_instr);
                        let p_instr = Instr {
                            op: Op::Bin(BinOp::Mul),
                            ty: MType::I16,
                            ops: vec![
                                Value::Instr(z_id),
                                Value::Const {
                                    ty: MType::I16,
                                    bits: plan.scale,
                                },
                            ],
                            pos,
                            block: None,
                        };
                        let p_id = f.insert_before(*call_iid, p_instr);
                        Value::Instr(p_id)
                    }
                };
                m.functions[*caller_idx].nodes[call_iid.0].ops[plan.param_idx] = product;
            }
        }
        // Prune dead mul instructions that no longer feed anything.
        dead_code::run(&mut m.functions[fi]);
        changed = true;
    }
    changed
}

/// Build a plan for parameter `pi`, or None if its uses aren't zext+mul(Const) only (plus
/// unsigned compares with constants or scaled-param operands).
fn plan_of(f: &Function, pi: usize) -> Option<Plan> {
    let p = Value::Param(ParamId(pi));
    let uses = uses_of(f, &p);
    let mut scale: i64 = 0;
    let mut products: Vec<InstrId> = Vec::new();
    let mut compares: Vec<InstrId> = Vec::new();
    for use_iid in &uses {
        let node = &f.nodes[use_iid.0];
        match &node.op {
            Op::Cast(CastKind::Zext) if node.ty == MType::I16 => {
                // Collect further uses of this cast: they must be Mul by a constant.
                let z = Value::Instr(*use_iid);
                let further = uses_of(f, &z);
                for u in &further {
                    let un = &f.nodes[u.0];
                    let c_opt = match un.op {
                        Op::Bin(BinOp::Mul) => factor_of(un, *use_iid),
                        _ => None,
                    };
                    let Some(c) = c_opt else { return None };
                    if c < 1 || 255 * c > 0xFFFF || (scale != 0 && scale != c) {
                        return None;
                    }
                    scale = c;
                    products.push(*u);
                }
            }
            Op::Cmp(pred) if unsigned_pred(*pred) => {
                let a = &node.ops[0];
                let b = &node.ops[1];
                let ok_a = matches!(a, Value::Param(_) | Value::Const { .. });
                let ok_b = matches!(b, Value::Param(_) | Value::Const { .. });
                if !ok_a || !ok_b {
                    return None;
                }
                compares.push(*use_iid);
            }
            _ => return None,
        }
    }
    if scale == 0 {
        return None;
    }
    Some(Plan {
        param_idx: pi,
        scale,
        products,
        compares,
    })
}

fn factor_of(mul: &Instr, z: InstrId) -> Option<i64> {
    let (a, b) = (&mul.ops[0], &mul.ops[1]);
    if matches!(a, Value::Instr(x) if *x == z) {
        if let Value::Const { bits, .. } = b {
            return Some(*bits);
        }
    }
    if matches!(b, Value::Instr(x) if *x == z) {
        if let Value::Const { bits, .. } = a {
            return Some(*bits);
        }
    }
    None
}

fn unsigned_pred(p: Pred) -> bool {
    matches!(
        p,
        Pred::Eq | Pred::Ne | Pred::Ult | Pred::Ule | Pred::Ugt | Pred::Uge
    )
}

fn uses_of(f: &Function, v: &Value) -> Vec<InstrId> {
    let mut out: Vec<InstrId> = Vec::new();
    for b in &f.blocks {
        for iid in &b.instrs {
            if f.nodes[iid.0].ops.iter().any(|op| Value::same(op, v)) {
                out.push(*iid);
            }
        }
    }
    out
}

/// Returns the "other" operand of a compare whose one side is Value::Param(pi).
fn other_operand(f: &Function, cmp_iid: InstrId, pi: usize) -> Value {
    let n = &f.nodes[cmp_iid.0];
    if matches!(&n.ops[0], Value::Param(p) if p.0 == pi) {
        n.ops[1].clone()
    } else {
        n.ops[0].clone()
    }
}
