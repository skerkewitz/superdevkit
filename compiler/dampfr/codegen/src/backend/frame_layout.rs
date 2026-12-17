//! Rust port of `dampf.backend.FrameLayout`: where the values of one function live in its frame
//! and which instructions the code generator folds into others.
//!
//! See the Java class doc for the full picture. In short: values whose lifetimes do not overlap
//! share a place — liveness over the blocks, an interference graph, greedy colouring by byte
//! ranges. A comparison only its block's branch uses is "fused" (evaluated at the branch); a load
//! or store at `ptradd p, c` with a small nonneg `c` is "folded" (not computed on its own);
//! transparent casts (zero-extension, i16 truncation, i32↔ptr) have no place either.

use dampfr_mir::analysis::Ranges;
use dampfr_mir::mir::{BinOp, BlockId, CastKind, Function, InstrId, MType, Op, ParamId, Pred, SlotId, Value};
use dampfr_frontend::collections::{HashMap, HashSet};

// --------------------------------------------------------------------- bit set

/// Dense bit set over `0..n`, matching `java.util.BitSet` for the uses here (set, clear, or,
/// equals, next-set-bit, clone).
#[derive(Clone, Debug, PartialEq, Eq)]
struct BitSet {
    bits: Vec<u64>,
    len: usize,
}

impl BitSet {
    fn with_len(n: usize) -> Self {
        BitSet { bits: vec![0; n.div_ceil(64)], len: n }
    }
    fn set(&mut self, i: usize) {
        self.bits[i / 64] |= 1u64 << (i % 64);
    }
    fn clear(&mut self, i: usize) {
        self.bits[i / 64] &= !(1u64 << (i % 64));
    }
    fn or(&mut self, other: &BitSet) {
        for (a, b) in self.bits.iter_mut().zip(&other.bits) {
            *a |= *b;
        }
    }
    fn iter(&self) -> BitSetIter<'_> {
        BitSetIter { s: self, next: 0 }
    }
}

struct BitSetIter<'a> {
    s: &'a BitSet,
    next: usize,
}

impl<'a> Iterator for BitSetIter<'a> {
    type Item = usize;
    fn next(&mut self) -> Option<usize> {
        while self.next < self.s.len {
            let w = self.next / 64;
            let b = self.next % 64;
            let masked = self.s.bits[w] & (!0u64 << b);
            if masked != 0 {
                let idx = w * 64 + masked.trailing_zeros() as usize;
                self.next = idx + 1;
                return Some(idx);
            }
            self.next = (w + 1) * 64;
        }
        None
    }
}

// --------------------------------------------------------------------- keys

/// Something that gets a frame offset: a parameter, a stack slot, or a value instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrameKey {
    Param(ParamId),
    Slot(SlotId),
    Instr(InstrId),
}

// --------------------------------------------------------------------- Address, OffsetIndex, ConstAddress

/// Where a load or store goes: `base` (a pointer, or a global or frame slot) plus a constant
/// `offset`, plus an `index` (an i16 in X) if the base is a global or slot indexed by a value.
#[derive(Clone, Debug)]
pub struct Address {
    pub base: Value,
    pub offset: i32,
    pub index: Option<Value>,
}

/// An index of a global of the form `i + k` (constant k, value i): the k goes into the operand
/// (`sta a+k,x`) and X holds i.
#[derive(Clone, Debug)]
pub struct OffsetIndex {
    pub index: Value,
    pub offset: i32,
}

/// A pointer made from a number, `(volatile uint8_t *)0x210B`: `inttoptr` of a constant, maybe
/// plus a 16-bit index that is never negative and stays in the same bank. The access goes to
/// that address directly (long addressing, with X for the index) instead of through dampf_ptr.
/// `sum`: the instruction that adds them (None without an index).
#[derive(Clone, Debug)]
pub struct ConstAddress {
    pub address: i64,
    pub index: Option<Value>,
    pub sum: Option<InstrId>,
}

// --------------------------------------------------------------------- FrameLayout

/// Analysis result: fold/fuse sets, places (by offset), per-phi incoming offset, total size.
///
/// Does not keep a reference to the `Function` or `Ranges` — callers pass them to the methods
/// that need them (as the Java class would via its own field references). Keeping the state
/// owned makes the common pattern "build once, consult many times" straightforward in Rust.
pub struct FrameLayout {
    /// Comparisons whose only use is their block's branch: evaluated at the branch.
    pub fused: HashSet<InstrId>,
    /// Instructions the generator does not compute (ptradd folded into a load/store, etc.).
    pub folded: HashSet<InstrId>,
    /// The steps done in memory, `x + 1` or `x - 1` of an i8 or i16 variable's value stored right
    /// back: one INC or DEC of the variable, mapped to the store it replaces (Java: `steps`).
    pub steps: HashMap<InstrId, InstrId>,
    /// The stores those steps replace (Java: `stepStores`).
    pub step_stores: HashSet<InstrId>,
    /// Frame offsets: for params, slots and values that get a place.
    pub offset: HashMap<FrameKey, i32>,
    /// For each `Phi` that got a place, the offset of its predecessors' incoming copy — always
    /// equal to the phi's own offset (B2: the copies coalesce).
    pub incoming: HashMap<InstrId, i32>,
    pub size: i32,
    /// The end of the parameters and slots; places the code colours begin at this offset.
    pub slots_end: i32,
    values: Vec<InstrId>,
    index: HashMap<InstrId, usize>,
    live_in: HashMap<BlockId, BitSet>,
    live_out_: HashMap<BlockId, BitSet>,
}

