//! Collapse nested loops into one. Direct port of `dampf.mir.Collapse`.
//!
//! Two loops over the rows of a table that lie one after another become one loop over the
//! table: the outer loop steps an offset by K from a constant S while `o < B`, the inner loop
//! steps x by c from o while `x < o + K` and goes back to the outer head when it ends. The
//! inner bound becomes the end of the last row; the outer loop ends up as one test that
//! runs once before the first row. See the Java class doc for the exact preconditions.

use crate::analysis::counted_loops::{CountedLoops, Loop};
use crate::cfg;
use crate::mir::*;
use std::collections::{HashMap, HashSet};

/// Runs Collapse on `f`. Returns whether a nest was collapsed.
pub fn run(f: &mut Function) -> bool {
    let loops = CountedLoops::find(f);
    for oi in 0..loops.len() {
        for ii in 0..loops.len() {
            if ii == oi {
                continue;
            }
            // outer.blocks().containsAll(inner.blocks()) — inner lies inside outer.
            let outer_set: HashSet<BlockId> = loops[oi].blocks().iter().copied().collect();
            if loops[ii].blocks().iter().all(|b| outer_set.contains(b)) {
                if collapse(f, &loops[oi], &loops[ii]) {
                    return true;
                }
            }
        }
    }
    false
}

