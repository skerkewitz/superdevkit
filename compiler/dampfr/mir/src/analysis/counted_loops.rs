//! Counted loops: for each loop of [`crate::loops::find`], its counters, exits, and the
//! numbers (how often the head runs, what values the counter takes). Direct port of
//! `dampf.mir.CountedLoops`.
//!
//! Works on the canonical form of `Simplify`: a loop step is `add φ, c`, never a subtraction;
//! a comparison with a constant has the constant on the right.

use crate::analysis::ranges::{self, Range};
use crate::cfg;
use crate::loops;
use crate::mir::{BinOp, BlockId, CastKind, Function, InstrId, MType, Op, Pred, Value};
use dampfr_frontend::collections::{HashMap, HashSet};
use std::collections::VecDeque;

/// No bound on the head runs.
pub const UNKNOWN: i64 = i64::MAX;

/// Ranges of values: v as seen in block b, in the signed or unsigned reading; `None` if unknown.
pub trait Oracle {
    fn at(&self, v: &Value, b: BlockId, unsigned: bool) -> Option<Range>;
}

/// Oracle from a closure.
pub struct FnOracle<F>(pub F);
impl<F: Fn(&Value, BlockId, bool) -> Option<Range>> Oracle for FnOracle<F> {
    fn at(&self, v: &Value, b: BlockId, unsigned: bool) -> Option<Range> {
        (self.0)(v, b, unsigned)
    }
}

/// No ranges: constants only. Matches Java's `CountedLoops.CONSTANTS`.
pub struct Constants;
impl Oracle for Constants {
    fn at(&self, v: &Value, _b: BlockId, unsigned: bool) -> Option<Range> {
        if let Value::Const { ty, bits, .. } = v {
            if ranges::is_int(*ty) && *ty != MType::I1 {
                let x = if unsigned {
                    (*bits as u64 & ((1u64 << ty.bits()) - 1)) as i64
                } else {
                    ty.signed(*bits)
                };
                return Some(Range { lo: x, hi: x });
            }
        }
        None
    }
}

/// A φ of the head that every way back steps by `c` (the steps: the `add φ, c` it gets).
#[derive(Clone, Debug)]
pub struct Counter {
    pub phi: InstrId,
    pub c: i64,
    pub steps: Vec<InstrId>,
}

impl Counter {
    /// The one step instruction of every way back, or `None` if the ways back have several.
    pub fn step(&self) -> Option<InstrId> {
        if self.steps.len() == 1 { Some(self.steps[0]) } else { None }
    }

    /// Whether `v` is the counter after its step: `add φ, c`.
    pub fn is_stepped(&self, f: &Function, v: &Value) -> bool {
        let Value::Instr(iid) = v else { return false };
        let n = &f.nodes[iid.0];
        let Op::Bin(BinOp::Add) = n.op else { return false };
        let Value::Instr(a) = &n.ops[0] else { return false };
        if *a != self.phi { return false; }
        let Value::Const { ty, bits, .. } = &n.ops[1] else { return false };
        *ty == f.nodes[self.phi.0].ty && ty.signed(*bits) == self.c
    }
}

/// A test that ends the loop: the branch of `block`, on `cmp`; the loop stays while
/// `counter stay bound` holds, with the counter as compared: after its step if `stepped`,
/// zero-extended to the comparison's type if `widened`. `out` is the block it leaves to.
#[derive(Clone, Debug)]
pub struct Exit {
    pub block: BlockId,
    pub cmp: InstrId,
    pub counter_idx: usize, // index into Loop.counters
    pub stepped: bool,
    pub widened: bool,
    pub stay: Pred,
    pub bound: Value,
    pub out: BlockId,
}

/// A way out of the loop.
#[derive(Clone, Copy, Debug)]
pub struct Edge {
    pub from: BlockId,
    pub to: BlockId,
}

/// The signed and the unsigned interval of a counter in the head; null where it is not known.
#[derive(Clone, Debug, Default)]
pub struct Interval {
    pub signed: Option<Range>,
    pub unsigned: Option<Range>,
}

/// A loop with its counters and exits.
#[derive(Clone, Debug)]
pub struct Loop {
    pub inner: loops::Loop,
    pub entries: Vec<BlockId>,
    pub exit_edges: Vec<Edge>,
    pub counters: Vec<Counter>,
    pub exits: Vec<Exit>,
}