impl FrameLayout {
    pub fn new(f: &Function, ranges: &Ranges) -> Self {
        let mut this = FrameLayout {
            fused: HashSet::default(),
            folded: HashSet::default(),
            steps: HashMap::default(),
            step_stores: HashSet::default(),
            offset: HashMap::default(),
            incoming: HashMap::default(),
            size: 0,
            slots_end: 0,
            values: Vec::new(),
            index: HashMap::default(),
            live_in: HashMap::default(),
            live_out_: HashMap::default(),
        };
        this.find_folds(f, ranges);
        this.find_steps(f, ranges);
        for (pi, p) in f.params.iter().enumerate() {
            this.offset.insert(FrameKey::Param(ParamId(pi)), this.size);
            this.size += bytes(p.ty);
        }
        for (si, s) in f.slots.iter().enumerate() {
            this.offset.insert(FrameKey::Slot(SlotId(si)), this.size);
            this.size += s.size.max(1);
        }
        this.slots_end = this.size;
        for (bi, b) in f.blocks.iter().enumerate() {
            let _ = bi;
            for iid in &b.instrs {
                if this.needs_place(f, *iid) {
                    this.index.insert(*iid, this.values.len());
                    this.values.push(*iid);
                }
            }
        }
        this.live_out_ = this.compute_live_out(f, ranges);
        let g = this.interference(f, ranges);
        this.colour(f, g);
        for b in &f.blocks {
            for iid in &b.instrs {
                if matches!(f.nodes[iid.0].op, Op::Phi { .. }) {
                    if let Some(&o) = this.offset.get(&FrameKey::Instr(*iid)) {
                        this.incoming.insert(*iid, o);
                    }
                }
            }
        }
        this
    }

    fn needs_place(&self, f: &Function, iid: InstrId) -> bool {
        f.nodes[iid.0].ty != MType::Void
            && !self.fused.contains(&iid)
            && !self.folded.contains(&iid)
            && !self.steps.contains_key(&iid)
    }

    // -------------------------------------------------- what the code generator folds

    /// Where a load or store goes.
    pub fn address(&self, f: &Function, ranges: &Ranges, v: &Value) -> Address {
        let mut base = v.clone();
        let mut off: i32 = 0;
        if let Value::Instr(pid) = v {
            if is_ptradd(f, *pid) && foldable(f, *pid) {
                let p = &f.nodes[pid.0];
                base = p.ops[0].clone();
                let k = &p.ops[1];
                if let Value::Const { ty, bits, .. } = k {
                    off = ty.signed(*bits) as i32;
                }
            }
        }
        if let Value::Instr(qid) = &base {
            if is_ptradd(f, *qid) {
                let q = *qid;
                let has_index = self.indexable(f, ranges, q)
                    || (off == 0 && self.pointer_indexable(f, ranges, q) && self.folded.contains(&q));
                if has_index {
                    if let Some(s) = self.offset_index(f, ranges, q) {
                        let qn = &f.nodes[q.0];
                        return Address { base: qn.ops[0].clone(), offset: off + s.offset, index: Some(s.index) };
                    }
                    let qn = &f.nodes[q.0];
                    return Address { base: qn.ops[0].clone(), offset: off, index: Some(qn.ops[1].clone()) };
                }
            }
        }
        if let Some(c) = self.const_address(f, ranges, &base) {
            if let Some(idx) = c.index.clone() {
                if let Some(sum_id) = c.sum {
                    if !self.folded.contains(&sum_id) {
                        // the sum is computed: X holds it; its index may have been forwarded in A
                        return Address { base: Value::constant(MType::I32, 0), offset: off, index: Some(Value::Instr(sum_id)) };
                    }
                }
                return Address { base: Value::constant(MType::I32, c.address), offset: off, index: Some(idx) };
            }
            return Address { base: Value::constant(MType::I32, c.address), offset: off, index: None };
        }
        Address { base, offset: off, index: None }
    }

    /// `offsetIndex`'s shape, used when the sum is folded.
    pub fn offset_index(&self, f: &Function, ranges: &Ranges, q: InstrId) -> Option<OffsetIndex> {
        let qn = &f.nodes[q.0];
        if let Value::Instr(bid) = &qn.ops[1] {
            if let Op::Bin(BinOp::Add) = f.nodes[bid.0].op {
                if self.folded.contains(bid) {
                    return offset_sum(f, ranges, q);
                }
            }
        }
        None
    }

