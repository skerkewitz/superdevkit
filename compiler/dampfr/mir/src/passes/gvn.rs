//! Global value numbering along the dominator tree. Direct port of `dampf.mir.Gvn`.
//!
//! A pure instruction (Bin, Cmp, Cast, PtrAdd) that computes what a dominating one already
//! computed is replaced by it. A non-volatile Load whose address and type were already loaded
//! or stored, with nothing in between that may write there, is replaced by the known value.
//! "In between" is followed through straight-line code only — a block whose only predecessor
//! is the block before it.
//!
//! The `writes_memory` table is shared across the module: a Call whose callee writes nothing
//! does not clear the load cache; a Call whose callee may write, or whose target is unknown,
//! clears it.

use crate::cfg;
use crate::mir::*;
use dampfr_frontend::collections::HashMap;

/// Maps function index → whether that function may write memory. A function that only reads
/// (no Store, no Copy, no Call to a writer) is memory-safe for the load cache.
pub fn writes_memory(m: &Module) -> HashMap<usize, bool> {
    let mut memo: HashMap<usize, bool> = HashMap::default();
    for i in 0..m.functions.len() {
        writes(m, i, &mut memo);
    }
    memo
}

fn writes(m: &Module, f_idx: usize, memo: &mut HashMap<usize, bool>) -> bool {
    if let Some(&b) = memo.get(&f_idx) { return b; }
    // Optimistic assumption while this one is being looked at — no recursion anyway.
    memo.insert(f_idx, true);
    let f = &m.functions[f_idx];
    if f.is_asm { return true; }   // hand-written assembly may write anything
    let mut w = false;
    for b in &f.blocks {
        for iid in &b.instrs {
            let n = &f.nodes[iid.0];
            match &n.op {
                Op::Store { .. } | Op::Copy { .. } => { w = true; }
                Op::Call { callee } => {
                    let callee_idx = m.by_name.get(callee).copied();
                    match callee_idx {
                        None => { w = true; }
                        Some(ci) => { if writes(m, ci, memo) { w = true; } }
                    }
                }
                _ => {}
            }
            if w { break; }
        }
        if w { break; }
    }
    memo.insert(f_idx, w);
    w
}

/// Runs Gvn on one function; returns whether anything changed.
pub fn run(m: &Module, f: &mut Function, writes: &HashMap<usize, bool>) -> bool {
    let idoms = cfg::idoms(f);
    let children = cfg::dom_children(f, &idoms);
    let mut state = Gvn {
        module_writes: writes,
        module: m,
        replaced: HashMap::default(),
        exprs: HashMap::default(),
    };
    state.walk(f, BlockId(0), &children, HashMap::default());
    let changed = !state.replaced.is_empty();
    let replaced = state.replaced;
    cfg::replace_uses(f, &replaced);
    changed
}

struct Gvn<'a> {
    module_writes: &'a HashMap<usize, bool>,
    module: &'a Module,
    replaced: HashMap<InstrId, Value>,
    exprs: HashMap<ExprKey, HashedValue>,
}

/// A load-cache key: the address value and the type that was loaded/stored.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
struct LoadKey {
    address: HashedValue,
    ty: MType,
}

/// An expression-cache key: the operator tag, result type, and canonical operand list.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
struct ExprKey {
    what: &'static str,
    detail: i32, // encodes BinOp, Pred, or CastKind
    ty: MType,
    operands: Vec<HashedValue>,
}

/// A `Value` wrapper with structural Hash+Eq. The `Value` type is Clone but not Hash because of
/// its String fields; here we fold them in explicitly.
#[derive(Clone, Debug)]
enum HashedValue {
    Const(MType, i64),
    Param(ParamId),
    GlobalAddr(String),
    SlotAddr(SlotId),
    Undef(MType),
    Instr(InstrId),
}

impl HashedValue {
    fn from(v: &Value) -> Self {
        match v {
            Value::Const { ty, bits, .. } => HashedValue::Const(*ty, *bits),
            Value::Param(p) => HashedValue::Param(*p),
            Value::GlobalAddr(s) => HashedValue::GlobalAddr(s.clone()),
            Value::SlotAddr(s) => HashedValue::SlotAddr(*s),
            Value::Undef(t) => HashedValue::Undef(*t),
            Value::Instr(i) => HashedValue::Instr(*i),
        }
    }
    fn is_undef(&self) -> bool { matches!(self, HashedValue::Undef(_)) }
    fn is_const(&self) -> bool { matches!(self, HashedValue::Const(..)) }
    fn to_value(&self) -> Value {
        match self {
            HashedValue::Const(t, b) => Value::constant(*t, *b),
            HashedValue::Param(p) => Value::Param(*p),
            HashedValue::GlobalAddr(s) => Value::GlobalAddr(s.clone()),
            HashedValue::SlotAddr(s) => Value::SlotAddr(*s),
            HashedValue::Undef(t) => Value::Undef(*t),
            HashedValue::Instr(i) => Value::Instr(*i),
        }
    }
}

