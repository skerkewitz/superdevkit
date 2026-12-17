//! Value range analysis. Direct port of `dampf.mir.Ranges`.
//!
//! See the Java class doc for the full picture. In short: for every integer value of a
//! function, two intervals (signed and unsigned); joined over φs, iterated to fixpoint with
//! widening after [`WIDEN_AFTER`] changes, then narrowed. Sources: constants, operations
//! (interval arithmetic in each reading), and the conditions of branches.

use crate::analysis::counted_loops::{self, CountedLoops, Oracle};
use crate::cfg;
use crate::loops;
use crate::mir::{
    BinOp, Block, BlockId, CastKind, Function, InstrId, MType, Module, Op, ParamId, Pred, Value,
};
use crate::interpret::Observer;
use dampfr_frontend::collections::HashMap;
use std::sync::Arc;

/// Changes of one value before it is widened.
pub const WIDEN_AFTER: u32 = 24;
/// Rounds of narrowing after the widened fixpoint.
pub const NARROW_ROUNDS: u32 = 8;

// ---------------------------------------------------------------- Range and Both

pub use crate::range::Range;

/// The signed and the unsigned interval of one value (for an i1 both are 0..1).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Both {
    pub s: Range,
    pub u: Range,
}

impl Both {
    fn join(&self, o: Option<Both>) -> Both {
        match o { Some(o) => Both { s: self.s.join(&o.s), u: self.u.join(&o.u) }, None => *self }
    }

    /// What both say; `None` if that is nothing (no execution gets there).
    fn meet(&self, o: &Both) -> Option<Both> {
        let a = self.s.meet(&o.s)?;
        let b = self.u.meet(&o.u)?;
        Some(Both { s: a, u: b })
    }
}

// ---------------------------------------------------------------- utilities

pub fn is_int(t: MType) -> bool {
    matches!(t, MType::I1 | MType::I8 | MType::I16 | MType::I32)
}

/// The signed reading's whole range (0..1 for an i1).
pub fn full(t: MType) -> Range {
    if t == MType::I1 { return Range::new(0, 1); }
    let w = t.bits();
    Range::new(-(1_i64 << (w - 1)), (1_i64 << (w - 1)) - 1)
}

/// The unsigned reading's whole range.
pub fn ufull(t: MType) -> Range {
    if t == MType::I1 { Range::new(0, 1) } else { Range::new(0, (1_i64 << t.bits()) - 1) }
}

fn whole(t: MType) -> Both { Both { s: full(t), u: ufull(t) } }

/// The values of an unsigned interval as signed numbers of `t`, if one interval (else all).
pub(crate) fn signed_of(u: Range, t: MType) -> Range {
    if t == MType::I1 { return u; }
    let m = 1_i64 << t.bits();
    let smax = (m >> 1) - 1;
    if u.hi <= smax { return u; }
    if u.lo > smax { Range::new(u.lo - m, u.hi - m) } else { full(t) }
}

/// The values of a signed interval as unsigned numbers of `t`, if one interval (else all).
pub(crate) fn unsigned_of(s: Range, t: MType) -> Range {
    if t == MType::I1 || s.lo >= 0 { return s; }
    let m = 1_i64 << t.bits();
    if s.hi < 0 { Range::new(s.lo + m, s.hi + m) } else { ufull(t) }
}

/// Each reading tightened by the other where it lies on one side of the sign change.
fn reduce(mut s: Range, mut u: Range, t: MType) -> Both {
    for _ in 0..2 {
        let s2 = s.meet(&signed_of(u, t));
        let u2 = u.meet(&unsigned_of(s, t));
        let (Some(s2), Some(u2)) = (s2, u2) else {
            break; // no value is both: no execution gets here, any answer will do
        };
        s = s2;
        u = u2;
    }
    Both { s, u }
}

fn point_of_const(ty: MType, bits: i64) -> Both {
    let s = if ty == MType::I1 { bits } else { ty.signed(bits) };
    let u = if ty == MType::I1 { bits } else { bits & ((1_i64 << ty.bits()) - 1) };
    Both { s: Range::new(s, s), u: Range::new(u, u) }
}

pub fn negate(p: Pred) -> Pred {
    match p {
        Pred::Eq => Pred::Ne, Pred::Ne => Pred::Eq,
        Pred::Ult => Pred::Uge, Pred::Uge => Pred::Ult,
        Pred::Ule => Pred::Ugt, Pred::Ugt => Pred::Ule,
        Pred::Slt => Pred::Sge, Pred::Sge => Pred::Slt,
        Pred::Sle => Pred::Sgt, Pred::Sgt => Pred::Sle,
    }
}