    /// What X holds for an indexed access through `q`: the offset-index's index if there is one,
    /// else `q.op(1)` itself.
    pub fn index_of(&self, f: &Function, ranges: &Ranges, q: InstrId) -> Value {
        if let Some(s) = self.offset_index(f, ranges, q) {
            s.index
        } else {
            f.nodes[q.0].ops[1].clone()
        }
    }

    pub fn const_address(&self, f: &Function, ranges: &Ranges, v: &Value) -> Option<ConstAddress> {
        let Value::Instr(cid) = v else { return None };
        let cn = &f.nodes[cid.0];
        let Op::Cast(CastKind::IntToPtr) = cn.op else { return None };
        let mut x = cn.ops[0].clone();
        let mut signed = false;
        loop {
            let Value::Instr(zid) = &x else { break };
            let zn = &f.nodes[zid.0];
            match zn.op {
                Op::Cast(CastKind::Zext) => { x = zn.ops[0].clone(); }
                Op::Cast(CastKind::Sext) => { signed = true; x = zn.ops[0].clone(); }
                _ => break,
            }
        }
        if let Value::Const { bits, .. } = x {
            let a = bits & 0xFFFFFF;
            return if a == bits { Some(ConstAddress { address: a, index: None, sum: None }) } else { None };
        }
        let Value::Instr(bid) = &x else { return None };
        let bn = &f.nodes[bid.0];
        if !matches!(bn.op, Op::Bin(BinOp::Add)) || bn.ty != MType::I16 { return None; }
        let (k_val, i_val) = match (&bn.ops[0], &bn.ops[1]) {
            (Value::Const { .. }, Value::Const { .. }) => return None,
            (Value::Const { bits, .. }, other) => (*bits, other.clone()),
            (other, Value::Const { bits, .. }) => (*bits, other.clone()),
            _ => return None,
        };
        let r = ranges.at(f, &i_val, bn.block.unwrap())?;
        let max = if signed { 0x7FFF } else { 0xFFFF };
        if r.lo >= 0 && k_val + r.hi <= max {
            Some(ConstAddress { address: k_val, index: Some(i_val), sum: Some(*bid) })
        } else {
            None
        }
    }

    pub fn indexable(&self, f: &Function, ranges: &Ranges, q: InstrId) -> bool {
        let qn = &f.nodes[q.0];
        let base_ok = matches!(qn.ops[0], Value::GlobalAddr(_) | Value::SlotAddr(_));
        if !base_ok { return false; }
        if matches!(qn.ops[1], Value::Const { .. }) { return false; }
        if qn.ops[1].ty(f) != MType::I16 { return false; }
        let r = ranges.at(f, &qn.ops[1], qn.block.unwrap());
        if let Some(r) = r {
            if r.lo >= 0 { return true; }
        }
        self.only_accessed(f, q)
    }

    fn only_accessed(&self, f: &Function, q: InstrId) -> bool {
        // Build user map lazily — same shape as Java's cached `users` field. Here we recompute
        // on every call; the pass runs twice at most per instruction in practice.
        let users = build_users(f);
        let mut cache: HashMap<InstrId, bool> = HashMap::default();
        only_accessed_rec(f, q, &users, &mut cache)
    }

    pub fn pointer_indexable(&self, f: &Function, ranges: &Ranges, q: InstrId) -> bool {
        let qn = &f.nodes[q.0];
        let p = &qn.ops[0];
        let is_instr_or_param = matches!(p, Value::Instr(_) | Value::Param(_));
        if !is_instr_or_param { return false; }
        if self.const_address(f, ranges, p).is_some() { return false; }
        if let Value::Instr(iid) = p {
            if transparent(f, *iid) { return false; }
        }
        if matches!(qn.ops[1], Value::Const { .. }) { return false; }
        if qn.ops[1].ty(f) != MType::I16 { return false; }
        let r = ranges.at(f, &qn.ops[1], qn.block.unwrap());
        matches!(r, Some(r) if r.lo >= 0)
    }

