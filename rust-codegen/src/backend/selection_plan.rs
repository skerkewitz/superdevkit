//! Rust port of `dampf.backend.SelectionPlan` (592 LOC Java) — the pre-pass that decides how
//! Selection keeps each value: results handed on in A (`forward`), byte masks (`masked` +
//! `clean`), loop counters in X (`x_resident`/`x_steps`/`x_blocks`/`x_bounds`), indexes that
//! prefer Y (`y_indexes`).
//!
//! Called once per function before Selection walks its blocks. Writes directly into the
//! Selection fields of the same name; reads `Selection.fused`/`folded` (from FrameLayout),
//! `Selection.place`, `Selection.ranges`, `Selection.layout`, `Selection.branch_biased`.

use std::collections::{HashMap, HashSet};
use std::collections::VecDeque;

use rust_mir::analysis::counted_loops::CountedLoops;
use rust_mir::loops;
use rust_mir::mir::{BinOp, BlockId, CastKind, Function, InstrId, MType, Op, Pred, Value};

use crate::backend::arith_selection;
use crate::backend::frame_layout::{self, FrameKey};
use crate::backend::memory_selection;
use crate::backend::selection::{Selection, ValueKey, through_copies, words};

// ------------------------------------------------- findForwards

/// Find results that need not be stored: a 1-word result whose only use is the next
/// instruction written in the same block, where that instruction starts by loading it.
pub fn find_forwards(sel: &mut Selection) {
    sel.forward.clear();
    let f = &sel.function;
    let mut uses: HashMap<InstrId, u32> = HashMap::new();
    let mut user: HashMap<InstrId, InstrId> = HashMap::new();
    for b in &f.blocks {
        for iid in &b.instrs {
            let node = &f.nodes[iid.0];
            for v in &node.ops {
                if let Value::Instr(d) = v {
                    *uses.entry(*d).or_insert(0) += 1;
                    user.insert(*d, *iid);
                }
            }
        }
    }
    for bi in 0..f.blocks.len() {
        let mut written: Vec<InstrId> = Vec::new();
        for iid in &f.blocks[bi].instrs {
            let node = &f.nodes[iid.0];
            let is_phi = matches!(node.op, Op::Phi { .. });
            if !is_phi && !sel.fused.contains(iid) && !sel.folded.contains(iid) {
                written.push(*iid);
            }
        }
        for k in 0..written.len().saturating_sub(1) {
            let i = written[k];
            let u = written[k + 1];
            if !produces_in_a(f, i) {
                continue;
            }
            if uses.get(&i).copied().unwrap_or(0) != 1 {
                continue;
            }
            // What `u` sees: `i` itself, or a transparent cast of it whose only reader is `u`.
            let mut seen = i;
            while user.get(&seen).copied() != Some(u)
                && user.get(&seen).map(|x| frame_layout::transparent(f, *x)).unwrap_or(false)
                && uses.get(&user.get(&seen).copied().unwrap()).copied().unwrap_or(0) == 1
            {
                seen = user.get(&seen).copied().unwrap();
            }
            let seen_ty = f.nodes[seen.0].ty;
            let u_is_term = f.nodes[u.0].op.is_terminator();
            if words(seen_ty) == 1
                && (user.get(&seen).copied() == Some(u) || u_is_term)
                && reads_first(sel, u, seen, BlockId(bi))
            {
                sel.forward.insert(i);
            }
        }
    }
}

/// i's code ends with A holding its 1-word result, stored with Selection.result(). Matches
/// Java `SelectionPlan.producesInA`: must not be VOID, must fit in 1 word, must not be a
/// transparent cast (zext / trunc-to-i16 / int↔ptr; those have no code of their own).
fn produces_in_a(f: &Function, i: InstrId) -> bool {
    let n = &f.nodes[i.0];
    if n.ty == MType::Void || words(n.ty) != 1 || frame_layout::transparent(f, i) {
        return false;
    }
    matches!(n.op, Op::Bin(_) | Op::Load { .. } | Op::Cast(_) | Op::Call { .. } | Op::Cmp(_))
}