/// `x pred y` as `y pred' x`.
pub fn swap(p: Pred) -> Pred {
    match p {
        Pred::Ult => Pred::Ugt, Pred::Ugt => Pred::Ult,
        Pred::Ule => Pred::Uge, Pred::Uge => Pred::Ule,
        Pred::Slt => Pred::Sgt, Pred::Sgt => Pred::Slt,
        Pred::Sle => Pred::Sge, Pred::Sge => Pred::Sle,
        _ => p,
    }
}

// ---------------------------------------------------------------- Value key

/// A value a condition can say something about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    Const(MType, i64),
    Param(ParamId),
    Undef(MType),
    Instr(InstrId),
    /// Of a global or a slot: no integer, so nothing is ever known of it.
    Address,
}

fn key_of(v: &Value) -> Key {
    match v {
        Value::Const { ty, bits, .. } => Key::Const(*ty, *bits),
        Value::Param(p) => Key::Param(*p),
        Value::GlobalAddr(_) | Value::SlotAddr(_) => Key::Address,
        Value::Undef(t) => Key::Undef(*t),
        Value::Instr(i) => Key::Instr(*i),
    }
}

/// What conditions say of values: the interval a value is in, and a constant it is not.
#[derive(Clone, Default, Debug)]
struct Facts {
    refine: HashMap<Key, Both>,
    not_equal: HashMap<Key, i64>,
}

// ---------------------------------------------------------------- Ranges

#[derive(Clone)]
pub struct Ranges {
    /// By the instruction's id.
    range: Vec<Option<Both>>,
    /// What holds in each block, by its id. A block that learns nothing shares its dominator's.
    facts: Vec<Option<Arc<Facts>>>,
    /// Loop counters: Phi instr id → index into `loops_`.
    counters: HashMap<InstrId, usize>,
    /// What each counter's loop said in the last evaluation of the counter.
    counted: HashMap<InstrId, Both>,
    /// Counted loops (immutable after construction).
    loops_: Vec<counted_loops::Loop>,
    /// Ranges of a first pass, for conditions between two values (`None` in the first pass).
    prior: Option<Vec<Option<Both>>>,
    variable_conditions: bool,
    rounds: u32,
}

impl Ranges {
    /// Build the analysis for a function. Match Java `new Ranges(f)`.
    pub fn analyze(f: &Function) -> Ranges {
        let idom = cfg::idoms(f);
        let rpo = cfg::reverse_postorder(f);
        let loops_ = CountedLoops::find_with(f, &idom);
        let mut counters: HashMap<InstrId, usize> = HashMap::default();
        for (li, l) in loops_.iter().enumerate() {
            for c in &l.counters {
                counters.insert(c.phi, li);
            }
        }
        let mut this = Ranges {
            range: Vec::new(),
            facts: Vec::new(),
            counters,
            counted: HashMap::default(),
            loops_,
            prior: None,
            variable_conditions: false,
            rounds: 0,
        };
        this.solve(f, &idom, &rpo);
        if this.variable_conditions {
            // a second pass: a condition between two values (r < n) bounds each by the other's
            // range from the first pass, which holds for every execution
            this.prior = Some(std::mem::take(&mut this.range));
            this.counted.clear();
            this.rounds = 0;
            this.solve(f, &idom, &rpo);
        }
        this
    }

    pub fn rounds(&self) -> u32 { self.rounds }

    /// The signed range of a value where it is defined (`None`: an instruction never reached).
    pub fn of(&self, f: &Function, v: &Value) -> Option<Range> {
        self.both(f, v).map(|b| b.s)
    }

    /// The unsigned range of a value where it is defined (`None`: an instruction never reached).
    pub fn of_unsigned(&self, f: &Function, v: &Value) -> Option<Range> {
        self.both(f, v).map(|b| b.u)
    }

    /// The signed range of `v` as seen in block `b`: what the conditions on the way to `b` add.
    pub fn at(&self, f: &Function, v: &Value, b: BlockId) -> Option<Range> {
        self.both_at(f, v, b).map(|r| r.s)
    }

    /// The unsigned range of `v` as seen in block `b`.
    pub fn at_unsigned(&self, f: &Function, v: &Value, b: BlockId) -> Option<Range> {
        self.both_at(f, v, b).map(|r| r.u)
    }