    fn find_folds(&mut self, f: &Function, ranges: &Ranges) {
        let mut uses: HashMap<InstrId, u32> = HashMap::default();
        let mut other_use: HashSet<InstrId> = HashSet::default();
        for b in &f.blocks {
            for iid in &b.instrs {
                let n = &f.nodes[iid.0];
                for (k, v) in n.ops.iter().enumerate() {
                    if let Value::Instr(d) = v {
                        *uses.entry(*d).or_insert(0) += 1;
                        let as_address = k == 0 && matches!(n.op, Op::Load { .. } | Op::Store { .. });
                        if is_ptradd(f, *d) && !as_address {
                            other_use.insert(*d);
                        }
                    }
                }
            }
        }
        for (bi, b) in f.blocks.iter().enumerate() {
            let bid = BlockId(bi);
            if let Some(tid) = f.terminator(bid) {
                if let Op::Branch { .. } = f.nodes[tid.0].op {
                    if let Value::Instr(cid) = &f.nodes[tid.0].ops[0] {
                        if let Op::Cmp(_) = f.nodes[cid.0].op {
                            if f.nodes[cid.0].block == Some(bid)
                                && uses.get(cid).copied() == Some(1)
                            {
                                self.fused.insert(*cid);
                            }
                        }
                    }
                }
            }
            for iid in &b.instrs {
                let fold_as_ptradd = is_ptradd(f, *iid) && foldable(f, *iid) && !other_use.contains(iid);
                let fold_as_cast = transparent(f, *iid);
                if fold_as_ptradd || fold_as_cast {
                    self.folded.insert(*iid);
                }
            }
        }
        // a global indexed by a value, used only as the address of loads and stores (directly or
        // plus a constant): the accesses index with X, the sum is never computed
        let mut only_addresses: HashMap<InstrId, bool> = HashMap::default();
        for b in &f.blocks {
            for iid in &b.instrs {
                let n = &f.nodes[iid.0];
                for (k, v) in n.ops.iter().enumerate() {
                    let Value::Instr(qid) = v else { continue };
                    if !is_ptradd(f, *qid) { continue; }
                    let indexable = self.indexable(f, ranges, *qid);
                    let pindexable = self.pointer_indexable(f, ranges, *qid);
                    if !(indexable || pindexable) { continue; }
                    // through a pointer only directly (Y holds the index, no room for a constant);
                    // through a global: directly as address, or as the base of a folded constant ptradd
                    let ok_direct = k == 0 && matches!(n.op, Op::Load { .. } | Op::Store { .. });
                    let ok_as_folded = indexable && is_ptradd(f, *iid) && k == 0 && self.folded.contains(iid);
                    let ok = ok_direct || ok_as_folded;
                    match only_addresses.get(qid) {
                        Some(&b) => only_addresses.insert(*qid, b && ok),
                        None => only_addresses.insert(*qid, ok),
                    };
                }
            }
        }
        for (q, ok) in &only_addresses {
            if *ok { self.folded.insert(*q); }
        }
        // offset sums i+k used only by folded index sums
        let mut offset_sums: HashMap<InstrId, bool> = HashMap::default();
        for b in &f.blocks {
            for iid in &b.instrs {
                let n = &f.nodes[iid.0];
                for (k, v) in n.ops.iter().enumerate() {
                    let Value::Instr(did) = v else { continue };
                    if !matches!(f.nodes[did.0].op, Op::Bin(BinOp::Add)) { continue; }
                    let ok = k == 1
                        && is_ptradd(f, *iid)
                        && self.folded.contains(iid)
                        && self.indexable(f, ranges, *iid)
                        && offset_sum(f, ranges, *iid).is_some();
                    match offset_sums.get(did) {
                        Some(&b) => offset_sums.insert(*did, b && ok),
                        None => offset_sums.insert(*did, ok),
                    };
                }
            }
        }
        for (d, ok) in &offset_sums {
            if *ok { self.folded.insert(*d); }
        }
        // REG8(0x210B + i) chains: constant + index made into a pointer, used only as an address
        let mut sums: HashMap<InstrId, bool> = HashMap::default();
        for b in &f.blocks {
            for iid in &b.instrs {
                let n = &f.nodes[iid.0];
                let Op::Cast(CastKind::IntToPtr) = n.op else { continue };
                let Some(a) = self.const_address(f, ranges, &Value::Instr(*iid)) else { continue };
                if a.index.is_none() { continue; }
                let mut x = n.ops[0].clone();
                let mut chain: Vec<InstrId> = Vec::new();
                loop {
                    let Value::Instr(zid) = &x else { break };
                    let zn = &f.nodes[zid.0];
                    match zn.op {
                        Op::Cast(CastKind::Zext) | Op::Cast(CastKind::Sext) => {
                            chain.push(*zid);
                            x = zn.ops[0].clone();
                        }
                        _ => break,
                    }
                }
                if let Value::Instr(root) = x { chain.push(root); }
                chain.push(*iid);
                for d in &chain {
                    sums.entry(*d).and_modify(|b| *b = *b && true).or_insert(true);
                }
            }
        }
        // each link of a chain may have no other use than the next link, or (the cast) as address
        for b in &f.blocks {
            for iid in &b.instrs {
                let n = &f.nodes[iid.0];
                for (k, v) in n.ops.iter().enumerate() {
                    let Value::Instr(did) = v else { continue };
                    if !sums.contains_key(did) { continue; }
                    let i_in_chain = sums.contains_key(iid)
                        && matches!(n.op, Op::Cast(_))
                        && !matches!(f.nodes[did.0].op, Op::Cast(CastKind::IntToPtr));
                    let is_address = (k == 0 && matches!(n.op, Op::Load { .. } | Op::Store { .. }))
                        || (is_ptradd(f, *iid) && k == 0 && self.folded.contains(iid));
                    if !i_in_chain && !is_address {
                        sums.insert(*did, false);
                    }
                }
            }
        }
        for (d, ok) in &sums {
            if *ok { self.folded.insert(*d); }
        }
    }

    // -------------------------------------------------- steps in memory

