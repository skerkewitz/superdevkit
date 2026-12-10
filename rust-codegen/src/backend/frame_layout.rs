//! Rust port of `dampf.backend.FrameLayout`: where the values of one function live in its frame
//! and which instructions the code generator folds into others.
//!
//! See the Java class doc for the full picture. In short: values whose lifetimes do not overlap
//! share a place — liveness over the blocks, an interference graph, greedy colouring by byte
//! ranges. A comparison only its block's branch uses is "fused" (evaluated at the branch); a load
//! or store at `ptradd p, c` with a small nonneg `c` is "folded" (not computed on its own);
//! transparent casts (zero-extension, i16 truncation, i32↔ptr) have no place either.

use rust_mir::analysis::Ranges;
use rust_mir::mir::{BinOp, BlockId, CastKind, Function, InstrId, MType, Op, ParamId, SlotId, Value};
use std::collections::{HashMap, HashSet};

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
        BitSet { bits: vec![0; (n + 63) / 64], len: n }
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
            fused: HashSet::new(),
            folded: HashSet::new(),
            offset: HashMap::new(),
            incoming: HashMap::new(),
            size: 0,
            slots_end: 0,
            values: Vec::new(),
            index: HashMap::new(),
            live_in: HashMap::new(),
            live_out_: HashMap::new(),
        };
        this.find_folds(f, ranges);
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
        this.live_out_ = this.compute_live_out(f);
        let g = this.interference(f);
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
        f.nodes[iid.0].ty != MType::Void && !self.fused.contains(&iid) && !self.folded.contains(&iid)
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
                if let Value::Const { ty, bits } = k {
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
                        return Address { base: Value::Const { ty: MType::I32, bits: 0 }, offset: off, index: Some(Value::Instr(sum_id)) };
                    }
                }
                return Address { base: Value::Const { ty: MType::I32, bits: c.address }, offset: off, index: Some(idx) };
            }
            return Address { base: Value::Const { ty: MType::I32, bits: c.address }, offset: off, index: None };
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
        let mut cache: HashMap<InstrId, bool> = HashMap::new();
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
        let mut uses: HashMap<InstrId, u32> = HashMap::new();
        let mut other_use: HashSet<InstrId> = HashSet::new();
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
        let mut only_addresses: HashMap<InstrId, bool> = HashMap::new();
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
        let mut offset_sums: HashMap<InstrId, bool> = HashMap::new();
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
        let mut sums: HashMap<InstrId, bool> = HashMap::new();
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

    fn compute_live_out(&mut self, f: &Function) -> HashMap<BlockId, BitSet> {
        let n = self.values.len();
        let mut r_in: HashMap<BlockId, BitSet> = HashMap::new();
        let mut r_out: HashMap<BlockId, BitSet> = HashMap::new();
        for (bi, _) in f.blocks.iter().enumerate() {
            r_in.insert(BlockId(bi), BitSet::with_len(n));
            r_out.insert(BlockId(bi), BitSet::with_len(n));
        }
        let mut changed = true;
        // We need Ranges for reads_into inside the loop, but Ranges only reads block-local
        // context for `address`. The `address` lookups match Java's behaviour.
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
                    // reads_into needs &Ranges but we don't have it here. We'll stash a reference.
                    self.reads_into_internal(f, iid, &mut live);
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

    /// Variant of `reads_into` that does not need `Ranges`: during liveness we only consult
    /// `fused`/`folded`/`index`, not the ranged `address()` decomposition. For loads and stores
    /// the operand set to track is still the same under the address lowering (base + optional
    /// index), so we walk the operand list directly. That matches Java: `address(v)` is called
    /// inside `reads`, but every value it returns is either in `v`'s operand tree (base, index)
    /// or a constant (which contributes nothing to the live set).
    fn reads_into_internal(&self, f: &Function, iid: InstrId, out: &mut BitSet) {
        let n = &f.nodes[iid.0];
        if self.fused.contains(&iid) || self.folded.contains(&iid) || matches!(n.op, Op::Phi { .. }) {
            return;
        }
        for v in &n.ops {
            self.read_value(f, v, out);
        }
    }

    fn exit_live(&self, f: &Function, b: BlockId, r_in: &HashMap<BlockId, BitSet>) -> BitSet {
        let n = self.values.len();
        let mut live = BitSet::with_len(n);
        let Some(tid) = f.terminator(b) else { return live };
        let succs = f.successors_of(tid);
        let mut seen: HashSet<BlockId> = HashSet::new();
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

    fn interference(&self, f: &Function) -> Vec<BitSet> {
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
                self.reads_into_internal(f, iid, &mut used);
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
        let mut a: HashMap<usize, Vec<usize>> = HashMap::new();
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
    let Value::Const { ty, bits } = &p.ops[1] else { return false };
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
        (Value::Const { ty, bits }, other) => (MType::I16.signed(ty.signed(*bits)), other.clone()),
        (other, Value::Const { ty, bits }) => (MType::I16.signed(ty.signed(*bits)), other.clone()),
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

fn build_users(f: &Function) -> HashMap<InstrId, Vec<InstrId>> {
    let mut out: HashMap<InstrId, Vec<InstrId>> = HashMap::new();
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
                (Value::Instr(a), Value::Const { ty, bits }) if *a == q => {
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
mod tests {
    use super::*;
    use dampf_rs::source::SourcePos;
    use rust_mir::mir::{BranchHint, Instr, MType, Op, Value};
    use std::rc::Rc;

    fn pos() -> SourcePos {
        SourcePos { file: Rc::new("t.c".to_string()), line: 1, col: 1 }
    }

    fn mk_fn(name: &str) -> Function {
        Function::new(name.to_string(), MType::Void, None)
    }

    #[test]
    fn empty_function_has_zero_size() {
        let mut f = mk_fn("f");
        let b0 = f.new_block(Some("entry"));
        f.add(b0, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
        let ranges = Ranges::analyze(&f);
        let fl = FrameLayout::new(&f, &ranges);
        assert_eq!(fl.size, 0);
        assert_eq!(fl.slots_end, 0);
        assert!(fl.fused.is_empty());
        assert!(fl.folded.is_empty());
    }

    #[test]
    fn param_gets_offset_zero() {
        let mut f = mk_fn("f");
        let _p = f.add_param("x".to_string(), MType::I16);
        let b0 = f.new_block(Some("entry"));
        f.add(b0, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
        let ranges = Ranges::analyze(&f);
        let fl = FrameLayout::new(&f, &ranges);
        assert_eq!(fl.offset.get(&FrameKey::Param(ParamId(0))), Some(&0));
        assert_eq!(fl.size, 2);
        assert_eq!(fl.slots_end, 2);
    }

    #[test]
    fn slot_follows_params() {
        let mut f = mk_fn("f");
        let _p = f.add_param("x".to_string(), MType::I32);
        let _s = f.add_slot("buf".to_string(), 10);
        let b0 = f.new_block(Some("entry"));
        f.add(b0, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
        let ranges = Ranges::analyze(&f);
        let fl = FrameLayout::new(&f, &ranges);
        assert_eq!(fl.offset.get(&FrameKey::Param(ParamId(0))), Some(&0));
        assert_eq!(fl.offset.get(&FrameKey::Slot(SlotId(0))), Some(&4));
        assert_eq!(fl.slots_end, 14);
    }

    #[test]
    fn transparent_cast_is_folded() {
        // c = zext i8 const to i16; the cast has no place of its own.
        let mut f = mk_fn("f");
        let b0 = f.new_block(Some("entry"));
        let src = Value::Const { ty: MType::I8, bits: 7 };
        let cast = f.add(b0, Instr {
            op: Op::Cast(CastKind::Zext), ty: MType::I16, ops: vec![src], pos: pos(), block: None,
        });
        // Use cast once so it is not dead-code eliminated later.
        let _add = f.add(b0, Instr {
            op: Op::Bin(BinOp::Add), ty: MType::I16,
            ops: vec![Value::Instr(cast), Value::Const { ty: MType::I16, bits: 1 }],
            pos: pos(), block: None,
        });
        f.add(b0, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
        let ranges = Ranges::analyze(&f);
        let fl = FrameLayout::new(&f, &ranges);
        assert!(fl.folded.contains(&cast));
        assert!(!fl.offset.contains_key(&FrameKey::Instr(cast)));
    }

    #[test]
    fn fused_cmp_used_by_branch_only() {
        let mut f = mk_fn("f");
        let b0 = f.new_block(Some("entry"));
        let b_then = f.new_block(Some("t"));
        let b_else = f.new_block(Some("e"));
        let a = Value::Const { ty: MType::I16, bits: 1 };
        let b = Value::Const { ty: MType::I16, bits: 2 };
        let cmp = f.add(b0, Instr {
            op: Op::Cmp(rust_mir::mir::Pred::Eq), ty: MType::I1,
            ops: vec![a, b], pos: pos(), block: None,
        });
        f.add(b0, Instr {
            op: Op::Branch { if_true: b_then, if_false: b_else, hint: BranchHint::None },
            ty: MType::Void, ops: vec![Value::Instr(cmp)], pos: pos(), block: None,
        });
        f.add(b_then, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
        f.add(b_else, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
        let ranges = Ranges::analyze(&f);
        let fl = FrameLayout::new(&f, &ranges);
        assert!(fl.fused.contains(&cmp));
        assert!(!fl.offset.contains_key(&FrameKey::Instr(cmp)));
    }
}