impl Loop {
    pub fn head(&self) -> BlockId { self.inner.head }
    pub fn blocks(&self) -> &[BlockId] { &self.inner.blocks }
    pub fn latches(&self) -> &[BlockId] { &self.inner.latches }

    /// The one block outside that enters the loop, or `None` if there are several.
    pub fn preheader(&self) -> Option<BlockId> {
        if self.entries.len() == 1 { Some(self.entries[0]) } else { None }
    }

    /// The counter whose φ is `p`, or `None`.
    pub fn counter(&self, p: InstrId) -> Option<&Counter> {
        self.counters.iter().find(|c| c.phi == p)
    }

    /// Whether the exit's bound is the same in every round: a constant, or defined outside the loop.
    pub fn exit_invariant(&self, e: &Exit, f: &Function) -> bool {
        match &e.bound {
            Value::Instr(iid) => match f.nodes[iid.0].block {
                Some(b) => !self.inner.blocks.contains(&b),
                None => true,
            },
            _ => true,
        }
    }

    /// How often the head runs at most per entry into the loop, from the exits only; UNKNOWN if
    /// not bounded.
    pub fn runs<O: Oracle>(&self, o: &O, f: &Function) -> i64 {
        let mut best = UNKNOWN;
        for e in &self.exits {
            for fact in self.facts(e, o, f) {
                if fact.runs < best { best = fact.runs; }
            }
        }
        best
    }

    /// How often the head runs at most: the exits, and each counter with one step instruction
    /// whose signed range in the head is finite and which cannot wrap at its step:
    /// `(hi - lo) / |c| + 1`. UNKNOWN if not bounded.
    pub fn head_runs<O: Oracle>(&self, o: &O, f: &Function) -> i64 {
        let mut best = self.runs(o, f);
        for k in &self.counters {
            let Some(step_iid) = k.step() else { continue };
            let t = f.nodes[k.phi.0].ty;
            let all = ranges::full(t);
            let r = o.at(&Value::Instr(k.phi), self.head(), false);
            let step_block = f.nodes[step_iid.0].block.expect("step has a block");
            let at = o.at(&Value::Instr(k.phi), step_block, false);
            let (r, at) = match (r, at) { (Some(r), Some(at)) => (r, at), _ => continue };
            if r == all || at.hi + k.c > all.hi || at.lo + k.c < all.lo {
                continue;
            }
            let candidate = (r.hi - r.lo) / k.c.abs() + 1;
            if candidate < best { best = candidate; }
        }
        best
    }

    /// The exact number of head runs per entry, or -1: one way out, and it is an exit whose
    /// counter starts at a constant and is compared with a constant it reaches without wrapping.
    pub fn exact_runs(&self, f: &Function) -> i64 {
        if self.exit_edges.len() != 1 { return -1; }
        let from = self.exit_edges[0].from;
        for e in &self.exits {
            if e.block == from {
                for fact in self.facts(e, &Constants, f) {
                    if fact.exact { return fact.runs; }
                }
            }
        }
        -1
    }

    /// The values counter `k` has in the head, in each reading: what its exits say, and
    /// `start..start + (runs - 1) * c` if that fits the reading.
    pub fn interval<O: Oracle>(&self, k_idx: usize, o: &O, f: &Function) -> Interval {
        let k = &self.counters[k_idx];
        let t = f.nodes[k.phi.0].ty;
        let mut s: Option<Range> = None;
        let mut u: Option<Range> = None;
        for e in &self.exits {
            if e.counter_idx == k_idx {
                for fact in self.facts(e, o, f) {
                    if let Some(p) = fact.phi {
                        if fact.unsigned {
                            u = Some(match u { None => p, Some(cur) => cur.meet(&p).unwrap_or(cur) });
                        } else {
                            s = Some(match s { None => p, Some(cur) => cur.meet(&p).unwrap_or(cur) });
                        }
                    }
                }
            }
        }
        let runs = self.runs(o, f);
        if runs != UNKNOWN {
            for unsigned in [false, true] {
                let start = self.start(k, o, unsigned, f);
                let all = if unsigned { ranges::ufull(t) } else { ranges::full(t) };
                if runs - 1 > (all.hi - all.lo) / k.c.abs() {
                    continue;
                }
                let lo = if k.c > 0 { start.lo } else { start.lo + (runs - 1) * k.c };
                let hi = if k.c > 0 { start.hi + (runs - 1) * k.c } else { start.hi };
                if lo >= all.lo && hi <= all.hi {
                    let r = Range { lo, hi };
                    if unsigned {
                        u = Some(match u { None => r, Some(cur) => cur.meet(&r).unwrap_or(cur) });
                    } else {
                        s = Some(match s { None => r, Some(cur) => cur.meet(&r).unwrap_or(cur) });
                    }
                }
            }
        }
        Interval { signed: s, unsigned: u }
    }

