//! Induction variables. Direct port of `dampf.mir.Induction`.
//!
//! In a loop whose counter i grows by a constant c per round ([`crate::analysis::counted_loops`]),
//! a value `a * i + b` computed from it (an affine value: the zero extension of a byte
//! counter, `+ b`, `* F`, `<< s`, sums of such values; b a constant or a value from outside the
//! loop) becomes a variable of its own that starts at the same expression on the start value
//! and grows by `a * c`: an addition per round instead of the arithmetic.
//!
//! New induction variables carry `phi_known` (Java's `Instr.Phi#known`): the signed range
//! of `a * i + b` in the loop head, as reconstructed through [`Affine::range_of`]. Twins
//! merges the known ranges of its two counters; a shared derived variable joins the ranges
//! of its leaves (so the loop's indexed addressing can rely on it).
//!
//! The pass runs in three stages, driven by `run`: twins (merge duplicate counters), reduce
//! (build derived variables for every leaf a counter feeds), and move-test (shift the loop
//! test from an 8-bit counter to its 16-bit sibling).

use crate::analysis::counted_loops::{self, CountedLoops};
use crate::analysis::ranges::{self, Range, Ranges};
use crate::cfg;
use crate::mir::*;
use dampf_rs::source::SourcePos;
use std::collections::{HashMap, HashSet};

/// Runs Induction on `f`. Returns whether anything was rewritten.
pub fn run(f: &mut Function) -> bool {
    let ranges = Ranges::analyze(f);
    let loops = CountedLoops::find(f);
    let users = users_live(f);
    let mut replaced: HashMap<InstrId, Value> = HashMap::new();

    if twins(f, &loops, &mut replaced) {
        cfg::replace_uses(f, &replaced);
        return true; // users have changed: the rest in the next run
    }

    let idom = cfg::idoms(f);
    // Collect reduce candidates up front (loop index + counter index), so `f` stays
    // borrowable while reduce runs.
    let mut candidates: Vec<(usize, usize)> = Vec::new();
    for (li, l) in loops.iter().enumerate() {
        for (ki, k) in l.counters.iter().enumerate() {
            let phi_id = k.phi;
            let step_id = match k.step() {
                Some(s) => s,
                None => continue,
            };
            let phi_ty = f.nodes[phi_id.0].ty;
            if phi_ty != MType::I8 && phi_ty != MType::I16 {
                continue;
            }
            if phi_ty == MType::I8 && !stays_in_byte(f, phi_id, step_id, k.c, &ranges) {
                continue;
            }
            if replaced.contains_key(&phi_id) || replaced.contains_key(&step_id) {
                continue;
            }
            candidates.push((li, ki));
        }
    }
    for (li, ki) in candidates {
        reduce(f, &loops, li, ki, &users, &ranges, &idom, &mut replaced);
    }

    if replaced.is_empty() {
        // The loop tests move only once the variables are made and the products gone.
        let head_ids: Vec<BlockId> = (0..f.blocks.len()).map(BlockId).collect();
        for h in head_ids {
            let phis: Vec<InstrId> = f.blocks[h.0]
                .instrs
                .iter()
                .copied()
                .take_while(|iid| matches!(f.nodes[iid.0].op, Op::Phi { .. }))
                .collect();
            for phi in phis {
                let ty = f.nodes[phi.0].ty;
                if ty != MType::I8 {
                    continue;
                }
                let c_and_step: Option<(i64, InstrId)> = {
                    let l = counted_loops::CountedLoops::at(&loops, h);
                    l.and_then(|l| l.counter(phi))
                        .and_then(|k| k.step().map(|s| (k.c, s)))
                };
                if let Some((c, step)) = c_and_step {
                    if stays_in_byte(f, phi, step, c, &ranges) {
                        move_test(f, phi, h, step, c, &users, &mut replaced);
                    }
                }
            }
        }
    }
    cfg::replace_uses(f, &replaced);
    !replaced.is_empty()
}

// ---------------------------------------------------------------- twins

/// Two counters of one loop with the same type, step and start values hold the same value in
/// every round: the second is replaced by the first. Returns whether any went.
fn twins(
    f: &mut Function,
    loops: &[counted_loops::Loop],
    replaced: &mut HashMap<InstrId, Value>,
) -> bool {
    for l in loops {
        let ks = &l.counters;
        for x in 0..ks.len() {
            for y in (x + 1)..ks.len() {
                let p = ks[x].phi;
                let q = ks[y].phi;
                if replaced.contains_key(&p) || replaced.contains_key(&q) {
                    continue;
                }
                let pt = f.nodes[p.0].ty;
                let qt = f.nodes[q.0].ty;
                if pt != qt || ks[x].c != ks[y].c {
                    continue;
                }
                if !same_starts(f, p, q, l) {
                    continue;
                }
                replaced.insert(q, Value::Instr(p));
                // The replaced counter's known range tightens the surviving one.
                if let Some(q_known) = f.phi_known.get(&q).copied() {
                    let p_known = f.phi_known.get(&p).copied();
                    let merged = match p_known {
                        None => q_known,
                        Some(pk) => pk.meet(&q_known).unwrap_or(pk),
                    };
                    f.phi_known.insert(p, merged);
                }
            }
        }
    }
    !replaced.is_empty()
}

fn same_starts(f: &Function, p: InstrId, q: InstrId, l: &counted_loops::Loop) -> bool {
    let (p_from, p_ops): (&Vec<BlockId>, &Vec<Value>) = match &f.nodes[p.0].op {
        Op::Phi { from } => (from, &f.nodes[p.0].ops),
        _ => return false,
    };
    let (q_from, q_ops): (&Vec<BlockId>, &Vec<Value>) = match &f.nodes[q.0].op {
        Op::Phi { from } => (from, &f.nodes[q.0].ops),
        _ => return false,
    };
    let in_loop: HashSet<BlockId> = l.blocks().iter().copied().collect();
    for n in 0..p_from.len() {
        let from = p_from[n];
        if in_loop.contains(&from) {
            continue;
        }
        let m = match q_from.iter().position(|b| *b == from) {
            Some(i) => i,
            None => return false,
        };
        // Java also checks p.from.indexOf(from) == n (unique match); the ports do the same.
        if p_from.iter().position(|b| *b == from) != Some(n) {
            return false;
        }
        let a = &p_ops[n];
        let b = &q_ops[m];
        if !Value::same(a, b) {
            match (a, b) {
                (Value::Const { bits: ba, .. }, Value::Const { bits: bb, .. }) if ba == bb => {}
                _ => return false,
            }
        }
    }
    true
}