fn reads_first(sel: &Selection, u: InstrId, v: InstrId, b: BlockId) -> bool {
    let f = &sel.function;
    let u_node = &f.nodes[u.0];
    let u_is_term = u_node.op.is_terminator();
    if u_is_term && first_phi_copy_reads(sel, b, v) {
        return true;
    }
    let n = u_node.ops.iter().filter(|o| matches!(o, Value::Instr(iid) if *iid == v)).count();
    if n != 1 {
        return match &u_node.op {
            Op::Branch { .. } => {
                // fused Cmp at branch, matching Java's "fused" case
                if let Some(Value::Instr(cmp_id)) = u_node.ops.first() {
                    if let Op::Cmp(_) = f.nodes[cmp_id.0].op {
                        if sel.fused.contains(cmp_id) && n == 0 {
                            return fused_reads_first(sel, *cmp_id, v, b);
                        }
                    }
                }
                false
            }
            _ => false,
        };
    }
    match &u_node.op {
        Op::Bin(bop) => {
            let x_ty = u_node.ty;
            if words(x_ty) != 1 { return false; }
            match bop {
                BinOp::Add | BinOp::And | BinOp::Or | BinOp::Xor => true,
                BinOp::Sub => matches!(&u_node.ops[0], Value::Instr(iid) if *iid == v),
                BinOp::Abds => {
                    let is_x = matches!(&u_node.ops[0], Value::Instr(iid) if *iid == v);
                    let other = &u_node.ops[1];
                    is_x && !matches!(other, Value::Instr(iid) if *iid == v)
                }
                BinOp::Shl | BinOp::Lshr | BinOp::Ashr => {
                    let is_x = matches!(&u_node.ops[0], Value::Instr(iid) if *iid == v);
                    is_x && arith_selection::unrolled(&f.nodes[u.0])
                }
                _ => false,
            }
        }
        Op::Store { .. } => {
            let is_val = matches!(&u_node.ops[1], Value::Instr(iid) if *iid == v);
            let v_ty = Value::Instr(v).ty(f);
            is_val && words(v_ty) == 1 && address_needs_no_a(sel, &u_node.ops[0])
        }
        Op::Ret => true,
        Op::Cast(kind) => {
            let is_sext = *kind == CastKind::Sext;
            let to_ty = u_node.ty;
            is_sext || (*kind == CastKind::Trunc && words(to_ty) == 1)
        }
        Op::Call { .. } => {
            matches!(&u_node.ops[0], Value::Instr(iid) if *iid == v)
        }
        Op::Cmp(_) => cmp_reads_first(sel, u, v),
        Op::PtrAdd => {
            // An i16 offset in A: the pointer is added to it (not an indexed access).
            let v_ty = Value::Instr(v).ty(f);
            if v_ty != MType::I16 { return false; }
            if !matches!(&u_node.ops[1], Value::Instr(iid) if *iid == v) { return false; }
            // op(0) != v, i.e. pointer isn't the same as the offset
            if matches!(&u_node.ops[0], Value::Instr(iid) if *iid == v) { return false; }
            !sel.layout.indexable(&sel.function, &sel.ranges, u)
        }
        _ => false,
    }
}

fn first_phi_copy_reads(sel: &Selection, b: BlockId, v: InstrId) -> bool {
    let f = &sel.function;
    let b_node = &f.blocks[b.0];
    let term_id = match b_node.instrs.last() { Some(t) => *t, None => return false };
    let successors = f.successors_of(term_id);
    let mut seen_s: HashSet<BlockId> = HashSet::new();
    let mut unique_s: Vec<BlockId> = Vec::new();
    for s in successors { if seen_s.insert(s) { unique_s.push(s); } }
    for s in unique_s {
        for iid in &f.blocks[s.0].instrs {
            let node = &f.nodes[iid.0];
            let Op::Phi { from } = &node.op else { break };
            if sel.x_resident.contains_key(iid) {
                return false;
            }
            let pos = from.iter().position(|bb| *bb == b);
            let Some(k) = pos else { return false };
            let op = &node.ops[k];
            let is_v = matches!(op, Value::Instr(iid2) if *iid2 == v);
            let v_ty = node.ty;
            let phi_place = sel.place.get(&FrameKey::Instr(*iid));
            let v_place = sel.place.get(&FrameKey::Instr(v));
            return is_v && words(v_ty) == 1 && phi_place != v_place;
        }
    }
    false
}

fn fused_reads_first(sel: &Selection, cmp: InstrId, v: InstrId, b: BlockId) -> bool {
    let f = &sel.function;
    let b_node = &f.blocks[b.0];
    let term_id = match b_node.instrs.last() { Some(t) => *t, None => return false };
    for s in f.successors_of(term_id) {
        let s_node = &f.blocks[s.0];
        if let Some(first) = s_node.instrs.first() {
            if matches!(f.nodes[first.0].op, Op::Phi { .. }) {
                return false;
            }
        }
    }
    cmp_reads_first(sel, cmp, v)
}