    /// Start values of counter `k`, joined over the ways in (the whole reading if unknown).
    fn start<O: Oracle>(&self, k: &Counter, o: &O, unsigned: bool, f: &Function) -> Range {
        let t = f.nodes[k.phi.0].ty;
        let all = if unsigned { ranges::ufull(t) } else { ranges::full(t) };
        let mut r: Option<Range> = None;
        let Op::Phi { from } = &f.nodes[k.phi.0].op else { panic!("counter phi not a Phi") };
        for i in 0..from.len() {
            let pred = from[i];
            if !self.inner.blocks.contains(&pred) {
                let x = o.at(&f.nodes[k.phi.0].ops[i], pred, unsigned).unwrap_or(all);
                r = Some(match r { None => x, Some(cur) => cur.join(&x) });
            }
        }
        r.unwrap_or(all)
    }

    /// What one exit says, in each reading it holds in.
    fn facts<O: Oracle>(&self, e: &Exit, o: &O, f: &Function) -> Vec<Fact> {
        let mut out = Vec::with_capacity(2);
        let k = &self.counters[e.counter_idx];
        let t = f.nodes[k.phi.0].ty;
        let w = t.bits() as i32;
        // unsigned: the comparison's reading, in which the bound's range is taken
        for unsigned in [false, true] {
            let skip = match e.stay {
                Pred::Slt | Pred::Sle | Pred::Sgt | Pred::Sge => unsigned,
                Pred::Ult | Pred::Ule | Pred::Ugt | Pred::Uge => !unsigned,
                // equality: either reading, but a zero-extended counter is a small unsigned number
                _ => e.widened && !unsigned,
            };
            if skip { continue; }
            // counter's values: comparison's reading, or its unsigned one when zero-extended
            let counter_unsigned = e.widened || unsigned;
            let all = if counter_unsigned { ranges::ufull(t) } else { ranges::full(t) };
            let s = self.start(k, o, counter_unsigned, f);
            let y = match o.at(&e.bound, e.block, unsigned) {
                Some(r) => r,
                None => {
                    let bt = e.bound.ty(f);
                    if unsigned { ranges::ufull(bt) } else { ranges::full(bt) }
                }
            };
            let invariant = self.exit_invariant(e, f);
            if let Some(fct) = fact(e.stay, k.c, if e.stepped { 1 } else { 0 }, s, y, all.lo, all.hi, w, counter_unsigned, invariant) {
                out.push(fct);
            }
        }
        if let Some(d) = self.distance(e, o, f) { out.push(d); }
        out
    }