// ---------------------------------------------------------------- live users

/// For every instruction, its live users (only instructions kept by DCE).
fn users_live(f: &Function) -> HashMap<InstrId, Vec<InstrId>> {
    let mut live: HashSet<InstrId> = HashSet::new();
    let mut work: Vec<InstrId> = Vec::new();
    for b in &f.blocks {
        for iid in &b.instrs {
            let n = &f.nodes[iid.0];
            if n.op.is_terminator() || crate::dead_code::has_effect(n) {
                if live.insert(*iid) {
                    work.push(*iid);
                }
            }
        }
    }
    while let Some(iid) = work.pop() {
        for v in f.nodes[iid.0].ops.clone() {
            if let Value::Instr(d) = v {
                if live.insert(d) {
                    work.push(d);
                }
            }
        }
    }
    let mut users: HashMap<InstrId, Vec<InstrId>> = HashMap::new();
    for b in &f.blocks {
        for iid in &b.instrs {
            if !live.contains(iid) {
                continue;
            }
            for v in &f.nodes[iid.0].ops {
                if let Value::Instr(d) = v {
                    users.entry(*d).or_default().push(*iid);
                }
            }
        }
    }
    users
}

// ---------------------------------------------------------------- moveTest

/// `i < N` with `o = zext(i) * F` a sibling 16-bit counter becomes `o < N * F`.
fn move_test(
    f: &mut Function,
    phi: InstrId,
    h: BlockId,
    step: InstrId,
    c: i64,
    users: &HashMap<InstrId, Vec<InstrId>>,
    replaced: &mut HashMap<InstrId, Value>,
) {
    let empty: Vec<InstrId> = Vec::new();
    let test = {
        let mut found: Option<InstrId> = None;
        let mut ok = true;
        for u in users.get(&phi).unwrap_or(&empty) {
            if *u == step {
                continue;
            }
            let n = &f.nodes[u.0];
            let cmp_ok = matches!(n.op, Op::Cmp(_));
            let right_hand_const = n.ops.len() == 2
                && matches!(n.ops[1], Value::Const { .. })
                && Value::same(&n.ops[0], &Value::Instr(phi));
            let pred_ok = if let Op::Cmp(p) = n.op {
                matches!(
                    p,
                    Pred::Eq | Pred::Ne | Pred::Ult | Pred::Ule | Pred::Ugt | Pred::Uge
                )
            } else {
                false
            };
            if found.is_none() && cmp_ok && right_hand_const && pred_ok {
                found = Some(*u);
                continue;
            }
            ok = false;
            break;
        }
        if !ok {
            return;
        }
        match found {
            Some(t) => t,
            None => return,
        }
    };
    // step is used only by i (back-edge) and nothing else.
    for u in users.get(&step).unwrap_or(&empty) {
        if *u != phi {
            return;
        }
    }

    let phis: Vec<InstrId> = f.blocks[h.0]
        .instrs
        .iter()
        .copied()
        .take_while(|iid| matches!(f.nodes[iid.0].op, Op::Phi { .. }))
        .collect();
    for o_phi in phis {
        if o_phi == phi {
            continue;
        }
        if f.nodes[o_phi.0].ty != MType::I16 {
            continue;
        }
        let factor = factor_of_outer(f, phi, o_phi, c);
        if factor > 0 {
            let test_node = &f.nodes[test.0];
            let n_bits = match &test_node.ops[1] {
                Value::Const { bits, .. } => *bits & 0xFF,
                _ => return,
            };
            let pos = test_node.pos.clone();
            let pred = if let Op::Cmp(p) = test_node.op {
                p
            } else {
                return;
            };
            let cmp = Instr {
                op: Op::Cmp(pred),
                ty: MType::I1,
                ops: vec![
                    Value::Instr(o_phi),
                    Value::Const { ty: MType::I16, bits: n_bits * factor },
                ],
                pos,
                block: None,
            };
            let new_id = f.insert_before(test, cmp);
            replaced.insert(test, Value::Instr(new_id));
            return;
        }
    }
}

/// F if o = zext(i) * F with `0 < F, F * 255 <= 0xFFFF`, read off o's start and step; else 0.
fn factor_of_outer(f: &Function, i_phi: InstrId, o_phi: InstrId, c: i64) -> i64 {
    let i_phi_node = &f.nodes[i_phi.0];
    let o_phi_node = &f.nodes[o_phi.0];
    let (i_from, i_ops) = match &i_phi_node.op {
        Op::Phi { from } => (from, &i_phi_node.ops),
        _ => return 0,
    };
    let (o_from, o_ops) = match &o_phi_node.op {
        Op::Phi { from } => (from, &o_phi_node.ops),
        _ => return 0,
    };
    let mut factor: i64 = 0;
    for k in 0..i_from.len() {
        let ko = match o_from.iter().position(|b| *b == i_from[k]) {
            Some(i) => i,
            None => return 0,
        };
        let vi = &i_ops[k];
        let vo = &o_ops[ko];
        // d = the Add's constant operand if vo is `o + const` or `const + o`.
        let d: Option<i64> = if let Value::Instr(iid) = vo {
            let s = &f.nodes[iid.0];
            if matches!(s.op, Op::Bin(BinOp::Add)) {
                let o_self = Value::Instr(o_phi);
                if Value::same(&s.ops[0], &o_self) {
                    if let Value::Const { bits, .. } = s.ops[1] { Some(bits) } else { None }
                } else if Value::same(&s.ops[1], &o_self) {
                    if let Value::Const { bits, .. } = s.ops[0] { Some(bits) } else { None }
                } else { None }
            } else { None }
        } else { None };
        let f_here: i64 = if let Some(d) = d {
            // Back edge: vi is `i + c` (through some Bin), vo is `o + a*F` (constant).
            let is_back_edge = if let Value::Instr(iid) = vi {
                let si = &f.nodes[iid.0];
                if let Op::Bin(_) = si.op {
                    let i_self = Value::Instr(i_phi);
                    Value::same(&si.ops[0], &i_self) || Value::same(&si.ops[1], &i_self)
                } else { false }
            } else { false };
            if !is_back_edge {
                return 0;
            }
            let ds = MType::I16.signed(d);
            if c == 0 || ds % c != 0 {
                return 0;
            }
            ds / c
        } else if let (Value::Const { bits: k0, .. }, Value::Const { bits: o0, .. }) = (vi, vo) {
            let u = *k0 & 0xFF;
            if u == 0 {
                if *o0 != 0 {
                    return 0;
                }
                continue; // says nothing about F
            }
            if *o0 % u != 0 {
                return 0;
            }
            *o0 / u
        } else if let Value::Instr(iid) = vo {
            let m = &f.nodes[iid.0];
            if matches!(m.op, Op::Bin(BinOp::Mul)) {
                if let Value::Const { bits: fk, .. } = m.ops[1] {
                    if let Value::Instr(zid) = m.ops[0] {
                        let z = &f.nodes[zid.0];
                        if matches!(z.op, Op::Cast(CastKind::Zext)) && Value::same(&z.ops[0], vi) {
                            fk
                        } else { return 0; }
                    } else { return 0; }
                } else { return 0; }
            } else { return 0; }
        } else {
            return 0;
        };
        if f_here <= 0 || f_here * 0xFF > 0xFFFF || (factor != 0 && f_here != factor) {
            return 0;
        }
        factor = f_here;
    }
    factor
}