fn cmp_reads_first(sel: &Selection, cmp: InstrId, v: InstrId) -> bool {
    let f = &sel.function;
    let c_node = &f.nodes[cmp.0];
    let op0_ty = c_node.ops[0].ty(f);
    if words(op0_ty) != 1 { return false; }
    if Value::same(&c_node.ops[0], &c_node.ops[1]) { return false; }
    let Op::Cmp(pred) = c_node.op else { return false };
    let v_is_op0 = matches!(&c_node.ops[0], Value::Instr(iid) if *iid == v);
    let v_is_op1 = matches!(&c_node.ops[1], Value::Instr(iid) if *iid == v);
    let op1_const = matches!(&c_node.ops[1], Value::Const { .. });
    let op0_const = matches!(&c_node.ops[0], Value::Const { .. });
    let by_sub = c_node.ops[0].ty(f) == MType::I16 && !sel.branch_biased;
    match pred {
        Pred::Eq | Pred::Ne | Pred::Ult | Pred::Uge => v_is_op0,
        Pred::Slt | Pred::Sge => v_is_op0 && (op1_const || by_sub),
        Pred::Ugt | Pred::Ule => v_is_op1,
        Pred::Sgt | Pred::Sle => v_is_op1 && (op0_const || by_sub),
    }
}

/// A load or store at this address needs A for nothing before the access itself.
fn address_needs_no_a(sel: &Selection, address: &Value) -> bool {
    let a = sel.address(address);
    if sel.is_fixed(&a) {
        return true;
    }
    let mut p = &a.base;
    loop {
        match p {
            Value::Instr(iid) if frame_layout::transparent(&sel.function, *iid) => {
                p = &sel.function.nodes[iid.0].ops[0];
            }
            _ => break,
        }
    }
    let key = match p {
        Value::Param(pid) => Some(FrameKey::Param(*pid)),
        Value::Instr(iid) => Some(FrameKey::Instr(*iid)),
        _ => None,
    };
    let Some(k) = key else { return false };
    match sel.place.get(&k) {
        Some(off) => crate::snes::in_direct_page(*off, 4),
        None => false,
    }
}

// ------------------------------------------------- findMasks

/// Lazy byte masks: `masked` i8 results need a trailing AND; `clean` tracks values whose high
/// byte is known 0 already.
pub fn find_masks(sel: &mut Selection) {
    sel.masked.clear();
    sel.clean.clear();
    let mut need: HashSet<ValueKey> = HashSet::new();
    let mut work: VecDeque<ValueKey> = VecDeque::new();
    let f = &sel.function;
    for b in &f.blocks {
        for iid in &b.instrs {
            let node = &f.nodes[iid.0];
            for k in 0..node.ops.len() {
                let v = &node.ops[k];
                if v.ty(f) == MType::I8 && matches!(v, Value::Instr(_) | Value::Param(_))
                    && needs_clean(&node.op, k)
                {
                    if let Some(vk) = ValueKey::of(v) {
                        if need.insert(vk) { work.push_back(vk); }
                    }
                }
            }
        }
    }
    while let Some(vk) = work.pop_front() {
        let is_phi = match vk {
            ValueKey::Instr(iid) => matches!(f.nodes[iid.0].op, Op::Phi { .. }),
            _ => false,
        };
        if is_phi {
            if let ValueKey::Instr(iid) = vk {
                let ops = f.nodes[iid.0].ops.clone();
                for v in ops {
                    if v.ty(f) == MType::I8 && matches!(v, Value::Instr(_) | Value::Param(_)) {
                        if let Some(k) = ValueKey::of(&v) {
                            if need.insert(k) { work.push_back(k); }
                        }
                    }
                }
            }
        }
    }

    // naturallyClean memo
    let mut natural: HashMap<InstrId, bool> = HashMap::new();
    let need_vec: Vec<ValueKey> = need.iter().copied().collect();
    for vk in need_vec {
        if let ValueKey::Instr(iid) = vk {
            let is_phi = matches!(f.nodes[iid.0].op, Op::Phi { .. });
            if !is_phi && !naturally_clean(sel, iid, &need, &mut natural) {
                sel.masked.insert(iid);
            }
        }
    }
    sel.clean = need;
}

fn needs_clean(op: &Op, k: usize) -> bool {
    match op {
        Op::Phi { .. } => false,
        Op::Store { .. } => k == 0,
        Op::Bin(bop) => matches!(bop,
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::And | BinOp::Or | BinOp::Xor
        ).then(|| false).unwrap_or_else(|| {
            if *bop == BinOp::Shl { k == 1 } else { true }
        }),
        Op::Cast(k) => *k != CastKind::Trunc,
        _ => true,
    }
}

fn is_clean_value(sel: &Selection, v: &Value, need: &HashSet<ValueKey>, natural: &mut HashMap<InstrId, bool>) -> bool {
    let f = &sel.function;
    if v.ty(f) != MType::I8 {
        return true;
    }
    match v {
        Value::Instr(iid) => {
            if need.contains(&ValueKey::Instr(*iid)) { return true; }
            if matches!(f.nodes[iid.0].op, Op::Phi { .. }) { return false; }
            naturally_clean(sel, *iid, need, natural)
        }
        _ => true, // constants, params, undefs, addresses
    }
}