impl std::hash::Hash for HashedValue {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        core::mem::discriminant(self).hash(state);
        match self {
            HashedValue::Const(t, b) => { t.hash(state); b.hash(state); }
            HashedValue::Param(p) => p.hash(state),
            HashedValue::GlobalAddr(s) => s.hash(state),
            HashedValue::SlotAddr(s) => s.hash(state),
            HashedValue::Undef(t) => t.hash(state),
            HashedValue::Instr(i) => i.hash(state),
        }
    }
}

impl PartialEq for HashedValue {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (HashedValue::Const(t1, b1), HashedValue::Const(t2, b2)) => t1 == t2 && b1 == b2,
            (HashedValue::Param(a), HashedValue::Param(b)) => a == b,
            (HashedValue::GlobalAddr(a), HashedValue::GlobalAddr(b)) => a == b,
            (HashedValue::SlotAddr(a), HashedValue::SlotAddr(b)) => a == b,
            (HashedValue::Undef(a), HashedValue::Undef(b)) => a == b,
            (HashedValue::Instr(a), HashedValue::Instr(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for HashedValue {}

impl<'a> Gvn<'a> {
    fn walk(
        &mut self,
        f: &mut Function,
        b: BlockId,
        children: &HashMap<BlockId, Vec<BlockId>>,
        mut loads: HashMap<LoadKey, HashedValue>,
    ) {
        let mut added: Vec<ExprKey> = Vec::new();
        let instrs = f.blocks[b.0].instrs.clone();
        for iid in instrs {
            self.resolve(f, iid);
            let n = &f.nodes[iid.0];
            match &n.op {
                Op::Bin(op) => {
                    let commutative = is_bin_commutative(*op);
                    let k = Self::expr_key("bin", bin_detail(*op), n.ty, &n.ops, commutative);
                    self.pure(iid, k, commutative, &mut added);
                }
                Op::Cmp(pred) => {
                    let commutative = matches!(pred, Pred::Eq | Pred::Ne);
                    let k = Self::expr_key("cmp", pred_detail(*pred), n.ty, &n.ops, commutative);
                    self.pure(iid, k, commutative, &mut added);
                }
                Op::Cast(kind) => {
                    let k = Self::expr_key("cast", cast_detail(*kind), n.ty, &n.ops, false);
                    self.pure(iid, k, false, &mut added);
                }
                Op::PtrAdd => {
                    let k = Self::expr_key("ptradd", 0, n.ty, &n.ops, false);
                    self.pure(iid, k, false, &mut added);
                }
                Op::Load { is_volatile: false } => {
                    let addr = HashedValue::from(&n.ops[0]);
                    let ty = n.ty;
                    let key = LoadKey { address: addr, ty };
                    if let Some(known) = loads.get(&key) {
                        self.replaced.insert(iid, known.to_value());
                    } else {
                        loads.insert(key, HashedValue::Instr(iid));
                    }
                }
                Op::Store { is_volatile } => {
                    let addr = n.ops[0].clone();
                    let val_ty = n.ops[1].ty(f);
                    let val = n.ops[1].clone();
                    let is_vol = *is_volatile;
                    kill_with_f(&mut loads, f, &addr, val_ty.size());
                    if !is_vol {
                        let hv = HashedValue::from(&val);
                        loads.insert(LoadKey { address: HashedValue::from(&addr), ty: val_ty }, hv);
                    }
                }
                Op::Copy { .. } => {
                    loads.clear();
                }
                Op::Call { callee } => {
                    let clear = match self.module.by_name.get(callee) {
                        Some(ci) => *self.module_writes.get(ci).unwrap_or(&true),
                        None => true,
                    };
                    if clear { loads.clear(); }
                }
                _ => {}
            }
        }
        // Recurse the dominator children; straight-line code (single predecessor) keeps the
        // load cache, anything else starts empty.
        if let Some(cs) = children.get(&b) {
            for c in cs.clone() {
                let carry = if f.blocks[c.0].preds.len() == 1 { loads.clone() } else { HashMap::default() };
                self.walk(f, c, children, carry);
            }
        }
        for k in added {
            self.exprs.remove(&k);
        }
    }

    fn resolve(&self, f: &mut Function, iid: InstrId) {
        for k in 0..f.nodes[iid.0].ops.len() {
            let mut v = f.nodes[iid.0].ops[k].clone();
            while let Value::Instr(d) = &v {
                match self.replaced.get(d) {
                    Some(next) => v = next.clone(),
                    None => break,
                }
            }
            if !Value::same(&v, &f.nodes[iid.0].ops[k]) {
                f.nodes[iid.0].ops[k] = v;
            }
        }
    }

    fn expr_key(what: &'static str, detail: i32, ty: MType, ops: &[Value], commutative: bool) -> ExprKey {
        let mut operands: Vec<HashedValue> = ops.iter().map(HashedValue::from).collect();
        // Canonicalise commutative binary ops: a Const operand goes to the right.
        if commutative && operands.len() == 2 && operands[0].is_const() && !operands[1].is_const() {
            operands.swap(0, 1);
        }
        ExprKey { what, detail, ty, operands }
    }

    fn pure(&mut self, iid: InstrId, k: ExprKey, commutative: bool, added: &mut Vec<ExprKey>) {
        if k.operands.iter().any(|v| v.is_undef()) { return; }
        let mut found = self.exprs.get(&k).cloned();
        if found.is_none() && commutative && k.operands.len() == 2 {
            let swapped = ExprKey {
                what: k.what, detail: k.detail, ty: k.ty,
                operands: vec![k.operands[1].clone(), k.operands[0].clone()],
            };
            found = self.exprs.get(&swapped).cloned();
        }
        if let Some(known) = found {
            self.replaced.insert(iid, known.to_value());
        } else {
            self.exprs.insert(k.clone(), HashedValue::Instr(iid));
            added.push(k);
        }
    }
}

fn is_bin_commutative(op: BinOp) -> bool {
    matches!(op, BinOp::Add | BinOp::Mul | BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Abds)
}

fn bin_detail(op: BinOp) -> i32 {
    match op {
        BinOp::Add => 0, BinOp::Sub => 1, BinOp::Mul => 2, BinOp::Udiv => 3, BinOp::Sdiv => 4,
        BinOp::Urem => 5, BinOp::Srem => 6, BinOp::And => 7, BinOp::Or => 8, BinOp::Xor => 9,
        BinOp::Shl => 10, BinOp::Lshr => 11, BinOp::Ashr => 12, BinOp::Abds => 13,
    }
}

fn pred_detail(p: Pred) -> i32 {
    match p {
        Pred::Eq => 0, Pred::Ne => 1, Pred::Ult => 2, Pred::Ule => 3, Pred::Ugt => 4, Pred::Uge => 5,
        Pred::Slt => 6, Pred::Sle => 7, Pred::Sgt => 8, Pred::Sge => 9,
    }
}

fn cast_detail(k: CastKind) -> i32 {
    match k {
        CastKind::Zext => 0, CastKind::Sext => 1, CastKind::Trunc => 2,
        CastKind::PtrToInt => 3, CastKind::IntToPtr => 4,
    }
}

// ------------------------------------------------------------------ alias analysis

/// A named base (global / slot) plus a constant offset, or an opaque pointer+variable offset.
#[derive(Clone, Debug)]
struct Location {
    base: Value,
    offset: i64,
    exact: bool,
}

impl Location {
    fn named(&self) -> bool {
        matches!(self.base, Value::GlobalAddr(_) | Value::SlotAddr(_))
    }
}

pub fn locate(f: &Function, address: &Value) -> AliasLocation {
    locate_impl(f, address)
}

/// Public structural view of `Location` — used by Licm's alias analysis.
#[derive(Clone, Debug)]
pub struct AliasLocation {
    pub base: Value,
    pub offset: i64,
    pub exact: bool,
}

fn locate_impl(f: &Function, address: &Value) -> AliasLocation {
    let mut offset: i64 = 0;
    let mut exact = true;
    let mut v = address.clone();
    loop {
        match &v {
            Value::Instr(iid) => {
                let n = &f.nodes[iid.0];
                if matches!(n.op, Op::PtrAdd) {
                    match &n.ops[1] {
                        Value::Const { ty, bits, .. } => { offset += ty.signed(*bits); }
                        _ => { exact = false; }
                    }
                    v = n.ops[0].clone();
                    continue;
                }
                break;
            }
            _ => break,
        }
    }
    if !exact && !matches!(v, Value::GlobalAddr(_) | Value::SlotAddr(_)) {
        return AliasLocation { base: address.clone(), offset: 0, exact: true };
    }
    AliasLocation { base: v, offset, exact }
}

/// Same, but using the internal Location shape. Keeps `AliasLocation` as the public API.
fn locate_internal(_f_unused: &(), address_loc: AliasLocation) -> Location {
    Location { base: address_loc.base, offset: address_loc.offset, exact: address_loc.exact }
}

pub fn may_overlap(f: &Function, a: &Value, size_a: i32, b: &Value, size_b: i32) -> bool {
    let la = locate_internal(&(), locate_impl(f, a));
    let lb = locate_internal(&(), locate_impl(f, b));
    if base_eq(&la.base, &lb.base) {
        return !la.exact || !lb.exact
            || (la.offset < lb.offset + size_b as i64 && lb.offset < la.offset + size_a as i64);
    }
    !(la.named() && lb.named())
}

fn base_eq(a: &Value, b: &Value) -> bool { Value::same(a, b) }

fn kill_with_f(loads: &mut HashMap<LoadKey, HashedValue>, f: &Function, address: &Value, size: i32) {
    loads.retain(|k, _| {
        let k_addr = k.address.to_value();
        !may_overlap(f, &k_addr, k.ty.size(), address, size)
    });
}
