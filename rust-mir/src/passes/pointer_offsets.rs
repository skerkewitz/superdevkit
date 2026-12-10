//! Pointer compression. Direct port of `dampf.mir.PointerOffsets`.
//!
//! A pointer phi whose values all point into one global object or frame slot becomes the
//! object's address plus a 16-bit offset phi. The 4-byte pointer, its copies and its
//! additions go; loads and stores through it index the object with X.
//!
//! C's rule that a pointer stays within its object (or just past its end) gives the offset
//! a known range `0..size(root)`; the new 16-bit phi carries this in `phi_known`, so
//! downstream (Ranges + Narrow / RangeNarrow) can see it.

use crate::cfg;
use crate::mir::*;
use crate::range::Range;
use std::collections::HashMap;

/// Internal key for the maps: Value is not Hash + Eq so we need an owned key.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
enum Key {
    Const(MType, i64),
    Param(ParamId),
    Global(String),
    Slot(SlotId),
    Undef(MType),
    Instr(InstrId),
}

fn key_of(v: &Value) -> Key {
    match v {
        Value::Const { ty, bits } => Key::Const(*ty, *bits),
        Value::Param(p) => Key::Param(*p),
        Value::GlobalAddr(s) => Key::Global(s.clone()),
        Value::SlotAddr(s) => Key::Slot(*s),
        Value::Undef(t) => Key::Undef(*t),
        Value::Instr(i) => Key::Instr(*i),
    }
}

/// A root is an actual object (GlobalAddr/SlotAddr) or the sentinel [`Key::Conflict`] for
/// a pointer that may point elsewhere.
#[derive(Clone, Debug)]
enum Root {
    Global(String),
    Slot(SlotId),
    Conflict,
}

impl Root {
    fn same(&self, other: &Root) -> bool {
        match (self, other) {
            (Root::Global(a), Root::Global(b)) => a == b,
            (Root::Slot(a), Root::Slot(b)) => a == b,
            (Root::Conflict, Root::Conflict) => true,
            _ => false,
        }
    }
    fn as_value(&self) -> Value {
        match self {
            Root::Global(s) => Value::GlobalAddr(s.clone()),
            Root::Slot(s) => Value::SlotAddr(*s),
            Root::Conflict => Value::Undef(MType::Ptr),
        }
    }
}

/// Runs PointerOffsets on `f`. Returns whether anything changed.
pub fn run(m: &Module, f: &mut Function) -> bool {
    // 1. Collect pointer phis.
    let mut phis: Vec<InstrId> = Vec::new();
    for b in &f.blocks {
        for iid in &b.instrs {
            let n = &f.nodes[iid.0];
            if matches!(n.op, Op::Phi { .. }) && n.ty == MType::Ptr {
                phis.push(*iid);
            }
        }
    }
    if phis.is_empty() {
        return false;
    }

    // 2. Resolve each phi's root to a fixed point.
    let mut root_of_phi: HashMap<InstrId, Root> = HashMap::new();
    let globals: Vec<&str> = m.globals.iter().map(|g| g.symbol.as_str()).collect();
    let is_global = |sym: &str| globals.iter().any(|g| *g == sym);

    let mut changed = true;
    while changed {
        changed = false;
        for &phi in &phis {
            let Op::Phi { .. } = &f.nodes[phi.0].op else { continue };
            let ops = f.nodes[phi.0].ops.clone();
            let mut r: Option<Root> = None;
            for v in &ops {
                let o = match root_of(f, v, &root_of_phi, &is_global) {
                    Some(x) => x,
                    None => continue, // not known yet, or undef
                };
                r = Some(match r {
                    None => o,
                    Some(cur) => {
                        if cur.same(&o) {
                            cur
                        } else {
                            Root::Conflict
                        }
                    }
                });
            }
            if let Some(r) = r {
                let old = root_of_phi.get(&phi);
                if old.map(|o| !o.same(&r)).unwrap_or(true) {
                    root_of_phi.insert(phi, r);
                    changed = true;
                }
            }
        }
    }

    // 3. For each phi with a non-conflicting root, replace it by `ptradd root, offset_of(phi)`.
    let mut offsets: HashMap<Key, Value> = HashMap::new();
    let mut replaced: HashMap<InstrId, Value> = HashMap::new();
    for &phi in &phis {
        let r = match root_of_phi.get(&phi).cloned() {
            Some(Root::Conflict) | None => continue,
            Some(r) => r,
        };
        // Offset of the phi within r.
        let off = offset_of(f, m, &Value::Instr(phi), &r, &root_of_phi, &mut offsets);
        // Insert `ptradd root, off` before the first non-phi of phi's block.
        let b = f.nodes[phi.0].block.expect("phi has a block");
        let first = first_non_phi(f, b);
        let pos = f.nodes[phi.0].pos.clone();
        let ptr = Instr {
            op: Op::PtrAdd,
            ty: MType::Ptr,
            ops: vec![r.as_value(), off],
            pos,
            block: None,
        };
        let new_id = f.insert_before(first, ptr);
        replaced.insert(phi, Value::Instr(new_id));
    }

    cfg::replace_uses(f, &replaced);
    !replaced.is_empty()
}

/// Size in bytes of the root object (global or frame slot).
fn root_size(m: &Module, f: &Function, r: &Root) -> i64 {
    match r {
        Root::Global(sym) => m
            .globals
            .iter()
            .find(|g| g.symbol == *sym)
            .expect("root global exists")
            .size as i64,
        Root::Slot(sid) => f.slots[sid.0].size as i64,
        Root::Conflict => unreachable!("root_size called on Conflict root"),
    }
}