    /// See the Java doc comment on `CountedLoops.Loop.distance`.
    fn distance<O: Oracle>(&self, e: &Exit, o: &O, f: &Function) -> Option<Fact> {
        let k = &self.counters[e.counter_idx];
        if e.widened || !self.exit_invariant(e, f) { return None; }
        let Op::Phi { from } = &f.nodes[k.phi.0].op else { return None };
        let mut start: Option<&Value> = None;
        let mut start_at: Option<usize> = None;
        for i in 0..from.len() {
            if !self.inner.blocks.contains(&from[i]) {
                let v = &f.nodes[k.phi.0].ops[i];
                if let Some(cur) = start {
                    if !Value::same(cur, v) { return None; }
                }
                start = Some(v);
                start_at = Some(i);
            }
        }
        let start = start?;
        let start_at = start_at?;
        let up = k.c > 0;
        let dist = if up { plus(f, &e.bound, start) } else { plus(f, start, &e.bound) }?;
        let c = k.c.abs();
        let t = f.nodes[k.phi.0].ty;
        if dist <= 0 || dist >= 1_i64 << t.bits() { return None; }
        let runs = (dist + c - 1) / c + 1;
        let unsigned = match e.stay {
            Pred::Ne => return Some(Fact { runs: dist + 1, phi: None, unsigned: false, exact: false }).filter(|_| c == 1),
            Pred::Ult | Pred::Ugt => true,
            Pred::Slt | Pred::Sgt => false,
            _ => return None,
        };
        if up != matches!(e.stay, Pred::Ult | Pred::Slt) { return None; }
        let all = if unsigned { ranges::ufull(t) } else { ranges::full(t) };
        let r = o.at(start, from[start_at], unsigned)?;
        if (up && r.hi + dist + c > all.hi) || (!up && r.lo - dist - c < all.lo) {
            return None;
        }
        Some(Fact { runs, phi: None, unsigned, exact: false })
    }
}

/// K if `a = b + K` (an addition of a constant), else `None`.
fn plus(f: &Function, a: &Value, b: &Value) -> Option<i64> {
    let Value::Instr(iid) = a else { return None };
    let n = &f.nodes[iid.0];
    let Op::Bin(BinOp::Add) = n.op else { return None };
    if Value::same(&n.ops[0], b) {
        if let Value::Const { bits, .. } = n.ops[1] { return Some(bits); }
    }
    if Value::same(&n.ops[1], b) {
        if let Value::Const { bits, .. } = n.ops[0] { return Some(bits); }
    }
    None
}

/// What an exit says in one reading: the head runs at most `runs` times (exact if start and
/// bound are single values), and the φ lies in `phi` (`None` if it may wrap).
#[derive(Clone, Debug)]
pub(crate) struct Fact {
    pub runs: i64,
    pub phi: Option<Range>,
    pub unsigned: bool,
    pub exact: bool,
}

/// See Java `CountedLoops.fact`.
pub(crate) fn fact(stay: Pred, c: i64, d: i32, s: Range, y: Range, min: i64, max: i64, w: i32, unsigned: bool, invariant: bool) -> Option<Fact> {
    if c == 0 { return None; }
    let points = s.lo == s.hi && y.lo == y.hi;
    let (strict, up) = match stay {
        Pred::Ult | Pred::Slt => (true, true),
        Pred::Ule | Pred::Sle => (false, true),
        Pred::Ugt | Pred::Sgt => (true, false),
        Pred::Uge | Pred::Sge => (false, false),
        Pred::Ne => {
            if !invariant && y.lo != y.hi { return None; }
            // the first compared value, if it does not wrap
            let flo = s.lo + d as i64 * c;
            let fhi = s.hi + d as i64 * c;
            let reaches = flo >= min && fhi <= max && (
                (c == 1 && fhi <= y.lo)
                || (c == -1 && flo >= y.hi)
                || (points && (y.lo - flo) % c == 0 && (y.lo - flo) / c >= 0)
            );
            if reaches {
                let strict = true;
                let up = c > 0;
                return cont(strict, up, c, d, s, y, min, max, unsigned, points);
            } else if c.abs() == 1 && y.lo == y.hi && y.lo >= min && y.lo <= max && flo >= min && fhi <= max {
                // a step of 1 from the far side goes round the type once; from both sides at most all of it
                let m = 1_i64 << w;
                let t = y.lo;
                let steps = if c > 0 {
                    if flo <= t && t < fhi { m - 1 } else { ((t - flo) % m + m) % m }
                } else {
                    if flo < t && t <= fhi { m - 1 } else { ((fhi - t) % m + m) % m }
                };
                return Some(Fact { runs: steps + 1, phi: None, unsigned, exact: false });
            } else if (c & 1) != 0 && y.lo >= min && y.hi <= max {
                // an odd step meets every value of the type, the bound among them; within 2^w steps
                return Some(Fact { runs: 1_i64 << w, phi: None, unsigned, exact: false });
            } else {
                return None;
            }
        }
        _ => return None, // EQ: not taken
    };
    cont(strict, up, c, d, s, y, min, max, unsigned, points)
}