    /// The steps done in memory: `x + 1` or `x - 1` of the value x an i8 or i16 variable holds,
    /// stored right back into the variable, become one INC or DEC of the variable (in 8 bits for an
    /// i8); the variable may be an element at an index (`a[i]--`), which INC and DEC index with X.
    /// The step has no place: besides the store it may only be read by a comparison with 0
    /// that the block's branch makes right after the store ([`Self::step_test`]), and the branch
    /// takes the flags of the INC or DEC. A load of the variable that only such steps read is
    /// folded (never done). Java: `findSteps`.
    fn find_steps(&mut self, f: &Function, ranges: &Ranges) {
        let readers = build_users(f);
        for b in &f.blocks {
            for k in 0..b.instrs.len().saturating_sub(1) {
                let (a, s) = (b.instrs[k], b.instrs[k + 1]);
                if matches!(f.nodes[a.0].op, Op::Bin(_))
                    && matches!(f.nodes[s.0].op, Op::Store { .. })
                    && self.step(f, ranges, a, s)
                    && readers[&a].iter().all(|&u| u == s || self.step_test(f, ranges, u, a, s))
                {
                    self.steps.insert(a, s);
                    self.step_stores.insert(s);
                }
            }
        }
        for b in &f.blocks {
            for a in &b.instrs {
                if self.steps.contains_key(a) {
                    let Value::Instr(l) = f.nodes[a.0].ops[0] else { unreachable!("a step reads a load") };
                    if readers[&l].iter().all(|u| self.steps.contains_key(u)) {
                        self.folded.insert(l); // the load: only steps in memory read it
                    }
                }
            }
        }
    }

    /// Whether `a`, followed by the store `s`, is a step by 1 in memory: a is x + 1 or x - 1 of
    /// the value x a non-volatile load read from a variable, s stores a back there (not volatile
    /// either), and nothing may have written the variable between the load and a
    /// ([`Self::unchanged`]). Java: `step`.
    fn step(&self, f: &Function, ranges: &Ranges, a: InstrId, s: InstrId) -> bool {
        let an = &f.nodes[a.0];
        let sn = &f.nodes[s.0];
        if !matches!(an.op, Op::Bin(BinOp::Add)) || an.ty != MType::I8 && an.ty != MType::I16 {
            return false;
        }
        let Value::Const { bits, .. } = an.ops[1] else { return false };
        let Value::Instr(l) = an.ops[0] else { return false };
        let ln = &f.nodes[l.0];
        if an.ty.signed(bits).abs() != 1
            || !matches!(ln.op, Op::Load { is_volatile: false })
            || ln.ty != an.ty
            || !matches!(sn.op, Op::Store { is_volatile: false })
            || sn.ops[1] != Value::Instr(a)
        {
            return false;
        }
        let at = self.address(f, ranges, &ln.ops[0]);
        let to = self.address(f, ranges, &sn.ops[0]);
        variable(&at) && variable(&to) && same_object(&at.base, &to.base) && at.offset == to.offset
            && at.index == to.index && self.unchanged(f, ranges, l, a, &at)
    }

    /// Whether `u` compares the step `a` with 0 as the flags of INC and DEC tell, and is fused with
    /// the branch that ends the block right after the store `s`: Z for == and !=, N (the sign in
    /// a's width) for a signed < 0 and >= 0. For an element at an index, no successor of the block
    /// has φs: their copies could load X for a loop's counter, and the test could not load the
    /// element again. Java: `stepTest`.
    fn step_test(&self, f: &Function, ranges: &Ranges, u: InstrId, a: InstrId, s: InstrId) -> bool {
        let un = &f.nodes[u.0];
        let Op::Cmp(pred) = un.op else { return false };
        if !self.fused.contains(&u) || un.ops[0] != Value::Instr(a) {
            return false;
        }
        let Value::Const { bits: 0, .. } = un.ops[1] else { return false };
        let flags = matches!(pred, Pred::Eq | Pred::Ne | Pred::Slt | Pred::Sge);
        let sb = f.nodes[s.0].block.expect("a store in a block");
        let code = &f.blocks[sb.0].instrs;
        let k0 = code.iter().position(|&i| i == s).expect("the store in its block");
        if self.address(f, ranges, &f.nodes[s.0].ops[0]).index.is_some() {
            let terminator = f.terminator(sb).expect("a block ends with a terminator");
            for next in f.successors_of(terminator) {
                if f.blocks[next.0].instrs.first().is_some_and(|i| matches!(f.nodes[i.0].op, Op::Phi { .. })) {
                    return false;
                }
            }
        }
        flags && un.block == Some(sb) && k0 + 3 == code.len() && code[k0 + 1] == u
    }