    /// Follows a change of the function's block ids (what was known in a block that is gone
    /// goes): `new_ids` is the result of [`cfg::remove_unreachable_renumbering`]. Java's maps
    /// are keyed by the block objects, which keep their identity.
    pub fn renumber_blocks(&mut self, new_ids: &HashMap<BlockId, BlockId>) {
        for (old, facts) in std::mem::take(&mut self.facts).into_iter().enumerate() {
            let Some(new) = new_ids.get(&BlockId(old)) else { continue };
            if self.facts.len() <= new.0 {
                self.facts.resize(new.0 + 1, None);
            }
            self.facts[new.0] = facts;
        }
        // only the solver reads the loops, and their blocks have the old ids
        self.loops_.clear();
        self.counters.clear();
    }

    // ------------------------------------------------- queries

    fn both(&self, f: &Function, v: &Value) -> Option<Both> {
        match v {
            Value::Const { ty, bits, .. } => if is_int(*ty) { Some(point_of_const(*ty, *bits)) } else { None },
            Value::Instr(i) => self.range.get(i.0).copied().flatten(),
            Value::Param(p) => {
                let t = v.ty(f);
                if is_int(t) {
                    if let Some(k) = f.param_known.get(p).copied() {
                        return Some(reduce(k, ufull(t), t));
                    }
                    Some(whole(t))
                } else {
                    None
                }
            }
            _ => if is_int(v.ty(f)) { Some(whole(v.ty(f))) } else { None },
        }
    }

    fn both_at(&self, f: &Function, v: &Value, b: BlockId) -> Option<Both> {
        let mut r = self.both(f, v)?;
        let t = v.ty(f);
        if let Some(Some(facts)) = self.facts.get(b.0) {
            let k = key_of(v);
            if let Some(c) = facts.refine.get(&k) {
                r = match r.meet(c) {
                    Some(x) => reduce(x.s, x.u, t),
                    None => r, // empty: b cannot be reached; any answer will do
                };
            }
            if let Some(&ne) = facts.not_equal.get(&k) {
                r = cut(r, ne, t);
            }
        }
        // a cast defined before a condition on its operand: in b it is the cast of what b
        // knows of the operand (zext(n) made before the test n < 13, read after it)
        if let Value::Instr(iid) = v {
            let n = &f.nodes[iid.0];
            if let Op::Cast(kind) = n.op {
                if is_int(n.ops[0].ty(f))
                    && matches!(kind, CastKind::Zext | CastKind::Sext | CastKind::Trunc)
                {
                    if let Some(o) = self.both_at(f, &n.ops[0], b) {
                        let x = r.meet(&cast(f, kind, *iid, o));
                        if let Some(x) = x {
                            r = reduce(x.s, x.u, t);
                        }
                    }
                }
            }
        }
        Some(r)
    }

    fn prior_of(&self, f: &Function, v: &Value) -> Option<Both> {
        match v {
            Value::Const { ty, bits, .. } => if is_int(*ty) { Some(point_of_const(*ty, *bits)) } else { None },
            Value::Instr(i) => self.prior.as_ref().and_then(|p| p.get(i.0).copied().flatten()),
            Value::Param(p) => {
                if let Some(k) = f.param_known.get(p).copied() {
                    let t = v.ty(f);
                    return Some(reduce(k, ufull(t), t));
                }
                if is_int(v.ty(f)) { Some(whole(v.ty(f))) } else { None }
            }
            _ => if is_int(v.ty(f)) { Some(whole(v.ty(f))) } else { None },
        }
    }

    // ------------------------------------------------- solver