/// An 8-bit counter does not wrap when it steps.
fn stays_in_byte(f: &Function, phi: InstrId, step: InstrId, c: i64, ranges: &Ranges) -> bool {
    let step_block = match f.nodes[step.0].block {
        Some(b) => b,
        None => return false,
    };
    let r = ranges.at_unsigned(f, &Value::Instr(phi), step_block);
    match r {
        Some(r) => r.lo + c >= 0 && r.hi + c <= 0xFF,
        None => false,
    }
}

// ---------------------------------------------------------------- Affine

/// Every affine value of counter `i` in its loop.
struct Affine {
    i: InstrId,
    step: InstrId,
    /// Blocks of the loop.
    loop_blocks: HashSet<BlockId>,
    /// Factor `a` for every affine value but `i`.
    a: Vec<(InstrId, i64)>, // insertion-ordered
    a_map: HashMap<InstrId, i64>,
    leaves: Vec<InstrId>,
    others: bool,
    test: Option<InstrId>,
    test_reads: Option<InstrId>,
}

impl Affine {
    fn new(
        f: &Function,
        i: InstrId,
        step: InstrId,
        loop_blocks: HashSet<BlockId>,
        users: &HashMap<InstrId, Vec<InstrId>>,
        test: Option<InstrId>,
    ) -> Self {
        let mut af = Affine {
            i,
            step,
            loop_blocks,
            a: Vec::new(),
            a_map: HashMap::new(),
            leaves: Vec::new(),
            others: false,
            test,
            test_reads: None,
        };
        af.find(f, users);
        af
    }

    fn affine_v(&self, v: &Value) -> bool {
        match v {
            Value::Instr(iid) => *iid == self.i || self.a_map.contains_key(iid),
            _ => false,
        }
    }

    fn factor_v(&self, v: &Value) -> i64 {
        match v {
            Value::Instr(iid) if *iid == self.i => 1,
            Value::Instr(iid) => *self.a_map.get(iid).expect("not affine"),
            _ => panic!("not an instr"),
        }
    }

    fn outside(&self, f: &Function, v: &Value) -> bool {
        match v {
            Value::Instr(iid) => match f.nodes[iid.0].block {
                Some(b) => !self.loop_blocks.contains(&b),
                None => true,
            },
            _ => true,
        }
    }