    /// Whether nothing may write the variable at `at` between the load `l` and the step `a`: back
    /// from a through blocks with one predecessor each to l's block (at most 16 blocks), no call,
    /// no copy and no store that may reach the variable. Java: `unchanged`.
    fn unchanged(&self, f: &Function, ranges: &Ranges, l: InstrId, a: InstrId, at: &Address) -> bool {
        let size = f.nodes[l.0].ty.size();
        let lb = f.nodes[l.0].block.expect("a load in a block");
        let mut b = f.nodes[a.0].block.expect("a step in a block");
        let mut end = f.blocks[b.0].instrs.iter().position(|&i| i == a).expect("the step in its block");
        for _ in 0..16 {
            let code = &f.blocks[b.0].instrs;
            let start = if b == lb { code.iter().position(|&i| i == l).expect("the load in its block") + 1 } else { 0 };
            for &i in &code[start.min(end)..end] {
                if self.may_write(f, ranges, i, at, size) {
                    return false;
                }
            }
            if b == lb {
                return true;
            }
            if f.blocks[b.0].preds.len() != 1 {
                return false;
            }
            b = f.blocks[b.0].preds[0];
            end = f.blocks[b.0].instrs.len();
        }
        false
    }

    /// Whether `i` may write one of the `size` bytes of the variable at `at`. Java: `mayWrite`.
    fn may_write(&self, f: &Function, ranges: &Ranges, i: InstrId, at: &Address, size: i32) -> bool {
        let n = &f.nodes[i.0];
        match n.op {
            Op::Call { .. } | Op::Copy { .. } => return true,
            Op::Store { .. } => {}
            _ => return false,
        }
        let to = self.address(f, ranges, &n.ops[0]);
        if !matches!(to.base, Value::GlobalAddr(_) | Value::SlotAddr(_)) {
            return true; // through a pointer, or to a number: anywhere
        }
        if !same_object(&to.base, &at.base) {
            return false;
        }
        to.index.is_some() || at.index.is_some()
            || to.offset < at.offset + size && at.offset < to.offset + n.ops[1].ty(f).size()
    }

    // -------------------------------------------------- liveness

    fn read_value(&self, f: &Function, v: &Value, out: &mut BitSet) {
        if let Value::Instr(d) = v {
            if self.fused.contains(d) || self.folded.contains(d) {
                for v2 in &f.nodes[d.0].ops {
                    self.read_value(f, v2, out);
                }
                return;
            }
        }
        if let Value::Instr(d) = v {
            if let Some(&x) = self.index.get(d) {
                out.set(x);
            }
        }
    }

    fn compute_live_out(&mut self, f: &Function, ranges: &Ranges) -> HashMap<BlockId, BitSet> {
        let n = self.values.len();
        let mut r_in: HashMap<BlockId, BitSet> = HashMap::default();
        let mut r_out: HashMap<BlockId, BitSet> = HashMap::default();
        for (bi, _) in f.blocks.iter().enumerate() {
            r_in.insert(BlockId(bi), BitSet::with_len(n));
            r_out.insert(BlockId(bi), BitSet::with_len(n));
        }
        let mut changed = true;
        while changed {
            changed = false;
            for k in (0..f.blocks.len()).rev() {
                let bid = BlockId(k);
                let mut live = self.exit_live(f, bid, &r_in);
                r_out.insert(bid, live.clone());
                let instrs = f.blocks[k].instrs.clone();
                for j in (0..instrs.len()).rev() {
                    let iid = instrs[j];
                    if let Some(&d) = self.index.get(&iid) {
                        live.clear(d);
                    }
                    self.reads(f, ranges, iid, &mut live);
                }
                if &live != r_in.get(&bid).unwrap() {
                    r_in.insert(bid, live);
                    changed = true;
                }
            }
        }
        self.live_in = r_in;
        r_out
    }

    /// The values the code for instruction `iid` reads (where it reads them). A load or store reads
    /// the base and the index of its address itself, also where the pointer has a place of its own.
    fn reads(&self, f: &Function, ranges: &Ranges, iid: InstrId, out: &mut BitSet) {
        let n = &f.nodes[iid.0];
        if self.fused.contains(&iid) || self.folded.contains(&iid) || matches!(n.op, Op::Phi { .. }) {
            return; // read where they are used, or at the end of the predecessors
        }
        if self.step_stores.contains(&iid) {
            return; // the step wrote the variable
        }
        if let Some(&store) = self.steps.get(&iid) {
            // INC or DEC on the variable itself: no value is read from a place but the index
            let at = self.address(f, ranges, &f.nodes[store.0].ops[0]);
            if let Some(index) = &at.index {
                self.read_value(f, index, out);
            }
            return;
        }
        for (k, v) in n.ops.iter().enumerate() {
            if k == 0 && matches!(n.op, Op::Load { .. } | Op::Store { .. }) {
                let a = self.address(f, ranges, v);
                self.read_value(f, &a.base, out);
                if let Some(index) = &a.index {
                    self.read_value(f, index, out);
                }
            } else {
                self.read_value(f, v, out);
            }
        }
    }