    fn solve(&mut self, f: &Function, idom: &HashMap<BlockId, BlockId>, rpo: &[BlockId]) {
        self.range = vec![None; f.nodes.len()];
        self.facts = vec![None; f.blocks.len()];
        // first: what each block knows from the branch at the one entry predecessor
        for &b in rpo {
            let mut facts = if b == f.entry() { Arc::default() } else { self.facts[idom[&b].0].clone().unwrap_or_default() };
            // the edge from the one predecessor that is not a back edge: its condition holds in b
            let mut entries = f.blocks[b.0].preds.iter().filter(|&&p| p == b || !loops::dominates(b, p, idom));
            if let (Some(&p), None) = (entries.next(), entries.next()) {
                if p != b {
                    if let Some(c) = condition(f, p, b) {
                        self.variable_conditions |= c.between_values(f);
                        self.learn(f, &c, Arc::make_mut(&mut facts));
                    }
                }
            }
            self.facts[b.0] = Some(facts);
        }
        // and what each edge into a block with φs adds: that stays the same from round to round
        let mut edges: HashMap<(BlockId, BlockId), Facts> = HashMap::default();
        for &b in rpo {
            for iid in &f.blocks[b.0].instrs {
                let Op::Phi { from } = &f.nodes[iid.0].op else { continue };
                for &p in from {
                    if let (false, Some(c)) = (edges.contains_key(&(p, b)), condition(f, p, b)) {
                        let mut facts = Facts::default();
                        self.learn(f, &c, &mut facts);
                        edges.insert((p, b), facts);
                    }
                }
            }
        }

        let mut changes: HashMap<InstrId, u32> = HashMap::default();
        let mut changed = true;
        while changed {
            changed = false;
            self.rounds += 1;
            for &b in rpo {
                for &iid in &f.blocks[b.0].instrs {
                    let t = f.nodes[iid.0].ty;
                    if !is_int(t) { continue; }
                    let (r, counted_upd) = self.eval(f, iid, b, &edges);
                    if let Some(c) = counted_upd { self.counted.insert(iid, c); }
                    let Some(r) = r else { continue };
                    let old = self.range[iid.0];
                    let mut next = r.join(old);
                    if Some(next) != old {
                        let n = {
                            let e = changes.entry(iid).or_insert(0);
                            *e += 1;
                            *e
                        };
                        if n > WIDEN_AFTER {
                            if let Some(old) = old {
                                // widen the ends that moved, not the others
                                next = Both {
                                    s: widen(next.s, old.s, full(t)),
                                    u: widen(next.u, old.u, ufull(t)),
                                };
                                // a counter keeps what its loop says, unless that moves on
                                let is_phi = matches!(f.nodes[iid.0].op, Op::Phi { .. });
                                let c = if is_phi && n <= 2 * WIDEN_AFTER {
                                    self.counted.get(&iid).copied()
                                } else { None };
                                if let Some(c) = c {
                                    if let Some(kept) = next.meet(&c) {
                                        next = reduce(kept.s, kept.u, t);
                                    }
                                }
                            }
                        }
                        if Some(next) != old {
                            self.range[iid.0] = Some(next);
                            changed = true;
                        }
                    }
                }
            }
        }

        // Narrowing: see Java doc.
        for _ in 0..NARROW_ROUNDS {
            let mut narrower = false;
            for &b in rpo {
                for &iid in &f.blocks[b.0].instrs {
                    let Some(old) = self.range[iid.0] else { continue };
                    let (r, _) = self.eval(f, iid, b, &edges);
                    let both = r.and_then(|r| r.meet(&old));
                    let t = f.nodes[iid.0].ty;
                    let both = both.map(|x| reduce(x.s, x.u, t));
                    if let Some(both) = both {
                        if both != old {
                            self.range[iid.0] = Some(both);
                            narrower = true;
                        }
                    }
                }
            }
            if !narrower { break; }
        }
    }

    // ------------------------------------------------- conditions

    /// Adds to `facts` what `c` says of the values it compares.
    fn learn(&self, f: &Function, c: &Condition, facts: &mut Facts) {
        let Condition { pred, x, y } = *c;
        let (xt, yt) = (x.ty(f), y.ty(f));
        if pred == Pred::Ne && is_int(xt) && xt != MType::I1 {
            if let Value::Const { bits, .. } = y {
                facts.not_equal.insert(key_of(x), *bits);
            } else if let Value::Const { bits, .. } = x {
                facts.not_equal.insert(key_of(y), *bits);
            }
        }
        let m = &mut facts.refine;
        if let Value::Const { bits, .. } = y {
            constrain(m, x, pred, *bits, xt);
        } else if let Value::Const { bits, .. } = x {
            constrain(m, y, swap(pred), *bits, yt);
        } else if c.between_values(f) && self.prior.is_some() {
            bound(m, x, pred, self.prior_of(f, y), xt);
            bound(m, y, swap(pred), self.prior_of(f, x), yt);
        }
    }

    // ------------------------------------------------- transfer