fn naturally_clean(sel: &Selection, iid: InstrId, need: &HashSet<ValueKey>, natural: &mut HashMap<InstrId, bool>) -> bool {
    if let Some(&b) = natural.get(&iid) {
        return b;
    }
    natural.insert(iid, false); // break cycles
    let f = &sel.function;
    let node = &f.nodes[iid.0];
    let r = match &node.op {
        Op::Call { .. } => true,
        Op::Bin(bop) => {
            let a = node.ops[0].clone();
            let b = node.ops[1].clone();
            match bop {
                BinOp::And => is_clean_value(sel, &a, need, natural) || is_clean_value(sel, &b, need, natural),
                BinOp::Or | BinOp::Xor => is_clean_value(sel, &a, need, natural) && is_clean_value(sel, &b, need, natural),
                BinOp::Lshr | BinOp::Udiv | BinOp::Urem => true,
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Shl => {
                    stays_byte(sel, iid) && is_clean_value(sel, &a, need, natural) && is_clean_value(sel, &b, need, natural)
                }
                _ => false,
            }
        }
        Op::Cast(k) => *k == CastKind::Zext,
        _ => false,
    };
    natural.insert(iid, r);
    r
}

/// Calls ArithSelection's `stays_byte`, which uses Ranges (unsigned view).
fn stays_byte(sel: &Selection, iid: InstrId) -> bool {
    arith_selection::stays_byte(sel, iid)
}

// ------------------------------------------------- findYIndexes

/// Indexes that prefer Y: used in a loop where they do not change, while the loop also indexes
/// with something else.
pub fn find_y_indexes(sel: &mut Selection) {
    sel.y_indexes.clear();
    let f_clone = sel.function.clone();
    let loops_found = loops::find(&f_clone);
    for loop_ in &loops_found {
        let mut indexes: HashSet<ValueKey> = HashSet::new();
        for b in &loop_.blocks {
            for iid in &f_clone.blocks[b.0].instrs {
                let node = &f_clone.nodes[iid.0];
                if matches!(node.op, Op::Load { .. } | Op::Store { .. }) {
                    let a = sel.address(&node.ops[0]);
                    if let Some(idx) = &a.index {
                        let t = through_copies(idx, &f_clone);
                        if let Some(k) = ValueKey::of(t) {
                            indexes.insert(k);
                        }
                    }
                }
            }
        }
        if indexes.len() < 2 { continue; }
        for k in indexes {
            let outside = match k {
                ValueKey::Instr(iid) => {
                    f_clone.nodes[iid.0].block.map(|b| !loop_.contains(b)).unwrap_or(true)
                }
                _ => true,
            };
            if outside {
                let is_x_resident = matches!(k, ValueKey::Instr(iid) if sel.x_resident.contains_key(&iid));
                if !is_x_resident {
                    sel.y_indexes.insert(k);
                }
            }
        }
    }
}

// ------------------------------------------------- findXCounters