fn first_non_phi(f: &Function, b: BlockId) -> InstrId {
    for iid in &f.blocks[b.0].instrs {
        if !matches!(f.nodes[iid.0].op, Op::Phi { .. }) {
            return *iid;
        }
    }
    panic!("block {:?} has only phis", b);
}

/// The object a value points into. Returns `None` for values we cannot resolve yet
/// (undef, or a phi whose root is not computed yet).
fn root_of(
    f: &Function,
    v: &Value,
    roots: &HashMap<InstrId, Root>,
    is_global: &impl Fn(&str) -> bool,
) -> Option<Root> {
    match v {
        Value::GlobalAddr(sym) => Some(if is_global(sym) {
            Root::Global(sym.clone())
        } else {
            Root::Conflict
        }),
        Value::SlotAddr(s) => Some(Root::Slot(*s)),
        Value::Undef(_) => None,
        Value::Instr(iid) => {
            let n = &f.nodes[iid.0];
            match &n.op {
                Op::PtrAdd => root_of(f, &n.ops[0], roots, is_global),
                Op::Phi { .. } if n.ty == MType::Ptr => roots.get(iid).cloned(),
                _ => Some(Root::Conflict),
            }
        }
        _ => Some(Root::Conflict),
    }
}

/// The 16-bit offset of a pointer value within its root.
fn offset_of(
    f: &mut Function,
    m: &Module,
    v: &Value,
    r: &Root,
    roots: &HashMap<InstrId, Root>,
    offsets: &mut HashMap<Key, Value>,
) -> Value {
    let k = key_of(v);
    if let Some(off) = offsets.get(&k) {
        return off.clone();
    }
    let result: Value = match v {
        Value::GlobalAddr(_) => Value::Const {
            ty: MType::I16,
            bits: 0,
        },
        Value::SlotAddr(_) => Value::Const {
            ty: MType::I16,
            bits: 0,
        },
        Value::Undef(_) => Value::Undef(MType::I16),
        Value::Instr(iid) => {
            let (op, pos, is_phi, block) = {
                let n = &f.nodes[iid.0];
                (
                    n.op.clone(),
                    n.pos.clone(),
                    matches!(n.op, Op::Phi { .. }),
                    n.block.expect("instr in block"),
                )
            };
            match op {
                Op::PtrAdd => {
                    let base = f.nodes[iid.0].ops[0].clone();
                    let mut kk = f.nodes[iid.0].ops[1].clone();
                    let base_off = offset_of(f, m, &base, r, roots, offsets);
                    if kk.ty(f) == MType::I32 {
                        kk = match kk {
                            Value::Const { bits, .. } => Value::Const {
                                ty: MType::I16,
                                bits,
                            },
                            other => {
                                let cast = Instr {
                                    op: Op::Cast(CastKind::Trunc),
                                    ty: MType::I16,
                                    ops: vec![other],
                                    pos: pos.clone(),
                                    block: None,
                                };
                                let id = f.insert_before(*iid, cast);
                                Value::Instr(id)
                            }
                        };
                    }
                    match &base_off {
                        Value::Const { bits: 0, .. } => kk,
                        _ => {
                            let add = Instr {
                                op: Op::Bin(BinOp::Add),
                                ty: MType::I16,
                                ops: vec![base_off, kk],
                                pos: pos.clone(),
                                block: None,
                            };
                            let id = f.insert_before(*iid, add);
                            Value::Instr(id)
                        }
                    }
                }
                Op::Phi { .. } if is_phi => {
                    // Reserve a new phi id in the phi's block, before resolving its operands.
                    let new_phi_instr = Instr {
                        op: Op::Phi { from: Vec::new() },
                        ty: MType::I16,
                        ops: Vec::new(),
                        pos: pos.clone(),
                        block: None,
                    };
                    let new_id = f.add(block, new_phi_instr);
                    // Within the object, or just past its end (Java: Instr.Phi#known).
                    let size = root_size(m, f, r);
                    f.phi_known.insert(new_id, Range::new(0, size));
                    offsets.insert(k.clone(), Value::Instr(new_id));
                    // Resolve each operand; they may recursively reference back here.
                    let (froms, ops_in): (Vec<BlockId>, Vec<Value>) = match &f.nodes[iid.0].op {
                        Op::Phi { from } => (from.clone(), f.nodes[iid.0].ops.clone()),
                        _ => unreachable!(),
                    };
                    let mut new_froms: Vec<BlockId> = Vec::with_capacity(froms.len());
                    let mut new_ops: Vec<Value> = Vec::with_capacity(ops_in.len());
                    for i in 0..froms.len() {
                        new_froms.push(froms[i]);
                        new_ops.push(offset_of(f, m, &ops_in[i], r, roots, offsets));
                    }
                    let n = &mut f.nodes[new_id.0];
                    if let Op::Phi { from } = &mut n.op {
                        *from = new_froms;
                    }
                    n.ops = new_ops;
                    Value::Instr(new_id)
                }
                _ => panic!("offset_of: not based on {:?}: {:?}", r.as_value(), v),
            }
        }
        _ => panic!("offset_of: not based on root: {:?}", v),
    };
    offsets.insert(k, result.clone());
    result
}