    fn eval(&self, f: &Function, iid: InstrId, b: BlockId, edges: &HashMap<(BlockId, BlockId), Facts>) -> (Option<Both>, Option<Both>) {
        let n = &f.nodes[iid.0];
        let t = n.ty;
        match &n.op {
            Op::Phi { from } => {
                let mut r: Option<Both> = None;
                for (k, pred) in from.iter().enumerate() {
                    let op = &n.ops[k];
                    let Some(o) = self.both_at(f, op, *pred) else { continue };
                    // what the edge pred -> b adds: pred's branch condition
                    let edge = edges.get(&(*pred, b));
                    let e = edge.and_then(|e| e.refine.get(&key_of(op)));
                    let x = e.and_then(|e| o.meet(e)).unwrap_or(o);
                    let xcut = match edge.and_then(|e| e.not_equal.get(&key_of(op))) {
                        Some(&ne) => cut(x, ne, t),
                        None => x,
                    };
                    r = Some(xcut.join(r));
                }
                if let Some(k) = f.phi_known.get(&iid).copied() {
                    let known = reduce(k, ufull(t), t);
                    let both = r.and_then(|r| r.meet(&known));
                    r = Some(both.unwrap_or(known));
                }
                let mut counted_upd: Option<Both> = None;
                if let (Some(&li), Some(mut rv)) = (self.counters.get(&iid), r) {
                    let l = &self.loops_[li];
                    let counter_idx = l.counters.iter().position(|c| c.phi == iid)
                        .expect("iid in counters map must be a counter of its loop");
                    let oracle = OracleRanges { ranges: self, f };
                    let iv = l.interval(counter_idx, &oracle, f);
                    let c = Both {
                        s: iv.signed.unwrap_or_else(|| full(t)),
                        u: iv.unsigned.unwrap_or_else(|| ufull(t)),
                    };
                    counted_upd = Some(c);
                    if let Some(both) = rv.meet(&c) { rv = both; }
                    r = Some(rv);
                }
                let out = r.map(|r| reduce(r.s, r.u, t));
                (out, counted_upd)
            }
            Op::Bin(bop) => {
                let a = self.both_at(f, &n.ops[0], b);
                let c = self.both_at(f, &n.ops[1], b);
                let out = match (a, c) {
                    (Some(a), Some(c)) => Some(reduce(bin(*bop, t, a.s, c.s), ubin(*bop, t, a.u, c.u), t)),
                    _ => None,
                };
                (out, None)
            }
            Op::Cmp(_) => (Some(Both { s: Range::new(0, 1), u: Range::new(0, 1) }), None),
            Op::Cast(kind) => {
                let a = self.both_at(f, &n.ops[0], b);
                let out = if a.is_none() && is_int(n.ops[0].ty(f)) {
                    None
                } else {
                    Some(cast(f, *kind, iid, a.unwrap_or(whole(n.ops[0].ty(f)))))
                };
                (out, None)
            }
            _ => (Some(whole(t)), None),
        }
    }
}

/// The comparison that holds on an edge.
struct Condition<'a> {
    pred: Pred,
    x: &'a Value,
    y: &'a Value,
}

impl Condition<'_> {
    /// Whether neither side is a constant (and they are integers).
    fn between_values(&self, f: &Function) -> bool {
        let is_const = |v: &Value| matches!(v, Value::Const { .. });
        let t = self.x.ty(f);
        !is_const(self.x) && !is_const(self.y) && is_int(t) && t != MType::I1
    }
}

/// What the branch at the end of `p` says where it goes to `b`.
fn condition(f: &Function, p: BlockId, b: BlockId) -> Option<Condition<'_>> {
    let branch = &f.nodes[f.terminator(p)?.0];
    let Op::Branch { if_true, if_false, .. } = branch.op else { return None };
    let Value::Instr(cmp) = branch.ops[0] else { return None };
    let cmp = &f.nodes[cmp.0];
    let Op::Cmp(pred) = cmp.op else { return None };
    (if_true != if_false).then(|| Condition {
        pred: if b == if_true { pred } else { negate(pred) },
        x: &cmp.ops[0],
        y: &cmp.ops[1],
    })
}

// Oracle for CountedLoops using a Ranges instance.
struct OracleRanges<'a> {
    ranges: &'a Ranges,
    f: &'a Function,
}
impl<'a> Oracle for OracleRanges<'a> {
    fn at(&self, v: &Value, b: BlockId, unsigned: bool) -> Option<Range> {
        let both = self.ranges.both_at(self.f, v, b)?;
        Some(if unsigned { both.u } else { both.s })
    }
}

// ---------------------------------------------------------------- misc helpers