fn collapse(f: &mut Function, outer: &Loop, inner: &Loop) -> bool {
    let oh = outer.head();
    let ih = inner.head();

    // Both loops leave only at their head's test; inner's exit goes back to the outer head.
    if outer.exit_edges.len() != 1
        || outer.exit_edges[0].from != oh
        || outer.exits.len() != 1
        || inner.exit_edges.len() != 1
        || inner.exit_edges[0].from != ih
        || inner.exit_edges[0].to != oh
        || inner.exits.len() != 1
        || inner.preheader().is_none()
    {
        return false;
    }
    let oe = &outer.exits[0];
    let ie = &inner.exits[0];
    if oe.block != oh || ie.block != ih || oe.stepped || oe.widened || ie.stepped || ie.widened
    {
        return false;
    }
    let signed = match oe.stay {
        Pred::Ult => false,
        Pred::Slt => true,
        _ => return false,
    };
    if ie.stay != oe.stay {
        return false;
    }

    // o: from the constant S by K; x: from o by 1, while x < E = o + K
    let o_phi = outer.counters[oe.counter_idx].phi;
    let x_phi = inner.counters[ie.counter_idx].phi;

    // E = add(o, kc). Capture kc and the Bin instr id.
    let e_iid = match &ie.bound {
        Value::Instr(iid) => *iid,
        _ => return false,
    };
    let e_node = &f.nodes[e_iid.0];
    if !matches!(e_node.op, Op::Bin(BinOp::Add)) {
        return false;
    }
    let (e_lhs, e_rhs) = (e_node.ops[0].clone(), e_node.ops[1].clone());
    let o_as_val = Value::Instr(o_phi);
    if !Value::same(&e_lhs, &o_as_val) {
        return false;
    }
    let (kc_ty, kc_bits) = match &e_rhs {
        Value::Const { ty, bits } => (*ty, *bits),
        _ => return false,
    };
    // S: oe.bound must be a constant.
    let (bc_ty, bc_bits) = match &oe.bound {
        Value::Const { ty, bits } => (*ty, *bits),
        _ => return false,
    };
    if f.nodes[o_phi.0].ty != f.nodes[x_phi.0].ty {
        return false;
    }
    let t = f.nodes[o_phi.0].ty;
    let _ = (kc_ty, bc_ty);
    let k = if signed { t.signed(kc_bits) } else { t.wrap(kc_bits) };
    let c = inner.counters[ie.counter_idx].c;
    let o_c = outer.counters[oe.counter_idx].c;

    let o_from_len = match &f.nodes[o_phi.0].op {
        Op::Phi { from } => from.len(),
        _ => return false,
    };
    let x_from_len = match &f.nodes[x_phi.0].op {
        Op::Phi { from } => from.len(),
        _ => return false,
    };
    if k <= 0 || c <= 0 || k % c != 0 || o_c != k || o_from_len != 2 || x_from_len != 2 {
        return false;
    }

    let pre = inner.preheader().unwrap();

    // o takes S from the outside, and E (= e_iid) on the back edge from ih.
    let mut s_val: Option<Value> = None;
    {
        let Op::Phi { from } = &f.nodes[o_phi.0].op else { unreachable!() };
        let outer_set: HashSet<BlockId> = outer.blocks().iter().copied().collect();
        for n in 0..from.len() {
            let fr = from[n];
            if outer_set.contains(&fr) {
                if fr != ih {
                    return false;
                }
                // o's op on the back edge must be exactly E.
                match &f.nodes[o_phi.0].ops[n] {
                    Value::Instr(iid) if *iid == e_iid => {}
                    _ => return false,
                }
            } else {
                s_val = Some(f.nodes[o_phi.0].ops[n].clone());
            }
        }
    }
    let Some(s_val) = s_val else { return false };
    let (sc_ty, sc_bits) = match &s_val {
        Value::Const { ty, bits } => (*ty, *bits),
        _ => return false,
    };
    let _ = sc_ty;
    // x's op on the edge from `pre` must be o (the phi value).
    let x_op_pre_is_o = {
        let Op::Phi { from } = &f.nodes[x_phi.0].op else { unreachable!() };
        let idx = match from.iter().position(|b| *b == pre) {
            Some(k) => k,
            None => return false,
        };
        matches!(&f.nodes[x_phi.0].ops[idx], Value::Instr(iid) if *iid == o_phi)
    };
    if !x_op_pre_is_o {
        return false;
    }

    // The outer loop's own blocks: at most the head and (optionally) the preheader; they
    // contain only phis, E, the outer test, and terminators.
    let outer_set: HashSet<BlockId> = outer.blocks().iter().copied().collect();
    let inner_set: HashSet<BlockId> = inner.blocks().iter().copied().collect();
    let own: Vec<BlockId> = outer_set.difference(&inner_set).copied().collect();
    if own.len() > 2 || (own.len() == 2 && !own.contains(&pre)) {
        return false;
    }
    let outer_test = oe.cmp;
    for &b in &own {
        for iid in &f.blocks[b.0].instrs {
            let n = &f.nodes[iid.0];
            let is_phi_in_oh = matches!(n.op, Op::Phi { .. }) && b == oh;
            let is_e = *iid == e_iid;
            let is_test = *iid == outer_test;
            let is_term = n.op.is_terminator();
            if !(is_phi_in_oh || is_e || is_test || is_term) {
                return false;
            }
        }
    }

    // Outer phis besides o: each paired with an inner phi in ih whose back edge is the outer phi.
    let mut pairs: HashMap<InstrId, InstrId> = HashMap::new(); // inner_phi -> outer_phi
    {
        let oh_instrs = f.blocks[oh.0].instrs.clone();
        for iid in oh_instrs {
            let n = &f.nodes[iid.0];
            if !matches!(n.op, Op::Phi { .. }) {
                break;
            }
            if iid == o_phi {
                continue;
            }
            let Op::Phi { from } = &n.op else { unreachable!() };
            if from.len() != 2 {
                return false;
            }
            let back_idx = match from.iter().position(|b| *b == ih) {
                Some(k) => k,
                None => return false,
            };
            let back_op = n.ops[back_idx].clone();
            let q_iid = match back_op {
                Value::Instr(q) => q,
                _ => return false,
            };
            let q_node = &f.nodes[q_iid.0];
            if q_node.block != Some(ih) || !matches!(q_node.op, Op::Phi { .. }) {
                return false;
            }
            let Op::Phi { from: q_from } = &q_node.op else { unreachable!() };
            if q_from.len() != 2 {
                return false;
            }
            let pre_idx = match q_from.iter().position(|b| *b == pre) {
                Some(k) => k,
                None => return false,
            };
            match &q_node.ops[pre_idx] {
                Value::Instr(p_iid) if *p_iid == iid => {}
                _ => return false,
            }
            pairs.insert(q_iid, iid);
        }
    }
    // Every inner phi besides x must be a pair we recognised.
    for iid in &f.blocks[ih.0].instrs {
        let node = &f.nodes[iid.0];
        if !matches!(node.op, Op::Phi { .. }) {
            break;
        }
        if *iid != x_phi && !pairs.contains_key(iid) {
            return false;
        }
    }

    // The inner loop reads nothing of the outer loop but E (in its test) and the pair starts.
    let mut outer_values: HashSet<InstrId> = HashSet::new();
    for &b in &own {
        for iid in &f.blocks[b.0].instrs {
            outer_values.insert(*iid);
        }
    }
    for &b in inner.blocks() {
        let iids = f.blocks[b.0].instrs.clone();
        for iid in iids {
            let n = &f.nodes[iid.0];
            let is_phi_ih = matches!(n.op, Op::Phi { .. }) && b == ih;
            let from_list: Vec<BlockId> = if is_phi_ih {
                match &n.op {
                    Op::Phi { from } => from.clone(),
                    _ => Vec::new(),
                }
            } else {
                Vec::new()
            };
            for (idx, v) in n.ops.iter().enumerate() {
                let Value::Instr(d) = v else { continue };
                if !outer_values.contains(d) {
                    continue;
                }
                let start = is_phi_ih && from_list.get(idx).copied() == Some(pre);
                let bound = iid == ie.cmp && *d == e_iid;
                if !start && !bound {
                    return false;
                }
            }
        }
    }

    // After the loop: one way in from the exit, no reads of outer values but the outer phis.
    let exit = outer.exit_edges[0].to;
    if f.blocks[exit.0].preds.len() != 1 || outer_set.contains(&exit) {
        return false;
    }
    // atEnd maps outer phi -> value after the last row (x for o, q for p).
    let mut at_end: HashMap<InstrId, InstrId> = HashMap::new();
    // Java: for o the pair is x (the inner phi); for the others it's the inner phi (q).
    // atEnd.put(o, x); pairs.forEach((q, p) -> atEnd.put(p, q));
    at_end.insert(o_phi, x_phi);
    for (q, p) in &pairs {
        at_end.insert(*p, *q);
    }
    for b in 0..f.blocks.len() {
        let bid = BlockId(b);
        if outer_set.contains(&bid) {
            continue;
        }
        for iid in &f.blocks[b].instrs {
            for op in &f.nodes[iid.0].ops {
                if let Value::Instr(d) = op {
                    if outer_values.contains(d) && !at_end.contains_key(d) {
                        return false;
                    }
                }
            }
        }
    }

    // END = S + K * ceil((B - S) / K) in the comparisons' reading, must fit the type.
    let start = if signed { t.signed(sc_bits) } else { t.wrap(sc_bits) };
    let limit = if signed { t.signed(bc_bits) } else { t.wrap(bc_bits) };
    let end = if start < limit {
        start + k * ((limit - start + k - 1) / k)
    } else {
        start
    };
    let max = if signed {
        (1_i64 << (t.bits() - 1)) - 1
    } else {
        (1_i64 << t.bits()) - 1
    };
    if end > max {
        return false;
    }

    // Rewrite the inner test bound: replace e_iid by the END constant in ie.cmp's operands.
    {
        let cmp_node = &mut f.nodes[ie.cmp.0];
        for op in cmp_node.ops.iter_mut() {
            if let Value::Instr(iid) = op {
                if *iid == e_iid {
                    *op = Value::Const {
                        ty: t,
                        bits: t.wrap(end),
                    };
                }
            }
        }
    }

    // In the exit block, add new phis: for each entry in at_end, phi(oh -> outer_phi, ih -> inner_phi).
    // Rewrite every outside use of outer_phi to the new phi.
    // Preserve Java's iteration order of entries so printed IDs match.
    let mut at_end_order: Vec<(InstrId, InstrId)> = Vec::new();
    at_end_order.push((o_phi, x_phi));
    for (q, p) in &pairs {
        at_end_order.push((*p, *q));
    }

    // Build new phis in `exit`. Java adds them to the exit block in iteration order of
    // atEnd (LinkedHashMap by construction).
    let pos = f.nodes[o_phi.0].pos.clone();
    let mut new_phi_of: HashMap<InstrId, InstrId> = HashMap::new();
    for &(outer_phi, inner_phi) in &at_end_order {
        let ty = f.nodes[outer_phi.0].ty;
        let new_instr = Instr {
            op: Op::Phi {
                from: vec![oh, ih],
            },
            ty,
            ops: vec![Value::Instr(outer_phi), Value::Instr(inner_phi)],
            pos: f.nodes[outer_phi.0].pos.clone(),
            block: None,
        };
        let new_id = f.add(exit, new_instr);
        new_phi_of.insert(outer_phi, new_id);
    }
    let _ = pos;

    // Replace every use of outer phis outside the outer loop by the new phi.
    let new_phi_set: HashSet<InstrId> = new_phi_of.values().copied().collect();
    for b in 0..f.blocks.len() {
        let bid = BlockId(b);
        if outer_set.contains(&bid) {
            continue;
        }
        let iids = f.blocks[b].instrs.clone();
        for iid in iids {
            if new_phi_set.contains(&iid) {
                continue;
            }
            let ops_len = f.nodes[iid.0].ops.len();
            for idx in 0..ops_len {
                let v = f.nodes[iid.0].ops[idx].clone();
                if let Value::Instr(d) = v {
                    if let Some(&np) = new_phi_of.get(&d) {
                        f.nodes[iid.0].ops[idx] = Value::Instr(np);
                    }
                }
            }
        }
    }

    // The inner loop ends where the outer one did: retarget ih -> oh to ih -> exit.
    cfg::retarget(f, ih, oh, exit);
    // Drop the back edge from ih in the outer head's phis.
    let oh_phi_ids: Vec<InstrId> = f.blocks[oh.0]
        .instrs
        .iter()
        .copied()
        .take_while(|i| matches!(f.nodes[i.0].op, Op::Phi { .. }))
        .collect();
    for phi in oh_phi_ids {
        let n = &mut f.nodes[phi.0];
        if let Op::Phi { from } = &mut n.op {
            if let Some(j) = from.iter().position(|b| *b == ih) {
                from.remove(j);
                n.ops.remove(j);
            }
        }
    }
    // The outer and inner counters now count a different rhythm: their induction-time
    // known ranges no longer hold. (Java: o.known = null; x.known = null;)
    f.phi_known.remove(&o_phi);
    f.phi_known.remove(&x_phi);
    true
}