    fn exit_live(&self, f: &Function, b: BlockId, r_in: &HashMap<BlockId, BitSet>) -> BitSet {
        let n = self.values.len();
        let mut live = BitSet::with_len(n);
        let Some(tid) = f.terminator(b) else { return live };
        let succs = f.successors_of(tid);
        let mut seen: HashSet<BlockId> = HashSet::default();
        for s in &succs {
            if !seen.insert(*s) { continue; }
            let mut si = r_in.get(s).cloned().unwrap_or_else(|| BitSet::with_len(n));
            for iid in &f.blocks[s.0].instrs {
                let pn = &f.nodes[iid.0];
                let Op::Phi { from } = &pn.op else { continue };
                if let Some(&x) = self.index.get(iid) { si.clear(x); }
                for (k, blk) in from.iter().enumerate() {
                    if *blk == b {
                        self.read_value(f, &pn.ops[k], &mut live);
                    }
                }
            }
            live.or(&si);
        }
        live
    }

    // -------------------------------------------------- interference and colouring

    fn interference(&self, f: &Function, ranges: &Ranges) -> Vec<BitSet> {
        let n = self.values.len();
        let mut g: Vec<BitSet> = (0..n).map(|_| BitSet::with_len(n)).collect();
        for (bi, b) in f.blocks.iter().enumerate() {
            let bid = BlockId(bi);
            let mut live = self.live_out_.get(&bid).cloned().unwrap_or_else(|| BitSet::with_len(n));
            let instrs = b.instrs.clone();
            for j in (0..instrs.len()).rev() {
                let iid = instrs[j];
                if matches!(f.nodes[iid.0].op, Op::Phi { .. }) {
                    break;
                }
                let mut used = BitSet::with_len(n);
                self.reads(f, ranges, iid, &mut used);
                if let Some(&d) = self.index.get(&iid) {
                    interfere(&mut g, d, &live);
                    if bytes(f.nodes[iid.0].ty) == 4 {
                        interfere(&mut g, d, &used);
                    }
                    live.clear(d);
                }
                live.or(&used);
            }
            let phis = self.phis(f, bid);
            for &p in &phis {
                interfere(&mut g, p, &live);
                for &q in &phis {
                    if p != q {
                        g[p].set(q);
                        g[q].set(p);
                    }
                }
            }
        }
        g
    }

    fn phis(&self, f: &Function, b: BlockId) -> Vec<usize> {
        let mut out = Vec::new();
        for iid in &f.blocks[b.0].instrs {
            if matches!(f.nodes[iid.0].op, Op::Phi { .. }) {
                if let Some(&x) = self.index.get(iid) {
                    out.push(x);
                }
            }
        }
        out
    }

    fn affinities(&self, f: &Function) -> HashMap<usize, Vec<usize>> {
        let mut a: HashMap<usize, Vec<usize>> = HashMap::default();
        for b in &f.blocks {
            for iid in &b.instrs {
                let n = &f.nodes[iid.0];
                if !matches!(n.op, Op::Phi { .. }) { continue; }
                let Some(&pi) = self.index.get(iid) else { continue };
                let pbytes = bytes(n.ty);
                for v in &n.ops {
                    let Value::Instr(opid) = v else { continue };
                    if let Some(&xi) = self.index.get(opid) {
                        if bytes(f.nodes[opid.0].ty) == pbytes {
                            a.entry(pi).or_default().push(xi);
                            a.entry(xi).or_default().push(pi);
                        }
                    }
                }
            }
        }
        a
    }

    fn colour(&mut self, f: &Function, g: Vec<BitSet>) {
        let base = self.size;
        let mut at: Vec<i32> = vec![-1; self.values.len()];
        let partners = self.affinities(f);
        let mut top: i32 = 0;
        for v in 0..self.values.len() {
            let len = bytes(f.nodes[self.values[v].0].ty);
            let mut preferred: Option<i32> = None;
            if let Some(ps) = partners.get(&v) {
                for &x in ps {
                    if at[x] >= 0 && fits(&g, &at, &self.values, v, at[x], len, f) {
                        preferred = Some(at[x]);
                        break;
                    }
                }
            }
            if let Some(p) = preferred {
                at[v] = p;
                top = top.max(p + len);
                self.offset.insert(FrameKey::Instr(self.values[v]), base + p);
                continue;
            }
            let mut o: i32 = 0;
            let mut moved = true;
            while moved {
                moved = false;
                for x in g[v].iter() {
                    let xl = bytes(f.nodes[self.values[x].0].ty);
                    if at[x] >= 0 && at[x] < o + len && o < at[x] + xl {
                        o = at[x] + xl;
                        moved = true;
                    }
                }
            }
            at[v] = o;
            top = top.max(o + len);
            self.offset.insert(FrameKey::Instr(self.values[v]), base + o);
        }
        self.size = base + top;
    }
}

// --------------------------------------------------------------------- helpers

/// i8/i16 → 2 bytes, i32/ptr → 4 bytes. Matches the hardware's 16-bit accumulator.
pub fn bytes(t: MType) -> i32 {
    if t.size() <= 2 { 2 } else { 4 }
}

fn is_ptradd(f: &Function, iid: InstrId) -> bool {
    matches!(f.nodes[iid.0].op, Op::PtrAdd)
}

/// A constant ptradd with a small nonneg offset: safe to fold into the access (Y never carries
/// into the bank).
pub fn foldable(f: &Function, pid: InstrId) -> bool {
    let p = &f.nodes[pid.0];
    if !matches!(p.op, Op::PtrAdd) { return false; }
    let Value::Const { ty, bits, .. } = &p.ops[1] else { return false };
    let o = ty.signed(*bits);
    o >= 0 && o < 0x8000
}