/// `r` without the value whose bits are `k`, where `k` is an end of an interval.
fn cut(r: Both, k: i64, t: MType) -> Both {
    let sv = t.signed(k);
    let uv = k & ((1_i64 << t.bits()) - 1);
    let s = if r.s.lo == sv && r.s.hi > sv { Range::new(sv + 1, r.s.hi) }
            else if r.s.hi == sv && r.s.lo < sv { Range::new(r.s.lo, sv - 1) }
            else { r.s };
    let u = if r.u.lo == uv && r.u.hi > uv { Range::new(uv + 1, r.u.hi) }
            else if r.u.hi == uv && r.u.lo < uv { Range::new(r.u.lo, uv - 1) }
            else { r.u };
    if s == r.s && u == r.u { r } else { reduce(s, u, t) }
}

fn widen(next: Range, old: Range, whole: Range) -> Range {
    Range {
        lo: if next.lo < old.lo { whole.lo } else { next.lo },
        hi: if next.hi > old.hi { whole.hi } else { next.hi },
    }
}

/// `x pred y`, where `y` lies in `r`: `x` is bounded by `r`'s end on the far side, in pred's reading.
fn bound(m: &mut HashMap<Key, Both>, x: &Value, pred: Pred, r: Option<Both>, xt: MType) {
    let Some(r) = r else { return };
    let end = match pred {
        Pred::Slt | Pred::Sle => Some(r.s.hi),
        Pred::Sgt | Pred::Sge => Some(r.s.lo),
        Pred::Ult | Pred::Ule => Some(r.u.hi),
        Pred::Ugt | Pred::Uge => Some(r.u.lo),
        _ => None,
    };
    if let Some(end) = end {
        constrain(m, x, pred, xt.wrap(end), xt);
    }
}

/// `x pred k`: a signed comparison bounds x's signed reading, an unsigned one its unsigned.
fn constrain(m: &mut HashMap<Key, Both>, x: &Value, pred: Pred, kbits: i64, t: MType) {
    if !is_int(t) || t == MType::I1 { return; }
    let all = full(t);
    let uall = ufull(t);
    let s = t.signed(kbits);
    let u = kbits & uall.hi;
    let sr = match pred {
        Pred::Eq => Range::new(s, s),
        Pred::Slt => Range::new(all.lo, s - 1),
        Pred::Sle => Range::new(all.lo, s),
        Pred::Sgt => Range::new(s + 1, all.hi),
        Pred::Sge => Range::new(s, all.hi),
        _ => all,
    };
    let ur = match pred {
        Pred::Eq => Range::new(u, u),
        Pred::Ult => Range::new(0, u - 1),
        Pred::Ule => Range::new(0, u),
        Pred::Ugt => Range::new(u + 1, uall.hi),
        Pred::Uge => Range::new(u, uall.hi),
        _ => uall, // NE gives no interval
    };
    if sr.lo > sr.hi || ur.lo > ur.hi || pred == Pred::Ne {
        return; // never true (or no interval): nothing to learn
    }
    let old = m.get(&key_of(x)).copied();
    let c = Both { s: sr, u: ur };
    let both = match old { Some(o) => o.meet(&c), None => Some(c) };
    if let Some(both) = both {
        m.insert(key_of(x), reduce(both.s, both.u, t));
    }
}

// ---------------------------------------------------------------- transfer functions for bin/cast

/// `[lo, hi]` if it fits the type, else the type's whole range (the result wraps).
fn fit(lo: i64, hi: i64, t: MType) -> Range {
    let all = full(t);
    if lo >= all.lo && hi <= all.hi { Range { lo, hi } } else { all }
}