/// Choose loop values to keep in X: a counter φ compared with constants, used as array index,
/// stepped by a constant.
///
/// Slice 3g note: a faithful but conservative port. The full Java algorithm has more edge
/// cases (same-value entries into two chained loops); this port drops a loop as unsuitable
/// where an edge case is ambiguous.
pub fn find_x_counters(sel: &mut Selection) {
    sel.x_resident.clear();
    sel.x_steps.clear();
    sel.x_blocks.clear();
    sel.x_bounds.clear();
    let f = sel.function.clone();
    // precompute users
    let mut users: HashMap<ValueKey, Vec<InstrId>> = HashMap::new();
    for b in &f.blocks {
        for iid in &b.instrs {
            let node = &f.nodes[iid.0];
            for v in &node.ops {
                if let Some(k) = ValueKey::of(v) {
                    users.entry(k).or_default().push(*iid);
                }
            }
        }
    }
    let all = CountedLoops::find(&f);
    // Track where loops that have X load their start value (block -> value)
    let mut entries: HashMap<BlockId, Value> = HashMap::new();
    for counted in &all {
        let loop_ = &counted.inner;
        // any block already belonging to a chosen X-loop blocks nesting.
        let any_block_claimed = loop_.blocks.iter().any(|b| sel.x_blocks.contains_key(b) || entries.contains_key(b));
        if any_block_claimed { continue; }
        if clobbers_x(sel, loop_) { continue; }
        let head = loop_.head;
        let enters: Vec<BlockId> = f.blocks[head.0].preds.iter().copied().filter(|p| !loop_.contains(*p)).collect();
        if enters.iter().any(|e| sel.x_blocks.contains_key(e)) { continue; }

        // scan each φ of the head
        let mut best: Option<InstrId> = None;
        let mut best_step: Option<InstrId> = None;
        let mut best_c: i64 = 0;
        let mut best_uses: i32 = 0;
        let phis: Vec<InstrId> = f.blocks[head.0].instrs.iter()
            .take_while(|iid| matches!(f.nodes[iid.0].op, Op::Phi { .. }))
            .copied()
            .collect();
        for p in phis {
            let p_ty = f.nodes[p.0].ty;
            if p_ty != MType::I8 && p_ty != MType::I16 { continue; }
            let counter = counted.counter(p);
            let Some(ctr) = counter else { continue };
            let Some(step) = ctr.step() else { continue };
            let p_node = &f.nodes[p.0];
            let Op::Phi { from } = &p_node.op else { continue };
            let mut ok = true;
            for k in 0..from.len() {
                if !loop_.contains(from[k]) {
                    if let Value::Instr(d) = &p_node.ops[k] {
                        if sel.x_resident.contains_key(d) || sel.x_steps.contains_key(d) {
                            ok = false;
                        }
                    }
                }
            }
            let step_block = f.nodes[step.0].block;
            let Some(step_block) = step_block else { continue };
            if !ok { continue; }
            let after = match after_blocks(loop_, step_block, &f) {
                Some(a) => a,
                None => continue,
            };
            if in_inner_loop(step_block, counted, &all) { continue; }
            let c = ctr.c;
            if p_ty == MType::I8 {
                let r = sel.ranges.at_unsigned(&f, &Value::Instr(p), step_block);
                let Some(r) = r else { continue };
                if r.lo + c < 0 || r.hi + c > 0xFF { continue; }
            }
            let index_uses = if other_index(sel, loop_, p, step) {
                -1
            } else {
                uses_fit_x(sel, p, step, loop_, &users, &after)
            };
            if index_uses < 0 { continue; }
            if index_uses <= best_uses && best.is_some() { continue; }
            best = Some(p);
            best_step = Some(step);
            best_c = c;
            best_uses = index_uses;
        }
        // Ensure same-value entries if a block enters two loops.
        if let Some(chosen) = best {
            let chosen_node = &f.nodes[chosen.0];
            let Op::Phi { from } = &chosen_node.op else { continue };
            let mismatch = enters.iter().any(|e| {
                if let Some(prev) = entries.get(e) {
                    let idx = from.iter().position(|b| b == e);
                    match idx {
                        Some(k) => !same_value(prev, &chosen_node.ops[k]),
                        None => true,
                    }
                } else {
                    false
                }
            });
            if mismatch {
                continue;
            }
            if best_uses > 0 {
                let after = after_blocks(loop_, f.nodes[best_step.unwrap().0].block.unwrap(), &f).unwrap_or_default();
                // Repopulate bounds (uses_fit_x has side effects on an accumulator in Java;
                // we re-run to collect them properly).
                let mut bounds_out: Vec<Value> = Vec::new();
                let _ = uses_fit_x_with_bounds(sel, chosen, best_step.unwrap(), loop_, &users, &after, &mut bounds_out);
                for b in bounds_out {
                    if let Some(k) = ValueKey::of(&b) { sel.x_bounds.insert(k); }
                }
                for e in &enters {
                    let idx = from.iter().position(|b| b == e);
                    if let Some(k) = idx {
                        entries.insert(*e, chosen_node.ops[k].clone());
                    }
                }
                sel.x_resident.insert(chosen, best_step.unwrap());
                sel.x_steps.insert(best_step.unwrap(), best_c);
                for b in &loop_.blocks {
                    sel.x_blocks.insert(*b, chosen);
                }
            }
        }
    }
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Const { bits: x, ty: ta, .. }, Value::Const { bits: y, ty: tb, .. }) => x == y && ta == tb,
        _ => Value::same(a, b),
    }
}

fn after_blocks(loop_: &loops::Loop, s: BlockId, f: &Function) -> Option<HashSet<BlockId>> {
    let mut out: HashSet<BlockId> = HashSet::new();
    let term_id = match f.terminator(s) { Some(t) => t, None => return None };
    let mut work: Vec<BlockId> = f.successors_of(term_id);
    while let Some(b) = work.pop() {
        if b == loop_.head || !loop_.contains(b) || !out.insert(b) { continue; }
        if let Some(t) = f.terminator(b) {
            for n in f.successors_of(t) {
                work.push(n);
            }
        }
    }
    if out.contains(&s) { None } else { Some(out) }
}

fn in_inner_loop(b: BlockId, outer: &rust_mir::analysis::counted_loops::Loop, all: &[rust_mir::analysis::counted_loops::Loop]) -> bool {
    for l in all {
        if std::ptr::eq(l, outer) { continue; }
        if outer.inner.contains(l.inner.head) && l.inner.contains(b) {
            return true;
        }
    }
    false
}