/// A cast whose bytes are its source's: zero extension, truncation to i16, int↔ptr.
pub fn transparent(f: &Function, iid: InstrId) -> bool {
    let n = &f.nodes[iid.0];
    match n.op {
        Op::Cast(CastKind::Zext) | Op::Cast(CastKind::PtrToInt) | Op::Cast(CastKind::IntToPtr) => true,
        Op::Cast(CastKind::Trunc) => n.ty == MType::I16,
        _ => false,
    }
}

fn offset_sum(f: &Function, ranges: &Ranges, qid: InstrId) -> Option<OffsetIndex> {
    let q = &f.nodes[qid.0];
    if !matches!(q.ops[0], Value::GlobalAddr(_)) { return None; }
    let Value::Instr(bid) = &q.ops[1] else { return None };
    let b = &f.nodes[bid.0];
    if !matches!(b.op, Op::Bin(BinOp::Add)) { return None; }
    if b.ty != MType::I16 { return None; }
    let (k_val, i_val) = match (&b.ops[0], &b.ops[1]) {
        (Value::Const { .. }, Value::Const { .. }) => return None,
        (Value::Const { ty, bits, .. }, other) => (MType::I16.signed(ty.signed(*bits)), other.clone()),
        (other, Value::Const { ty, bits, .. }) => (MType::I16.signed(ty.signed(*bits)), other.clone()),
        _ => return None,
    };
    if k_val <= 0 || i_val.ty(f) != MType::I16 { return None; }
    let r = ranges.at_unsigned(f, &i_val, b.block.unwrap())?;
    if r.hi + k_val <= 0xFFFF {
        Some(OffsetIndex { index: i_val, offset: k_val as i32 })
    } else {
        None
    }
}

/// A global or a frame slot, at a constant offset or indexed by a value: INC and DEC reach it without
/// a pointer. Java: `variable`.
fn variable(at: &Address) -> bool {
    matches!(at.base, Value::GlobalAddr(_) | Value::SlotAddr(_))
}

/// The same global (by its symbol) or the same frame slot. Java: `sameObject`.
fn same_object(x: &Value, y: &Value) -> bool {
    matches!(x, Value::GlobalAddr(_) | Value::SlotAddr(_)) && x == y
}

fn build_users(f: &Function) -> HashMap<InstrId, Vec<InstrId>> {
    let mut out: HashMap<InstrId, Vec<InstrId>> = HashMap::default();
    for b in &f.blocks {
        for iid in &b.instrs {
            for v in &f.nodes[iid.0].ops {
                if let Value::Instr(d) = v {
                    out.entry(*d).or_default().push(*iid);
                }
            }
        }
    }
    out
}

fn only_accessed_rec(
    f: &Function,
    q: InstrId,
    users: &HashMap<InstrId, Vec<InstrId>>,
    cache: &mut HashMap<InstrId, bool>,
) -> bool {
    if let Some(&v) = cache.get(&q) { return v; }
    let mut ok = true;
    let empty = Vec::new();
    for &u in users.get(&q).unwrap_or(&empty) {
        let un = &f.nodes[u.0];
        let is_direct_access = access(f, u, q);
        let is_folded_access = is_ptradd(f, u) && {
            match (&un.ops[0], &un.ops[1]) {
                (Value::Instr(a), Value::Const { ty, bits, .. }) if *a == q => {
                    ty.signed(*bits) <= 0 && {
                        let sub = users.get(&u).unwrap_or(&empty);
                        sub.iter().all(|w| access(f, *w, u))
                    }
                }
                _ => false,
            }
        };
        ok &= is_direct_access || is_folded_access;
        if !ok { break; }
    }
    cache.insert(q, ok);
    ok
}

/// Whether `u` is a load or store at address `a` (not one that stores `a`).
fn access(f: &Function, u: InstrId, a: InstrId) -> bool {
    let un = &f.nodes[u.0];
    match un.op {
        Op::Load { .. } => matches!(&un.ops[0], Value::Instr(x) if *x == a),
        Op::Store { .. } => {
            matches!(&un.ops[0], Value::Instr(x) if *x == a)
                && !matches!(&un.ops[1], Value::Instr(x) if *x == a)
        }
        _ => false,
    }
}

fn interfere(g: &mut [BitSet], d: usize, others: &BitSet) {
    for x in others.iter() {
        if x != d {
            g[d].set(x);
            g[x].set(d);
        }
    }
}

fn fits(g: &[BitSet], at: &[i32], values: &[InstrId], v: usize, o: i32, len: i32, f: &Function) -> bool {
    for x in g[v].iter() {
        let xl = bytes(f.nodes[values[x].0].ty);
        if at[x] >= 0 && at[x] < o + len && o < at[x] + xl {
            return false;
        }
    }
    true
}

// --------------------------------------------------------------------- tests

#[cfg(test)]
mod tests;