pub(crate) fn bin(op: BinOp, t: MType, a: Range, b: Range) -> Range {
    let w = t.bits() as i64;
    let all = full(t);
    match op {
        BinOp::Add => fit(a.lo + b.lo, a.hi + b.hi, t),
        BinOp::Sub => fit(a.lo - b.hi, a.hi - b.lo, t),
        BinOp::Abds => {
            // |d| of the true difference d, which wraps where it passes the type's top
            let lo = a.lo - b.hi;
            let hi = a.hi - b.lo;
            if lo >= 0 { fit(lo, hi, t) }
            else if hi <= 0 { fit(-hi, -lo, t) }
            else { fit(0, (-lo).max(hi), t) }
        }
        BinOp::Mul => {
            let p1 = a.lo * b.lo;
            let p2 = a.lo * b.hi;
            let p3 = a.hi * b.lo;
            let p4 = a.hi * b.hi;
            fit(p1.min(p2).min(p3.min(p4)), p1.max(p2).max(p3.max(p4)), t)
        }
        BinOp::And => {
            if a.lo >= 0 && b.lo >= 0 { Range::new(0, a.hi.min(b.hi)) }
            else if a.lo >= 0 { Range::new(0, a.hi) }
            else if b.lo >= 0 { Range::new(0, b.hi) }
            else { all }
        }
        BinOp::Or | BinOp::Xor => {
            if a.lo >= 0 && b.lo >= 0 {
                let m = a.hi.max(b.hi);
                Range::new(0, if m == 0 { 0 } else { (highest_one_bit(m) << 1) - 1 })
            } else { all }
        }
        BinOp::Shl => {
            if b.lo == b.hi && b.lo >= 0 && b.lo < w {
                fit(a.lo << b.lo, a.hi << b.lo, t)
            } else { all }
        }
        BinOp::Ashr => {
            if b.lo == b.hi && b.lo >= 0 {
                let k = b.lo.min(w - 1);
                Range::new(a.lo >> k, a.hi >> k)
            } else {
                Range::new(a.lo.min(0), a.hi.max(0))
            }
        }
        BinOp::Lshr => {
            if a.lo >= 0 {
                if b.lo == b.hi && b.lo >= 0 {
                    if b.lo >= w { Range::new(0, 0) } else { Range::new(a.lo >> b.lo, a.hi >> b.lo) }
                } else {
                    Range::new(0, a.hi)
                }
            } else if b.lo == b.hi && b.lo >= 1 && b.lo < w {
                Range::new(0, ((1_i64 << w) - 1) >> b.lo)
            } else { all }
        }
        BinOp::Udiv => {
            if a.lo >= 0 && b.lo >= 1 { Range::new(a.lo / b.hi, a.hi / b.lo) }
            else if a.lo >= 0 { Range::new(0, a.hi) }
            else { all }
        }
        BinOp::Urem => {
            if b.lo >= 1 {
                let hi = b.hi - 1;
                Range::new(0, if a.lo >= 0 { hi.min(a.hi) } else { hi })
            } else if a.lo >= 0 { Range::new(0, a.hi) } else { all }
        }
        BinOp::Sdiv => {
            if b.lo >= 1 {
                let lo = (a.lo / b.lo).min(a.lo / b.hi);
                let hi = (a.hi / b.lo).max(a.hi / b.hi);
                fit(lo, hi, t)
            } else { all }
        }
        BinOp::Srem => {
            if b.lo >= 1 {
                let m = b.hi - 1;
                Range::new(if a.lo < 0 { (-m).max(a.lo) } else { 0 },
                           if a.hi > 0 { m.min(a.hi) } else { 0 })
            } else { all }
        }
    }
}

/// `[lo, hi]` as unsigned numbers of `t`, wrapped once if every value wraps, else the whole range.
fn ufit(lo: i64, hi: i64, t: MType) -> Range {
    let m = 1_i64 << t.bits();
    if lo >= 0 && hi < m { Range::new(lo, hi) }
    else if lo >= m && hi < 2 * m { Range::new(lo - m, hi - m) }
    else if hi < 0 && lo >= -m { Range::new(lo + m, hi + m) }
    else { ufull(t) }
}

pub(crate) fn ubin(op: BinOp, t: MType, a: Range, b: Range) -> Range {
    if t == MType::I1 { return bin(op, t, a, b); }
    let w = t.bits() as i64;
    let all = ufull(t);
    match op {
        BinOp::Add => ufit(a.lo + b.lo, a.hi + b.hi, t),
        BinOp::Sub => ufit(a.lo - b.hi, a.hi - b.lo, t),
        BinOp::Mul => if a.hi != 0 && b.hi > i64::MAX / a.hi { all } else { ufit(a.lo * b.lo, a.hi * b.hi, t) },
        BinOp::And => Range::new(0, a.hi.min(b.hi)),
        BinOp::Or => Range::new(a.lo.max(b.lo), ones(a.hi.max(b.hi))),
        BinOp::Xor => Range::new(0, ones(a.hi.max(b.hi))),
        BinOp::Shl => if b.lo == b.hi && b.lo < w && (a.hi >> (62 - b.lo)) == 0 { ufit(a.lo << b.lo, a.hi << b.lo, t) } else { all },
        BinOp::Lshr => if b.lo == b.hi {
            if b.lo >= w { Range::new(0, 0) } else { Range::new(a.lo >> b.lo, a.hi >> b.lo) }
        } else { Range::new(0, a.hi) },
        BinOp::Udiv => if b.lo >= 1 { Range::new(a.lo / b.hi, a.hi / b.lo) } else { Range::new(0, a.hi) },
        BinOp::Urem => if b.lo >= 1 { Range::new(0, (b.hi - 1).min(a.hi)) } else { Range::new(0, a.hi) },
        BinOp::Ashr | BinOp::Sdiv | BinOp::Srem | BinOp::Abds => all,
    }
}