#[allow(clippy::too_many_arguments)]
fn cont(strict: bool, up: bool, c: i64, d: i32, s: Range, y: Range, min: i64, max: i64, unsigned: bool, points: bool) -> Option<Fact> {
    if up != (c > 0) { return None; } // stepping away from the end: wraps or never ends
    let a = c.abs();
    if up {
        let last = if strict { y.hi - 1 } else { y.hi }; // largest compared value that stays
        if last + a > max { return None; } // the step could wrap around
        let flo = s.lo + d as i64 * a;
        let fhi = s.hi + d as i64 * a;
        if fhi > max {
            // first compared value may wrap: it is then at least min
            let n = if last >= min { (last - min) / a + 1 } else { 0 };
            return Some(Fact { runs: n + 1, phi: None, unsigned, exact: false });
        }
        let n = if last >= flo { (last - flo) / a + 1 } else { 0 };
        let phi = if s.lo == s.hi {
            Range { lo: s.lo, hi: s.lo + n * a }
        } else {
            let hi = if last >= flo { s.hi.max(last + (1 - d as i64) * a) } else { s.hi };
            Range { lo: s.lo, hi }
        };
        Some(Fact { runs: n + 1, phi: Some(phi), unsigned, exact: points })
    } else {
        let last = if strict { y.lo + 1 } else { y.lo };
        if last - a < min { return None; }
        let flo = s.lo - d as i64 * a;
        let fhi = s.hi - d as i64 * a;
        if flo < min {
            let n = if last <= max { (max - last) / a + 1 } else { 0 };
            return Some(Fact { runs: n + 1, phi: None, unsigned, exact: false });
        }
        let n = if last <= fhi { (fhi - last) / a + 1 } else { 0 };
        let phi = if s.lo == s.hi {
            Range { lo: s.hi - n * a, hi: s.hi }
        } else {
            let lo = if last <= fhi { s.lo.min(last - (1 - d as i64) * a) } else { s.lo };
            Range { lo, hi: s.hi }
        };
        Some(Fact { runs: n + 1, phi: Some(phi), unsigned, exact: points })
    }
}

// ---------------------------------------------------------------- analysis

/// The loops of `f`, innermost first, with their counters and exits.
pub struct CountedLoops;

impl CountedLoops {
    pub fn find(f: &Function) -> Vec<Loop> {
        let idom = cfg::idoms(f);
        Self::find_with(f, &idom)
    }

    pub fn find_with(f: &Function, _idom: &HashMap<BlockId, BlockId>) -> Vec<Loop> {
        let mut out = Vec::new();
        for l in loops::find(f) {
            out.push(analyse(l, f));
        }
        out
    }

    /// The loop whose head is `h`, or `None`.
    pub fn at(loops: &[Loop], h: BlockId) -> Option<&Loop> {
        loops.iter().find(|l| l.head() == h)
    }
}

fn analyse(inner: loops::Loop, f: &Function) -> Loop {
    let in_set: HashSet<BlockId> = inner.blocks.iter().copied().collect();
    let mut entries: Vec<BlockId> = Vec::new();
    for p in &f.blocks[inner.head.0].preds {
        if !in_set.contains(p) && !entries.contains(p) { entries.push(*p); }
    }
    let mut exit_edges: Vec<Edge> = Vec::new();
    for b in &inner.blocks {
        let Some(tid) = f.terminator(*b) else { continue };
        for s in f.successors_of(tid) {
            if !in_set.contains(&s) { exit_edges.push(Edge { from: *b, to: s }); }
        }
    }
    let mut counters: Vec<Counter> = Vec::new();
    for iid in &f.blocks[inner.head.0].instrs {
        let n = &f.nodes[iid.0];
        if !matches!(n.op, Op::Phi { .. }) { break; }
        if let Some(k) = counter_of(*iid, &inner, f) {
            counters.push(k);
        }
    }
    let mut exits: Vec<Exit> = Vec::new();
    if !counters.is_empty() {
        for b in &inner.blocks {
            let Some(tid) = f.terminator(*b) else { continue };
            let Op::Branch { if_true, if_false, .. } = f.nodes[tid.0].op else { continue };
            if if_true == if_false { continue; }
            if in_set.contains(&if_true) == in_set.contains(&if_false) { continue; }
            if !every_round(&inner, *b, f) { continue; }
            let Value::Instr(cmp_iid) = f.nodes[tid.0].ops[0] else { continue };
            if !matches!(f.nodes[cmp_iid.0].op, Op::Cmp(_)) { continue; }
            let Some(cmp_block) = f.nodes[cmp_iid.0].block else { continue };
            if !in_set.contains(&cmp_block) { continue; }
            if let Some(e) = exit_of(*b, if_true, if_false, cmp_iid, &counters, &in_set, f) {
                exits.push(e);
            }
        }
    }
    Loop { inner, entries, exit_edges, counters, exits }
}