fn clobbers_x(sel: &Selection, loop_: &loops::Loop) -> bool {
    let f = &sel.function;
    for b in &loop_.blocks {
        for iid in &f.blocks[b.0].instrs {
            let node = &f.nodes[iid.0];
            let bad = match &node.op {
                Op::Call { .. } => true,
                Op::Copy { size } => memory_selection::moves(sel, &node.ops[0], &node.ops[1], *size),
                Op::Bin(bop) => {
                    let two = words(node.ty) == 2;
                    match bop {
                        BinOp::Mul => two
                            || !(matches!(&node.ops[0], Value::Const { .. }) || matches!(&node.ops[1], Value::Const { .. })),
                        BinOp::Udiv | BinOp::Urem | BinOp::Sdiv | BinOp::Srem => true,
                        BinOp::Shl | BinOp::Lshr | BinOp::Ashr => {
                            two || !arith_selection::unrolled(node)
                        }
                        _ => false,
                    }
                }
                Op::Cast(k) => *k == CastKind::Sext && words(node.ty) == 2,
                Op::Ret => !node.ops.is_empty() && words(node.ops[0].ty(f)) == 2,
                _ => false,
            };
            if bad { return true; }
        }
    }
    false
}

fn other_index(sel: &Selection, loop_: &loops::Loop, v: InstrId, step: InstrId) -> bool {
    let f_clone = sel.function.clone();
    for b in &loop_.blocks {
        for iid in &f_clone.blocks[b.0].instrs {
            let node = &f_clone.nodes[iid.0];
            if !matches!(node.op, Op::Load { .. } | Op::Store { .. }) { continue; }
            let a = sel.layout.address(&sel.function, &sel.ranges, &node.ops[0]);
            let base = a.base.clone();
            let offset = a.offset;
            let fixed = sel.fixed(&base, offset);
            let index = a.index.as_ref().map(|x| through_copies(x, &f_clone).clone());
            if let (Some(f_mem), Some(index_v)) = (fixed, index) {
                let is_v = matches!(index_v, Value::Instr(ref iid) if *iid == v || *iid == step);
                if !is_v {
                    let via_y = f_mem.width != crate::lir::Width::Dp
                        && f_mem.width != crate::lir::Width::Long
                        && !matches!(&node.op, Op::Store { .. } if matches!(&node.ops[1], Value::Const { bits: 0, .. }));
                    if !via_y {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn uses_fit_x(
    sel: &Selection,
    v: InstrId,
    step: InstrId,
    loop_: &loops::Loop,
    users: &HashMap<ValueKey, Vec<InstrId>>,
    after: &HashSet<BlockId>,
) -> i32 {
    let mut ignored: Vec<Value> = Vec::new();
    uses_fit_x_with_bounds(sel, v, step, loop_, users, after, &mut ignored)
}

fn uses_fit_x_with_bounds(
    sel: &Selection,
    v: InstrId,
    step: InstrId,
    loop_: &loops::Loop,
    users: &HashMap<ValueKey, Vec<InstrId>>,
    after: &HashSet<BlockId>,
    bounds: &mut Vec<Value>,
) -> i32 {
    bounds.clear();
    let f = &sel.function;
    let mut indexes = 0i32;
    for x in [v, step] {
        let mut work: Vec<InstrId> = users.get(&ValueKey::Instr(x)).cloned().unwrap_or_default();
        let mut n = 0;
        while n < work.len() {
            let u = work[n];
            n += 1;
            let u_block = match f.nodes[u.0].block { Some(b) => b, None => return -1 };
            if !loop_.contains(u_block) { return -1; }
            // the step itself, and the stepped value on the way back
            if (x == v && u == step) || (x == step && u == v) { continue; }
            if x == v && is_after(u, step, after, f) { return -1; }
            let u_node = &f.nodes[u.0];
            match &u_node.op {
                Op::Cast(CastKind::Zext) if frame_layout::transparent(f, u) && u_node.ty == MType::I16 => {
                    if let Some(w) = users.get(&ValueKey::Instr(u)) {
                        work.extend(w.iter().copied());
                    }
                }
                Op::Cmp(pred) if sel.fused.contains(&u) => {
                    let op0 = through_copies(&u_node.ops[0], f);
                    let x_is_cmp0 = matches!(op0, Value::Instr(iid) if *iid == x);
                    let op1 = &u_node.ops[1];
                    if !x_is_cmp0 { return -1; }
                    let simple_pred = matches!(pred, Pred::Eq | Pred::Ne | Pred::Ult | Pred::Uge);
                    let signed_zero = matches!(pred, Pred::Slt | Pred::Sge)
                        && f.nodes[x.0].ty == MType::I16
                        && matches!(op1, Value::Const { bits: 0, .. });
                    let const_bound = matches!(op1, Value::Const { .. });
                    if const_bound && (simple_pred || signed_zero) {
                        // ok
                    } else if simple_pred && place_bound(sel, op1, x, loop_) {
                        bounds.push(op1.clone());
                    } else {
                        return -1;
                    }
                }
                Op::Bin(BinOp::Add) if sel.folded.contains(&u) => {
                    if let Some(w) = users.get(&ValueKey::Instr(u)) {
                        work.extend(w.iter().copied());
                    }
                }
                Op::PtrAdd if sel.folded.contains(&u) && sel.layout.indexable(f, &sel.ranges, u) => {
                    let idx = sel.layout.index_of(f, &sel.ranges, u);
                    let idx_t = through_copies(&idx, f);
                    let idx_is_x = matches!(idx_t, Value::Instr(iid) if *iid == x);
                    let base_is_x = matches!(&u_node.ops[0], Value::Instr(iid) if *iid == x);
                    if idx_is_x && !base_is_x {
                        let bad = if x == v {
                            used_after(&Value::Instr(u), step, users, after, f)
                        } else {
                            leaves_round(&Value::Instr(u), users, f)
                        };
                        if bad { return -1; }
                        indexes += 1;
                    } else {
                        return -1;
                    }
                }
                _ => return -1,
            }
        }
    }
    indexes
}

fn is_after(u: InstrId, step: InstrId, after: &HashSet<BlockId>, f: &Function) -> bool {
    let u_block = f.nodes[u.0].block;
    let s_block = f.nodes[step.0].block;
    if u_block == s_block {
        let Some(sb) = s_block else { return false };
        let instrs = &f.blocks[sb.0].instrs;
        let ui = instrs.iter().position(|x| *x == u);
        let si = instrs.iter().position(|x| *x == step);
        matches!((ui, si), (Some(a), Some(b)) if a > b)
    } else {
        u_block.map(|b| after.contains(&b)).unwrap_or(false)
    }
}

fn used_after(addr: &Value, step: InstrId, users: &HashMap<ValueKey, Vec<InstrId>>, after: &HashSet<BlockId>, f: &Function) -> bool {
    let Some(k) = ValueKey::of(addr) else { return false };
    let mut work: Vec<InstrId> = users.get(&k).cloned().unwrap_or_default();
    let mut n = 0;
    while n < work.len() {
        let u = work[n]; n += 1;
        if is_after(u, step, after, f) { return true; }
        let u_op = &f.nodes[u.0].op;
        if matches!(u_op, Op::PtrAdd | Op::Copy { .. }) {
            if let Some(w) = users.get(&ValueKey::Instr(u)) { work.extend(w.iter().copied()); }
        }
    }
    false
}

fn leaves_round(addr: &Value, users: &HashMap<ValueKey, Vec<InstrId>>, f: &Function) -> bool {
    let Some(k) = ValueKey::of(addr) else { return false };
    let mut work: Vec<InstrId> = users.get(&k).cloned().unwrap_or_default();
    let mut n = 0;
    while n < work.len() {
        let u = work[n]; n += 1;
        if matches!(f.nodes[u.0].op, Op::Phi { .. }) { return true; }
        if matches!(f.nodes[u.0].op, Op::PtrAdd | Op::Copy { .. }) {
            if let Some(w) = users.get(&ValueKey::Instr(u)) { work.extend(w.iter().copied()); }
        }
    }
    false
}

fn place_bound(sel: &Selection, b: &Value, x: InstrId, loop_: &loops::Loop) -> bool {
    let f = &sel.function;
    let x_ty = f.nodes[x.0].ty;
    let b_ty = b.ty(f);
    if x_ty != MType::I16 || b_ty != MType::I16 || matches!(b, Value::Const { .. }) {
        return false;
    }
    // zero-extension transparent case
    if let Value::Instr(zid) = b {
        let zn = &f.nodes[zid.0];
        if let Op::Cast(CastKind::Zext) = &zn.op {
            if frame_layout::transparent(f, *zid) {
                let src = &zn.ops[0];
                if let Value::Instr(d) = src {
                    let in_loop = f.nodes[d.0].block.map(|b| loop_.contains(b)).unwrap_or(false);
                    let ok = !in_loop && !sel.x_resident.contains_key(d)
                        && !sel.x_steps.contains_key(d)
                        && !sel.folded.contains(d) && !sel.fused.contains(d);
                    if ok { return true; }
                    return false;
                }
                return matches!(src, Value::Param(_));
            }
        }
    }
    match b {
        Value::Instr(d) => {
            let in_loop = f.nodes[d.0].block.map(|bb| loop_.contains(bb)).unwrap_or(false);
            !in_loop && !sel.x_resident.contains_key(d)
                && !sel.x_steps.contains_key(d)
                && !sel.folded.contains(d) && !sel.fused.contains(d)
        }
        Value::Param(_) => true,
        _ => false,
    }
}

// ------------------------------------------------- high-level driver

/// Run every analysis in the order Java's `MirCodeGen.layout + function` runs them.
pub fn plan(sel: &mut Selection) {
    find_forwards(sel);
    find_masks(sel);
    find_y_indexes(sel);
    find_x_counters(sel);
}

// ------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::frame_layout::FrameLayout;
    use crate::backend::selection::Selection;
    use dampf_rs::source::SourcePos;
    use rust_mir::mir::{BlockId, Instr};

    fn pos() -> SourcePos { SourcePos::new(std::rc::Rc::new("t.c".to_string()), 1, 1) }

    fn fresh_fn(name: &str) -> Function {
        let mut f = Function::new(name.to_string(), MType::I16, Some(pos()));
        f.new_block(Some("entry"));
        f
    }

    fn mk(function: Function) -> Selection {
        let ranges = rust_mir::analysis::ranges::Ranges::analyze(&function);
        let layout = FrameLayout::new(&function, &ranges);
        let mut s = Selection::new(function, ranges, layout);
        for (k, v) in s.layout.offset.clone() { s.place.insert(k, v); }
        for (k, v) in s.layout.incoming.clone() { s.incoming.insert(k, v); }
        s
    }

    #[test]
    fn find_forwards_captures_add_then_ret() {
        // function test() { %a = add %p, %q; ret %a }
        let mut f = fresh_fn("t");
        let p = f.add_param("p".into(), MType::I16);
        let q = f.add_param("q".into(), MType::I16);
        let add = f.add(BlockId(0), Instr {
            op: Op::Bin(BinOp::Add), ty: MType::I16,
            ops: vec![Value::Param(p), Value::Param(q)],
            pos: pos(), block: Some(BlockId(0)),
        });
        f.add(BlockId(0), Instr {
            op: Op::Ret, ty: MType::Void, ops: vec![Value::Instr(add)],
            pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        find_forwards(&mut s);
        assert!(s.forward.contains(&add), "add -> ret should forward A");
    }

    #[test]
    fn find_forwards_add_before_compatible_store_forwards() {
        // function with: add (not followed by read into A) — should not forward.
        let mut f = fresh_fn("t");
        let p = f.add_param("p".into(), MType::I16);
        let add = f.add(BlockId(0), Instr {
            op: Op::Bin(BinOp::Add), ty: MType::I16,
            ops: vec![Value::Param(p), Value::constant(MType::I16, 1)],
            pos: pos(), block: Some(BlockId(0)),
        });
        // store @g, add
        let store = f.add(BlockId(0), Instr {
            op: Op::Store { is_volatile: false }, ty: MType::Void,
            ops: vec![Value::GlobalAddr("_g".into()), Value::Instr(add)],
            pos: pos(), block: Some(BlockId(0)),
        });
        let _ = store;
        f.add(BlockId(0), Instr {
            op: Op::Ret, ty: MType::Void, ops: vec![],
            pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        find_forwards(&mut s);
        assert!(s.forward.contains(&add), "add followed by compatible store should forward (i16, address at direct page)");
    }

    #[test]
    fn find_masks_marks_shift_count_source() {
        // %a = add i8 %p, %q; %b = shl i8 %x, %a  -> `a` needs clean high byte because it's
        // a shift count (k == 1 in SHL case).
        let mut f = fresh_fn("t");
        let p = f.add_param("p".into(), MType::I8);
        let q = f.add_param("q".into(), MType::I8);
        let x = f.add_param("x".into(), MType::I8);
        let a = f.add(BlockId(0), Instr {
            op: Op::Bin(BinOp::Add), ty: MType::I8,
            ops: vec![Value::Param(p), Value::Param(q)],
            pos: pos(), block: Some(BlockId(0)),
        });
        let _shift = f.add(BlockId(0), Instr {
            op: Op::Bin(BinOp::Shl), ty: MType::I8,
            ops: vec![Value::Param(x), Value::Instr(a)],
            pos: pos(), block: Some(BlockId(0)),
        });
        f.add(BlockId(0), Instr {
            op: Op::Ret, ty: MType::Void, ops: vec![], pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        find_masks(&mut s);
        assert!(s.clean.contains(&ValueKey::Instr(a)), "shift count must be in need-clean set");
    }

    #[test]
    fn find_y_indexes_empty_when_no_loop() {
        let mut f = fresh_fn("t");
        f.add(BlockId(0), Instr {
            op: Op::Ret, ty: MType::Void, ops: vec![], pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        find_y_indexes(&mut s);
        assert!(s.y_indexes.is_empty());
    }

    #[test]
    fn find_x_counters_empty_when_no_counted_loop() {
        let mut f = fresh_fn("t");
        f.add(BlockId(0), Instr {
            op: Op::Ret, ty: MType::Void, ops: vec![], pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        find_x_counters(&mut s);
        assert!(s.x_resident.is_empty());
        assert!(s.x_steps.is_empty());
    }
}