    fn factor_of(&self, f: &Function, u: InstrId) -> Option<i64> {
        let block = f.nodes[u.0].block?;
        if !self.loop_blocks.contains(&block) {
            return None;
        }
        if u == self.step {
            return Some(1);
        }
        let n = &f.nodes[u.0];
        if let Op::Cast(CastKind::Zext) = n.op {
            if n.ty == MType::I16 && n.ops[0].ty(f) == MType::I8 {
                if let Value::Instr(src) = &n.ops[0] {
                    if *src == self.i || *src == self.step {
                        return Some(1);
                    }
                }
            }
            return None;
        }
        let bop = match &n.op {
            Op::Bin(b) => *b,
            _ => return None,
        };
        if n.ty != MType::I16 {
            return None;
        }
        let x = &n.ops[0];
        let y = &n.ops[1];
        match bop {
            BinOp::Add => {
                if self.affine_v(x) && self.affine_v(y) {
                    Some(self.factor_v(x) + self.factor_v(y))
                } else if self.affine_v(x) && (matches!(y, Value::Const { .. }) || self.outside(f, y)) {
                    Some(self.factor_v(x))
                } else if self.affine_v(y) && (matches!(x, Value::Const { .. }) || self.outside(f, x)) {
                    Some(self.factor_v(y))
                } else {
                    None
                }
            }
            BinOp::Mul => {
                if self.affine_v(x) {
                    if let Value::Const { bits, .. } = y {
                        return Some(self.factor_v(x) * MType::I16.signed(*bits));
                    }
                }
                if self.affine_v(y) {
                    if let Value::Const { bits, .. } = x {
                        return Some(self.factor_v(y) * MType::I16.signed(*bits));
                    }
                }
                None
            }
            BinOp::Shl => {
                if self.affine_v(x) {
                    if let Value::Const { bits, .. } = y {
                        if *bits >= 0 && *bits < 16 {
                            return Some(self.factor_v(x) << bits);
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }

    fn find(&mut self, f: &Function, users: &HashMap<InstrId, Vec<InstrId>>) {
        let mut grew = true;
        while grew {
            grew = false;
            let known_now: Vec<InstrId> = std::iter::once(self.i)
                .chain(self.a.iter().map(|(iid, _)| *iid))
                .collect();
            for x in known_now {
                let empty: Vec<InstrId> = Vec::new();
                for u in users.get(&x).unwrap_or(&empty) {
                    if *u == self.i || self.test == Some(*u) || self.a_map.contains_key(u) {
                        continue;
                    }
                    if let Some(fac) = self.factor_of(f, *u) {
                        self.a.push((*u, fac));
                        self.a_map.insert(*u, fac);
                        grew = true;
                    }
                }
            }
        }
        // Now classify readers.
        let known_now: Vec<InstrId> = std::iter::once(self.i)
            .chain(self.a.iter().map(|(iid, _)| *iid))
            .collect();
        for x in known_now {
            let mut read = false;
            let empty: Vec<InstrId> = Vec::new();
            for u in users.get(&x).unwrap_or(&empty) {
                if (*u == self.i && x == self.step) || self.a_map.contains_key(u) {
                    continue;
                }
                if self.test == Some(*u)
                    && (x == self.i || x == self.step || matches!(f.nodes[x.0].op, Op::Cast(_)))
                {
                    self.test_reads = Some(x);
                    continue;
                }
                read = true;
            }
            if read {
                if x == self.i || x == self.step {
                    self.others = true;
                } else {
                    self.leaves.push(x);
                }
            }
        }
    }

    /// Key equal for leaves computing the same thing.
    fn key(&self, f: &Function, v: &Value) -> String {
        if let Value::Instr(iid) = v {
            if *iid == self.i {
                return "i".to_string();
            }
        }
        if !self.affine_v(v) {
            return match v {
                Value::Const { bits, .. } => format!("#{}", bits),
                Value::Instr(iid) => format!("@{}", iid.0),
                Value::Param(p) => format!("P{}", p.0),
                Value::GlobalAddr(s) => format!("G{}", s),
                Value::SlotAddr(s) => format!("S{}", s.0),
                Value::Undef(t) => format!("U{}", t),
            };
        }
        let iid = if let Value::Instr(iid) = v { *iid } else { unreachable!() };
        let n = &f.nodes[iid.0];
        let head = match &n.op {
            Op::Bin(b) => format!("{:?}", b).to_uppercase(),
            Op::Cast(CastKind::Zext) => "ZEXT".to_string(),
            _ => "?".to_string(),
        };
        let mut sb = String::new();
        sb.push_str(&head);
        sb.push('(');
        for o in &n.ops {
            sb.push_str(&self.key(f, o));
            sb.push(',');
        }
        sb.push(')');
        sb
    }

    /// Leaf (or any affine value) `v` with `i` replaced by `n`, computed at the end of `at`.
    fn clone_val(
        &self,
        f: &mut Function,
        v: &Value,
        n: &Value,
        wide: bool,
        at: BlockId,
        pos: &SourcePos,
        memo: &mut HashMap<InstrId, Value>,
    ) -> Value {
        if !self.affine_v(v) {
            return v.clone();
        }
        let iid = if let Value::Instr(iid) = v { *iid } else { unreachable!() };
        if let Some(k) = memo.get(&iid) {
            return k.clone();
        }
        let out: Value;
        if iid == self.i {
            out = n.clone();
        } else if let Op::Cast(CastKind::Zext) = f.nodes[iid.0].op {
            let op0 = f.nodes[iid.0].ops[0].clone();
            if wide {
                out = self.clone_val(f, &op0, n, true, at, pos, memo);
            } else {
                let inner = self.clone_val(f, &op0, n, false, at, pos, memo);
                out = zext_at(f, &inner, at, pos);
            }
        } else {
            let (bop, ops0, ops1, bty) = match &f.nodes[iid.0].op {
                Op::Bin(b) => (*b, f.nodes[iid.0].ops[0].clone(), f.nodes[iid.0].ops[1].clone(), f.nodes[iid.0].ty),
                _ => unreachable!("affine must be Cast(Zext) or Bin"),
            };
            let x = self.clone_val(f, &ops0, n, wide, at, pos, memo);
            let mut y = self.clone_val(f, &ops1, n, wide, at, pos, memo);
            let t = if wide && iid == self.step { MType::I16 } else { bty };
            if wide && iid == self.step {
                if let Value::Const { bits, .. } = y {
                    y = Value::Const {
                        ty: MType::I16,
                        bits: MType::I16.wrap(t.signed(bty.signed(bits))),
                    };
                }
            }
            let folded: Option<Value> = match (&x, &y) {
                (Value::Const { bits: xb, .. }, Value::Const { bits: yb, .. }) => Some(Value::Const {
                    ty: t,
                    bits: t.wrap(fold_bin(bop, *xb, *yb)),
                }),
                _ => None,
            };
            if let Some(f_val) = folded {
                out = f_val;
            } else {
                let instr = Instr {
                    op: Op::Bin(bop),
                    ty: t,
                    ops: vec![x, y],
                    pos: pos.clone(),
                    block: None,
                };
                let new_id = ins_before_term(f, at, instr);
                out = Value::Instr(new_id);
            }
        }
        memo.insert(iid, out.clone());
        out
    }

    /// Signed range of `v` in the loop head, from the counter's range there; `None` if unknown.
    fn range_of(&self, f: &Function, v: &Value, ri: Range, ranges: &Ranges, h: BlockId) -> Option<Range> {
        if let Value::Instr(iid) = v {
            if *iid == self.i {
                return Some(ri);
            }
        }
        if !self.affine_v(v) {
            return ranges.at(f, v, h);
        }
        let iid = if let Value::Instr(iid) = v { *iid } else { unreachable!() };
        if let Op::Cast(CastKind::Zext) = f.nodes[iid.0].op {
            let op0 = f.nodes[iid.0].ops[0].clone();
            return self.range_of(f, &op0, ri, ranges, h);
        }
        let (bop, ops0, ops1) = match &f.nodes[iid.0].op {
            Op::Bin(b) => (*b, f.nodes[iid.0].ops[0].clone(), f.nodes[iid.0].ops[1].clone()),
            _ => return None,
        };
        let x = self.range_of(f, &ops0, ri, ranges, h)?;
        let y = self.range_of(f, &ops1, ri, ranges, h)?;
        if iid == self.step && f.nodes[self.i.0].ty == MType::I8 {
            // Byte counter that does not wrap: its unsigned value stays within.
            return Some(Range { lo: x.lo + y.lo, hi: x.hi + y.hi });
        }
        Some(ranges::bin(bop, MType::I16, x, y))
    }

    /// `b` of `v = a * i + b` as an interval of integers (i = 0).
    fn offset_of(&self, f: &Function, v: &Value, ranges: &Ranges, h: BlockId) -> Option<Range> {
        if let Value::Instr(iid) = v {
            if *iid == self.i {
                return Some(Range { lo: 0, hi: 0 });
            }
        }
        if !self.affine_v(v) {
            if let Value::Const { ty, bits } = v {
                let x = ty.signed(*bits);
                return Some(Range { lo: x, hi: x });
            }
            return ranges.at(f, v, h);
        }
        let iid = if let Value::Instr(iid) = v { *iid } else { unreachable!() };
        if let Op::Cast(CastKind::Zext) = f.nodes[iid.0].op {
            let op0 = f.nodes[iid.0].ops[0].clone();
            return self.offset_of(f, &op0, ranges, h);
        }
        let (bop, ops0, ops1) = match &f.nodes[iid.0].op {
            Op::Bin(b) => (*b, f.nodes[iid.0].ops[0].clone(), f.nodes[iid.0].ops[1].clone()),
            _ => return None,
        };
        let x = self.offset_of(f, &ops0, ranges, h)?;
        let y = self.offset_of(f, &ops1, ranges, h)?;
        Some(match bop {
            BinOp::Add => Range { lo: x.lo + y.lo, hi: x.hi + y.hi },
            BinOp::Mul => {
                let p1 = x.lo * y.lo;
                let p2 = x.lo * y.hi;
                let p3 = x.hi * y.lo;
                let p4 = x.hi * y.hi;
                Range {
                    lo: p1.min(p2).min(p3).min(p4),
                    hi: p1.max(p2).max(p3).max(p4),
                }
            }
            BinOp::Shl => Range { lo: x.lo << y.lo, hi: x.hi << y.lo },
            _ => return None,
        })
    }
}

/// Insert `instr` before the terminator of `b`. Returns the new InstrId.
fn ins_before_term(f: &mut Function, b: BlockId, instr: Instr) -> InstrId {
    let term = f.terminator(b).expect("block has no terminator");
    f.insert_before(term, instr)
}

fn zext_at(f: &mut Function, v: &Value, at: BlockId, pos: &SourcePos) -> Value {
    if let Value::Const { bits, .. } = v {
        return Value::Const { ty: MType::I16, bits: *bits & 0xFF };
    }
    let instr = Instr {
        op: Op::Cast(CastKind::Zext),
        ty: MType::I16,
        ops: vec![v.clone()],
        pos: pos.clone(),
        block: None,
    };
    Value::Instr(ins_before_term(f, at, instr))
}

fn fold_bin(op: BinOp, x: i64, y: i64) -> i64 {
    match op {
        BinOp::Add => x.wrapping_add(y),
        BinOp::Mul => x.wrapping_mul(y),
        BinOp::Shl => x.wrapping_shl((y & 0xFFFF) as u32),
        _ => panic!("fold_bin: unsupported {:?}", op),
    }
}

// ---------------------------------------------------------------- reduce

/// Details of how a loop test moves when it is shifted to a derived variable.
#[derive(Clone, Copy, Debug)]
struct Move {
    pred: Pred,
    delta: i64,
    plus_one: bool,
}

/// The derived variables of counter `k`. If nothing but leaves, the step and one loop test
/// read the counter, every leaf does, and the test moves to the first — the counter goes.
fn reduce(
    f: &mut Function,
    loops: &[counted_loops::Loop],
    li: usize,
    ki: usize,
    users: &HashMap<InstrId, Vec<InstrId>>,
    ranges: &Ranges,
    idom: &HashMap<BlockId, BlockId>,
    replaced: &mut HashMap<InstrId, Value>,
) {
    // Snapshot pieces we need out of the loop so `f` stays mutably borrowable.
    let (i_phi, step_iid, k_c, head, loop_blocks, test): (
        InstrId,
        InstrId,
        i64,
        BlockId,
        HashSet<BlockId>,
        Option<InstrId>,
    );
    {
        let l = &loops[li];
        let k = &l.counters[ki];
        i_phi = k.phi;
        step_iid = match k.step() {
            Some(s) => s,
            None => return,
        };
        k_c = k.c;
        head = l.head();
        loop_blocks = l.blocks().iter().copied().collect();
        // First exit whose counter is this one and whose bound is loop-invariant.
        let mut tsel: Option<InstrId> = None;
        for e in &l.exits {
            if e.counter_idx == ki && l.exit_invariant(e, f) && tsel.is_none() {
                tsel = Some(e.cmp);
            }
        }
        test = tsel;
    }

    let af = Affine::new(f, i_phi, step_iid, loop_blocks.clone(), users, test);
    let sibling_applicable =
        !af.others && test.is_some() && af.test_reads.is_some() && af.leaves.is_empty();
    if sibling_applicable {
        sibling(f, &af, loops, li, ki, ranges, idom, replaced);
        return;
    }

    let leaves: Vec<InstrId> = af
        .leaves
        .iter()
        .copied()
        .filter(|l| !replaced.contains_key(l))
        .collect();
    let can_move = !af.others
        && test.is_some()
        && af.test_reads.is_some()
        && !leaves.is_empty()
        && leaves.len() == af.leaves.len();

    let moved: Option<Move> = if can_move {
        plan(f, &af, leaves[0], loops, li, ki, ranges)
    } else {
        None
    };
    let goes = moved.is_some();

    let i_ty = f.nodes[i_phi.0].ty;
    let ri: Option<Range> = if i_ty == MType::I8 {
        ranges.at_unsigned(f, &Value::Instr(i_phi), head)
    } else {
        ranges.at(f, &Value::Instr(i_phi), head)
    };

    let mut made: HashMap<String, InstrId> = HashMap::new();
    let mut by_factor: HashMap<i64, InstrId> = HashMap::new();
    let mut offsets: HashMap<InstrId, i64> = HashMap::new();
    let mut target: Option<InstrId> = None;

    for l in &leaves {
        let factor_l = af.factor_v(&Value::Instr(*l));
        if !goes && factor_l == 1 {
            continue;
        }
        let a2 = {
            let wrapped = MType::I16.wrap(factor_l);
            let signed = wrapped as i16 as i64;
            signed.abs()
        };
        if !goes && (a2 == 2 || a2 == 4) {
            continue;
        }
        let r_opt = ri.and_then(|ri| af.range_of(f, &Value::Instr(*l), ri, ranges, head));
        let b_opt = af.offset_of(f, &Value::Instr(*l), ranges, head);
        let key = if let Some(b) = b_opt {
            if b.lo == b.hi {
                format!("a{}b{}", MType::I16.wrap(factor_l), MType::I16.wrap(b.lo))
            } else {
                af.key(f, &Value::Instr(*l))
            }
        } else {
            af.key(f, &Value::Instr(*l))
        };
        let a_wrapped = MType::I16.wrap(factor_l);
        if !made.contains_key(&key) {
            // a variable with same factor exists → this is it + constant.
            if let Some(b) = b_opt {
                if b.lo == b.hi {
                    if let Some(base) = by_factor.get(&a_wrapped).copied() {
                        let base_off = offsets.get(&base).copied().unwrap_or(0);
                        let delta = MType::I16.wrap(b.lo - base_off);
                        let pos = f.nodes[l.0].pos.clone();
                        let sum = Instr {
                            op: Op::Bin(BinOp::Add),
                            ty: MType::I16,
                            ops: vec![Value::Instr(base), Value::Const { ty: MType::I16, bits: delta }],
                            pos,
                            block: None,
                        };
                        let sum_id = f.insert_before(*l, sum);
                        replaced.insert(*l, Value::Instr(sum_id));
                        continue;
                    }
                }
            }
            let o = variable(f, &af, head, k_c, *l);
            // o.known = r (Java): either the signed range of a*i+b, or none.
            if let Some(r) = r_opt {
                f.phi_known.insert(o, r);
            }
            made.insert(key.clone(), o);
            if let Some(b) = b_opt {
                if b.lo == b.hi {
                    by_factor.entry(a_wrapped).or_insert(o);
                    offsets.insert(o, b.lo);
                }
            }
            replaced.insert(*l, Value::Instr(o));
            if target.is_none() {
                target = Some(o);
            }
        } else {
            let o = made[&key];
            // o.known = r == null || o.known == null ? null : o.known.join(r);
            let prev = f.phi_known.get(&o).copied();
            match (prev, r_opt) {
                (Some(p), Some(r)) => {
                    f.phi_known.insert(o, p.join(&r));
                }
                _ => {
                    f.phi_known.remove(&o);
                }
            }
            replaced.insert(*l, Value::Instr(o));
            if target.is_none() {
                target = Some(o);
            }
        }
    }
    if goes {
        if let (Some(m), Some(target_phi)) = (moved, target) {
            move_leaf(f, &af, leaves[0], target_phi, m, loops, li, ki, idom, replaced);
        }
    }
}

// ---------------------------------------------------------------- variable

/// The new φ in `h` for leaf `l`: `l` on the start values, plus `c * a` after each round.
fn variable(f: &mut Function, af: &Affine, h: BlockId, c: i64, l: InstrId) -> InstrId {
    let pos = f.nodes[l.0].pos.clone();
    // Create the phi (no operands yet).
    let o_instr = Instr {
        op: Op::Phi { from: Vec::new() },
        ty: MType::I16,
        ops: Vec::new(),
        pos: pos.clone(),
        block: None,
    };
    let o = f.add(h, o_instr);

    // Insert the next-step binary after af.step in its block.
    let sb = f.nodes[af.step.0].block.expect("step has a block");
    let next = Instr {
        op: Op::Bin(BinOp::Add),
        ty: MType::I16,
        ops: vec![
            Value::Instr(o),
            Value::Const { ty: MType::I16, bits: MType::I16.wrap(c * af.factor_v(&Value::Instr(l))) },
        ],
        pos: pos.clone(),
        block: None,
    };
    let step_pos = f.blocks[sb.0]
        .instrs
        .iter()
        .position(|iid| *iid == af.step)
        .expect("step not in its block");
    // Insert immediately AFTER the step.
    let after_step_iid = f.blocks[sb.0].instrs[step_pos + 1];
    let next_id = f.insert_before(after_step_iid, next);

    // Populate the phi's operands matching af.i's.
    let (i_from, i_ops): (Vec<BlockId>, Vec<Value>) = match &f.nodes[af.i.0].op {
        Op::Phi { from } => (from.clone(), f.nodes[af.i.0].ops.clone()),
        _ => panic!("af.i is not a Phi"),
    };
    for n in 0..i_from.len() {
        let pred = i_from[n];
        let v = i_ops[n].clone();
        let (new_pred, new_v): (BlockId, Value) = if let Value::Instr(iid) = &v {
            if *iid == af.step {
                (pred, Value::Instr(next_id))
            } else if matches!(v, Value::Undef(_)) {
                (pred, Value::Undef(MType::I16))
            } else {
                let cloned = af.clone_val(f, &Value::Instr(l), &v, false, pred, &pos, &mut HashMap::new());
                (pred, cloned)
            }
        } else if matches!(v, Value::Undef(_)) {
            (pred, Value::Undef(MType::I16))
        } else {
            let cloned = af.clone_val(f, &Value::Instr(l), &v, false, pred, &pos, &mut HashMap::new());
            (pred, cloned)
        };
        if let Op::Phi { from } = &mut f.nodes[o.0].op {
            from.push(new_pred);
        }
        f.nodes[o.0].ops.push(new_v);
    }
    // o was added via `f.add` which registered pred edges for its own successors (none; phis have none).
    o
}

// ---------------------------------------------------------------- plan + move

/// Plan how to move the loop test to `o = a * i + b` for leaf `l`.
fn plan(
    f: &Function,
    af: &Affine,
    l: InstrId,
    loops: &[counted_loops::Loop],
    li: usize,
    ki: usize,
    ranges: &Ranges,
) -> Option<Move> {
    let head = loops[li].head();
    let b = af.offset_of(f, &Value::Instr(l), ranges, head)?;
    plan_with(f, af, af.factor_v(&Value::Instr(l)), b, loops, li, ki, ranges)
}

fn plan_with(
    f: &Function,
    af: &Affine,
    a: i64,
    b: Range,
    _loops: &[counted_loops::Loop],
    _li: usize,
    _ki: usize,
    ranges: &Ranges,
) -> Option<Move> {
    let test = af.test?;
    let test_reads_iid = af.test_reads?;
    let test_reads = Value::Instr(test_reads_iid);
    let (t_pred, t_ops, _t_pos) = match &f.nodes[test.0].op {
        Op::Cmp(p) => (*p, f.nodes[test.0].ops.clone(), f.nodes[test.0].pos.clone()),
        _ => return None,
    };
    let counter_left = Value::same(&t_ops[0], &test_reads);
    let bound = if counter_left { t_ops[1].clone() } else { t_ops[0].clone() };
    let pred = if counter_left { t_pred } else { ranges::swap(t_pred) };
    let widened = matches!(f.nodes[test_reads_iid.0].op, Op::Cast(_));

    if bound.ty(f) != f.nodes[test_reads_iid.0].ty || a == 0 || MType::I16.wrap(a) == 0 {
        return None;
    }
    let unsigned = matches!(
        pred,
        Pred::Ult | Pred::Ule | Pred::Ugt | Pred::Uge | Pred::Eq | Pred::Ne
    );
    let tb = f.nodes[test.0].block?;
    let xs = if unsigned {
        ranges.at_unsigned(f, &test_reads, tb)?
    } else {
        ranges.at(f, &test_reads, tb)?
    };
    let xb = if unsigned {
        ranges.at_unsigned(f, &bound, tb)?
    } else {
        ranges.at(f, &bound, tb)?
    };
    let i_ty = f.nodes[af.i.0].ty;
    if i_ty == MType::I8 && !widened && !unsigned {
        let joined_lo = xs.lo.min(xb.lo);
        let joined_hi = xs.hi.max(xb.hi);
        if joined_lo < 0 || joined_hi > 127 {
            return None;
        }
    }
    let mut delta: i64 = 0;
    let mut p = match pred {
        Pred::Eq => {
            if xs.lo >= xb.hi {
                Pred::Ule
            } else if xs.hi <= xb.lo {
                Pred::Uge
            } else {
                pred
            }
        }
        Pred::Ne => {
            if xs.lo >= xb.hi {
                Pred::Ugt
            } else if xs.hi <= xb.lo {
                Pred::Ult
            } else {
                pred
            }
        }
        _ => pred,
    };
    match p {
        Pred::Ult | Pred::Slt => {
            p = if unsigned { Pred::Ule } else { Pred::Sle };
            delta = -1;
        }
        Pred::Ugt | Pred::Sgt => {
            p = if unsigned { Pred::Uge } else { Pred::Sge };
            delta = 1;
        }
        _ => {}
    }
    let x_lo = xs.lo.min(xb.lo + delta);
    let x_hi = xs.hi.max(xb.hi + delta);
    let y1 = a * x_lo;
    let y2 = a * x_hi;
    let y_lo = y1.min(y2) + b.lo;
    let y_hi = y1.max(y2) + b.hi;
    if y_lo.abs() > (1_i64 << 40) || y_hi.abs() > (1_i64 << 40) {
        return None;
    }
    if p == Pred::Eq || p == Pred::Ne {
        if y_hi - y_lo > 0xFFFF {
            return None;
        }
        return Some(Move { pred: p, delta: 0, plus_one: false });
    }
    let fits_u = y_lo >= 0 && y_hi <= 0xFFFF;
    let fits_s = y_lo >= -0x8000 && y_hi <= 0x7FFF;
    if !fits_u && !fits_s {
        return None;
    }
    let mut np = if a > 0 { p } else { ranges::swap(p) };
    np = if fits_u { to_unsigned(np) } else { to_signed(np) };
    let constant = matches!(bound, Value::Const { .. }) && b.lo == b.hi;
    let plus_one = (np == Pred::Ule || np == Pred::Sle)
        && !constant
        && y_hi < if fits_u { 0xFFFF } else { 0x7FFF };
    if plus_one {
        np = if np == Pred::Ule { Pred::Ult } else { Pred::Slt };
    }
    Some(Move { pred: np, delta, plus_one })
}

fn to_unsigned(p: Pred) -> Pred {
    match p {
        Pred::Slt | Pred::Ult => Pred::Ult,
        Pred::Sle | Pred::Ule => Pred::Ule,
        Pred::Sgt | Pred::Ugt => Pred::Ugt,
        Pred::Sge | Pred::Uge => Pred::Uge,
        _ => p,
    }
}

fn to_signed(p: Pred) -> Pred {
    match p {
        Pred::Slt | Pred::Ult => Pred::Slt,
        Pred::Sle | Pred::Ule => Pred::Sle,
        Pred::Sgt | Pred::Ugt => Pred::Sgt,
        Pred::Sge | Pred::Uge => Pred::Sge,
        _ => p,
    }
}

/// Apply `plan`'s move to leaf `l`, writing the new comparison.
fn move_leaf(
    f: &mut Function,
    af: &Affine,
    l: InstrId,
    o: InstrId,
    m: Move,
    loops: &[counted_loops::Loop],
    li: usize,
    ki: usize,
    idom: &HashMap<BlockId, BlockId>,
    replaced: &mut HashMap<InstrId, Value>,
) {
    let test = match af.test { Some(t) => t, None => return };
    let test_reads_iid = match af.test_reads { Some(t) => t, None => return };
    let test_reads = Value::Instr(test_reads_iid);
    let t_ops: Vec<Value> = f.nodes[test.0].ops.clone();
    let bound = if Value::same(&t_ops[0], &test_reads) { t_ops[1].clone() } else { t_ops[0].clone() };
    let head = loops[li].head();
    let k_step = loops[li].counters[ki].step();
    let at = *idom.get(&head).expect("loop head has no idom");
    let pos = f.nodes[test.0].pos.clone();
    let widened = matches!(f.nodes[test_reads_iid.0].op, Op::Cast(_));
    let stepped = {
        if let Some(step_iid) = k_step {
            if test_reads_iid == step_iid {
                true
            } else if widened {
                if let Op::Cast(_) = f.nodes[test_reads_iid.0].op {
                    if let Value::Instr(src) = &f.nodes[test_reads_iid.0].ops[0] {
                        *src == step_iid
                    } else { false }
                } else { false }
            } else { false }
        } else { false }
    };
    let mut memo: HashMap<InstrId, Value> = HashMap::new();
    if widened {
        for (iid, _) in &af.a {
            if let Op::Cast(CastKind::Zext) = f.nodes[iid.0].op {
                if let Value::Instr(src) = &f.nodes[iid.0].ops[0] {
                    if *src == af.i {
                        memo.insert(*iid, bound.clone());
                    }
                }
            }
        }
        if memo.is_empty() {
            return;
        }
    }
    let nb = af.clone_val(f, &Value::Instr(l), &bound, widened, at, &pos, &mut memo);
    let lhs: Value = if stepped {
        // l(i + c) = o + a*c, taken from the operand of `o` at the first latch.
        let latch = loops[li].latches()[0];
        if let Op::Phi { from } = &f.nodes[o.0].op {
            let idx = from.iter().position(|b| *b == latch).expect("latch not in o");
            f.nodes[o.0].ops[idx].clone()
        } else {
            Value::Instr(o)
        }
    } else {
        Value::Instr(o)
    };
    let factor = af.factor_v(&Value::Instr(l));
    move_to(f, test, lhs, nb, factor, m, at, &pos, replaced);
}

fn move_to(
    f: &mut Function,
    test: InstrId,
    lhs: Value,
    mut nb: Value,
    a: i64,
    m: Move,
    at: BlockId,
    pos: &SourcePos,
    replaced: &mut HashMap<InstrId, Value>,
) {
    let add = a * m.delta + if m.plus_one { 1 } else { 0 };
    if add != 0 {
        nb = match nb {
            Value::Const { bits, .. } => Value::Const { ty: MType::I16, bits: MType::I16.wrap(bits + add) },
            other => {
                let instr = Instr {
                    op: Op::Bin(BinOp::Add),
                    ty: MType::I16,
                    ops: vec![other, Value::Const { ty: MType::I16, bits: MType::I16.wrap(add) }],
                    pos: pos.clone(),
                    block: None,
                };
                Value::Instr(ins_before_term(f, at, instr))
            }
        };
    }
    let moved = Instr {
        op: Op::Cmp(m.pred),
        ty: MType::I1,
        ops: vec![lhs, nb],
        pos: pos.clone(),
        block: None,
    };
    let moved_id = f.insert_before(test, moved);
    replaced.insert(test, Value::Instr(moved_id));
}

// ---------------------------------------------------------------- sibling

fn sibling(
    f: &mut Function,
    af: &Affine,
    loops: &[counted_loops::Loop],
    li: usize,
    ki: usize,
    ranges: &Ranges,
    idom: &HashMap<BlockId, BlockId>,
    replaced: &mut HashMap<InstrId, Value>,
) {
    let (i_phi, i_ty, k_c) = {
        let k = &loops[li].counters[ki];
        (k.phi, f.nodes[k.phi.0].ty, k.c)
    };
    let head = loops[li].head();
    let latch = loops[li].latches()[0];
    let n_counters = loops[li].counters.len();
    let test = match af.test { Some(t) => t, None => return };
    let test_reads_iid = match af.test_reads { Some(t) => t, None => return };
    for si in 0..n_counters {
        if si == ki {
            continue;
        }
        let (s_phi, s_ty, s_c) = {
            let s = &loops[li].counters[si];
            (s.phi, f.nodes[s.phi.0].ty, s.c)
        };
        if s_ty != MType::I16 || replaced.contains_key(&s_phi) || s_c % k_c != 0 {
            continue;
        }
        let a = s_c / k_c;
        let mut b: Option<i64> = None;
        let mut ok = true;
        let (i_from, i_ops): (Vec<BlockId>, Vec<Value>) = match &f.nodes[i_phi.0].op {
            Op::Phi { from } => (from.clone(), f.nodes[i_phi.0].ops.clone()),
            _ => return,
        };
        let (o_from, o_ops): (Vec<BlockId>, Vec<Value>) = match &f.nodes[s_phi.0].op {
            Op::Phi { from } => (from.clone(), f.nodes[s_phi.0].ops.clone()),
            _ => return,
        };
        let in_loop: HashSet<BlockId> = loops[li].blocks().iter().copied().collect();
        for n in 0..i_from.len() {
            if !ok {
                break;
            }
            let from = i_from[n];
            if in_loop.contains(&from) {
                continue;
            }
            let m = match o_from.iter().position(|b| *b == from) {
                Some(i) => i,
                None => {
                    ok = false;
                    break;
                }
            };
            let (ki_bits, ko_bits) = match (&i_ops[n], &o_ops[m]) {
                (Value::Const { bits: ki, .. }, Value::Const { bits: ko, .. }) => (*ki, *ko),
                _ => {
                    ok = false;
                    break;
                }
            };
            let x = if i_ty == MType::I8 { ki_bits & 0xFF } else { i_ty.signed(ki_bits) };
            let bb = MType::I16.wrap(ko_bits - a * x);
            if let Some(prev) = b {
                if prev != bb {
                    ok = false;
                    break;
                }
            }
            b = Some(bb);
        }
        if !ok || b.is_none() {
            continue;
        }
        let b_val = b.unwrap();
        let bs = MType::I16.signed(b_val);
        let m = match plan_with(f, af, a, Range { lo: bs, hi: bs }, loops, li, ki, ranges) {
            Some(m) => m,
            None => continue,
        };
        let t_ops: Vec<Value> = f.nodes[test.0].ops.clone();
        let test_reads = Value::Instr(test_reads_iid);
        let bound = if Value::same(&t_ops[0], &test_reads) { t_ops[1].clone() } else { t_ops[0].clone() };
        let at = *idom.get(&head).expect("loop head has no idom");
        let pos = f.nodes[test.0].pos.clone();
        let widened = matches!(f.nodes[test_reads_iid.0].op, Op::Cast(_));
        let stepped = {
            if let Some(step_iid) = loops[li].counters[ki].step() {
                if test_reads_iid == step_iid {
                    true
                } else if widened {
                    if let Op::Cast(_) = f.nodes[test_reads_iid.0].op {
                        if let Value::Instr(src) = &f.nodes[test_reads_iid.0].ops[0] {
                            *src == step_iid
                        } else { false }
                    } else { false }
                } else { false }
            } else { false }
        };
        // a * N + b
        let mut n = bound.clone();
        if i_ty == MType::I8 && !widened {
            n = match n {
                Value::Const { bits, .. } => Value::Const { ty: MType::I16, bits: bits & 0xFF },
                other => {
                    let instr = Instr {
                        op: Op::Cast(CastKind::Zext),
                        ty: MType::I16,
                        ops: vec![other],
                        pos: pos.clone(),
                        block: None,
                    };
                    Value::Instr(ins_before_term(f, at, instr))
                }
            };
        }
        let nb: Value = match &n {
            Value::Const { bits, .. } => Value::Const {
                ty: MType::I16,
                bits: MType::I16.wrap(bits * a + b_val),
            },
            _ => {
                let mul = Instr {
                    op: Op::Bin(BinOp::Mul),
                    ty: MType::I16,
                    ops: vec![n.clone(), Value::Const { ty: MType::I16, bits: MType::I16.wrap(a) }],
                    pos: pos.clone(),
                    block: None,
                };
                let mul_id = ins_before_term(f, at, mul);
                let add = Instr {
                    op: Op::Bin(BinOp::Add),
                    ty: MType::I16,
                    ops: vec![Value::Instr(mul_id), Value::Const { ty: MType::I16, bits: b_val }],
                    pos: pos.clone(),
                    block: None,
                };
                Value::Instr(ins_before_term(f, at, add))
            }
        };
        let lhs: Value = if stepped {
            // Compute `s + s_c` at the test block (inserted just before test).
            let add = Instr {
                op: Op::Bin(BinOp::Add),
                ty: MType::I16,
                ops: vec![Value::Instr(s_phi), Value::Const { ty: MType::I16, bits: MType::I16.wrap(s_c) }],
                pos: pos.clone(),
                block: None,
            };
            Value::Instr(f.insert_before(test, add))
        } else {
            Value::Instr(s_phi)
        };
        // Replace the stepped `latch` operand's role explicitly for parity (not needed if we read phi directly).
        let _ = latch;
        move_to(f, test, lhs, nb, a, m, at, &pos, replaced);
        return;
    }
}