fn counter_of(phi: InstrId, inner: &loops::Loop, f: &Function) -> Option<Counter> {
    let n = &f.nodes[phi.0];
    let t = n.ty;
    if t != MType::I8 && t != MType::I16 && t != MType::I32 { return None; }
    let Op::Phi { from } = &n.op else { return None };
    let mut c: Option<i64> = None;
    let mut steps: Vec<InstrId> = Vec::new();
    let mut entry = false;
    for i in 0..from.len() {
        if !inner.blocks.contains(&from[i]) {
            entry = true;
            continue;
        }
        let Value::Instr(bid) = n.ops[i] else { return None };
        let b = &f.nodes[bid.0];
        let Op::Bin(BinOp::Add) = b.op else { return None };
        let Value::Instr(a) = &b.ops[0] else { return None };
        if *a != phi { return None; }
        let Value::Const { bits, .. } = &b.ops[1] else { return None };
        let step = t.signed(*bits);
        if let Some(prev) = c { if prev != step { return None; } }
        c = Some(step);
        if !steps.contains(&bid) { steps.push(bid); }
    }
    if entry && c.is_some_and(|c| c != 0) {
        Some(Counter { phi, c: c.unwrap(), steps })
    } else {
        None
    }
}

fn exit_of(b: BlockId, if_true: BlockId, if_false: BlockId, cmp_iid: InstrId,
           counters: &[Counter], in_set: &HashSet<BlockId>, f: &Function) -> Option<Exit> {
    let stays_if_true = in_set.contains(&if_true);
    let out = if stays_if_true { if_false } else { if_true };
    let Op::Cmp(pred) = f.nodes[cmp_iid.0].op else { return None };
    let stay = if stays_if_true { pred } else { ranges::negate(pred) };
    for side in 0..2usize {
        let mut q = f.nodes[cmp_iid.0].ops[side].clone();
        let bound = f.nodes[cmp_iid.0].ops[1 - side].clone();
        let mut widened = false;
        if let Value::Instr(zid) = &q {
            let zn = &f.nodes[zid.0];
            if matches!(zn.op, Op::Cast(CastKind::Zext)) {
                let src_bits = zn.ops[0].ty(f).bits();
                if zn.ty.bits() > src_bits {
                    q = zn.ops[0].clone();
                    widened = true;
                }
            }
        }
        for (ci, k) in counters.iter().enumerate() {
            let stepped = k.is_stepped(f, &q);
            let is_phi = matches!(&q, Value::Instr(iid) if *iid == k.phi);
            if is_phi || stepped {
                return Some(Exit {
                    block: b,
                    cmp: cmp_iid,
                    counter_idx: ci,
                    stepped,
                    widened,
                    stay: if side == 0 { stay } else { ranges::swap(stay) },
                    bound,
                    out,
                });
            }
        }
    }
    None
}

/// Whether every way from the head back to it passes through `b`.
fn every_round(inner: &loops::Loop, b: BlockId, f: &Function) -> bool {
    if b == inner.head { return true; }
    let mut seen: HashSet<BlockId> = HashSet::default();
    let mut work: VecDeque<BlockId> = VecDeque::new();
    work.push_back(inner.head);
    seen.insert(inner.head);
    while let Some(x) = work.pop_front() {
        if inner.latches.contains(&x) {
            return false; // a way back without passing b
        }
        if let Some(tid) = f.terminator(x) {
            for s in f.successors_of(tid) {
                if s != b && s != inner.head && inner.blocks.contains(&s) && seen.insert(s) {
                    work.push_back(s);
                }
            }
        }
    }
    true
}