fn ones(v: i64) -> i64 { if v == 0 { 0 } else { (highest_one_bit(v) << 1) - 1 } }

fn highest_one_bit(v: i64) -> i64 {
    if v <= 0 { 0 } else { 1_i64 << (63 - (v as u64).leading_zeros() as i64) }
}

fn cast(f: &Function, kind: CastKind, cast_iid: InstrId, a: Both) -> Both {
    let from = f.nodes[cast_iid.0].ops[0].ty(f);
    let to = f.nodes[cast_iid.0].ty;
    match kind {
        CastKind::Zext => {
            if from == MType::I1 { Both { s: a.s, u: a.s } } else { Both { s: a.u, u: a.u } }
        }
        CastKind::Sext => {
            let r = if from == MType::I1 { Range::new(-a.s.hi, -a.s.lo) } else { a.s }; // 1 becomes -1
            reduce(r, unsigned_of(r, to), to)
        }
        CastKind::Trunc => {
            if to == MType::I1 {
                let r = if a.s.lo >= 0 && a.s.hi <= 1 { a.s } else { Range::new(0, 1) };
                Both { s: r, u: r }
            } else {
                let all = full(to);
                let uall = ufull(to);
                reduce(
                    if a.s.within(all.lo, all.hi) { a.s } else { all },
                    if a.u.within(0, uall.hi) { a.u } else { uall },
                    to,
                )
            }
        }
        _ => whole(to),
    }
}

// Suppress "field never used" where the struct is kept for parity but not wired into the
// public API yet.
#[allow(dead_code)]
fn _ensure_used(_: Block) {}

// ---------------------------------------------------------------- the checker

/// An [`Observer`] for the interpreter that panics where a value lies outside what the range analysis says of its
/// instruction, or a parameter outside its known range: the analysis is wrong. The analysis of each function is
/// made once, before the run. Java's `Ranges.checker`.
pub fn checker(m: &Module) -> Checker<'_> {
    let ranges = m.functions.iter().map(|f| {
        let r = Ranges::analyze(f);
        (0..f.nodes.len()).map(|i| r.range.get(i).copied().flatten()).collect()
    }).collect();
    Checker { module: m, ranges }
}

/// See [`checker`].
pub struct Checker<'a> {
    module: &'a Module,
    /// By function, then by instruction.
    ranges: Vec<Vec<Option<Both>>>,
}

/// A value of type `t` as a signed and as an unsigned number (a truth value is both 0 or 1).
fn readings(t: MType, bits: i64) -> (i64, i64) {
    if t == MType::I1 { (bits, bits) } else { (t.signed(bits), bits & ((1i64 << t.bits()) - 1)) }
}

impl Observer for Checker<'_> {
    fn value(&mut self, f: usize, id: InstrId, bits: i64) {
        let Some(g) = self.ranges[f].get(id.0).copied().flatten() else { return };
        let function = &self.module.functions[f];
        let instr = &function.nodes[id.0];
        let (v, u) = readings(instr.ty, bits);
        if !g.s.contains(v) || !g.u.contains(u) {
            let block = instr.block.map_or(String::new(), |b| format!(" in {}", function.blocks[b.0].name));
            panic!("range analysis is wrong: {}{block} of {} gave {v} (unsigned {u}), outside {} (unsigned {}) ({})",
                crate::printer::instr_text_bare(function, id), function.name, g.s, g.u, instr.pos);
        }
    }

    fn param(&mut self, f: usize, p: ParamId, bits: i64) {
        let function = &self.module.functions[f];
        let t = function.params[p.0].ty;
        if let Some(known) = function.param_known.get(&p) && is_int(t) {
            let (v, _) = readings(t, bits);
            if !known.contains(v) {
                panic!("range analysis is wrong: parameter {} of {} is {v}, outside {known}", function.params[p.0].name,
                    function.name);
            }
        }
    }
}
