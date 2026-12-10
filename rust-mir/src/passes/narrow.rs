//! Narrow — direct port of `dampf.mir.Narrow`.
//!
//! Width narrowing from the types alone. C computes in 32-bit `int` after the integer
//! promotions; most of the game's values are 8 or 16 bits wide. On the 65816 an i32
//! operation costs about twice an i16 one. See the Java class doc for the exact rules.

use crate::cfg;
use crate::dead_code;
use crate::mir::*;
use std::collections::HashMap;

/// Returns whether anything changed.
pub fn run(f: &mut Function) -> bool {
    let mut n = Narrow {
        replaced: HashMap::new(),
        changed: false,
        uses: dead_code::use_counts(f),
    };
    let block_ids: Vec<BlockId> = (0..f.blocks.len()).map(BlockId).collect();
    for b in block_ids {
        let snapshot: Vec<InstrId> = f.blocks[b.0].instrs.clone();
        for iid in snapshot {
            n.resolve_operands(f, iid);
            let r = n.rewrite(f, iid);
            if let Some(v) = r {
                // Skip when rewrite returned the instruction itself (null path — no change).
                if !matches!(&v, Value::Instr(j) if *j == iid) {
                    n.replaced.insert(iid, v);
                }
            }
        }
    }
    cfg::replace_uses(f, &n.replaced);
    n.changed || !n.replaced.is_empty()
}

struct Narrow {
    replaced: HashMap<InstrId, Value>,
    changed: bool,
    uses: HashMap<InstrId, usize>,
}

impl Narrow {
    fn resolve_operands(&self, f: &mut Function, iid: InstrId) {
        let n = f.nodes[iid.0].ops.len();
        for k in 0..n {
            let mut cur = f.nodes[iid.0].ops[k].clone();
            while let Value::Instr(d) = &cur {
                match self.replaced.get(d) {
                    Some(next) => cur = next.clone(),
                    None => break,
                }
            }
            if !Value::same(&cur, &f.nodes[iid.0].ops[k]) {
                f.nodes[iid.0].ops[k] = cur;
            }
        }
    }

    fn rewrite(&mut self, f: &mut Function, iid: InstrId) -> Option<Value> {
        match &f.nodes[iid.0].op {
            Op::Cast(_) => {
                if let Some(r) = self.trunc_tree(f, iid) {
                    return Some(r);
                }
                self.cast(f, iid)
            }
            Op::Bin(_) => self.extended(f, iid),
            Op::Cmp(_) => self.compare(f, iid),
            Op::PtrAdd => {
                self.offset(f, iid);
                None
            }
            _ => None,
        }
    }

    // ------------------------------------------------------ casts

    fn cast(&mut self, f: &mut Function, iid: InstrId) -> Option<Value> {
        let (kind, to, pos) = match &f.nodes[iid.0] {
            Instr { op: Op::Cast(k), ty, pos, .. } => (*k, *ty, pos.clone()),
            _ => return None,
        };
        let x = f.nodes[iid.0].ops[0].clone();
        if let Value::Const { ty: _, bits } = &x {
            return match kind {
                CastKind::Zext | CastKind::Trunc => Some(Value::Const { ty: to, bits: to.wrap(*bits) }),
                CastKind::Sext => {
                    let src_ty = x.ty(f);
                    Some(Value::Const { ty: to, bits: to.wrap(src_ty.signed(*bits)) })
                }
                _ => None,
            };
        }
        let Value::Instr(inner_iid) = &x else { return None };
        let inner_iid = *inner_iid;
        let (inner_kind, inner_src) = match &f.nodes[inner_iid.0] {
            Instr { op: Op::Cast(k), ops, .. } => (*k, ops[0].clone()),
            _ => return None,
        };
        let src_ty = inner_src.ty(f);
        let inner_ext = matches!(inner_kind, CastKind::Zext | CastKind::Sext);
        match kind {
            CastKind::Trunc => {
                if inner_ext {
                    // the low bits of an extension are the source's
                    if src_ty == to {
                        return Some(inner_src);
                    }
                    let new_kind = if src_ty.bits() < to.bits() { inner_kind } else { CastKind::Trunc };
                    let new_id = f.insert_before(iid, Instr {
                        op: Op::Cast(new_kind), ty: to,
                        ops: vec![inner_src], pos, block: None,
                    });
                    return Some(Value::Instr(new_id));
                }
                if inner_kind == CastKind::Trunc {
                    let new_id = f.insert_before(iid, Instr {
                        op: Op::Cast(CastKind::Trunc), ty: to,
                        ops: vec![inner_src], pos, block: None,
                    });
                    return Some(Value::Instr(new_id));
                }
            }
            CastKind::Zext => {
                if inner_kind == CastKind::Zext {
                    let new_id = f.insert_before(iid, Instr {
                        op: Op::Cast(CastKind::Zext), ty: to,
                        ops: vec![inner_src], pos, block: None,
                    });
                    return Some(Value::Instr(new_id));
                }
            }
            CastKind::Sext => {
                if inner_ext {
                    // sext (sext x) = sext x; sext (zext x) = zext x: its top bit is 0
                    let new_id = f.insert_before(iid, Instr {
                        op: Op::Cast(inner_kind), ty: to,
                        ops: vec![inner_src], pos, block: None,
                    });
                    return Some(Value::Instr(new_id));
                }
            }
            _ => {}
        }
        None
    }

    // ------------------------------------------------------ demanded bits

    /// `trunc (tree) to N` with a tree that can be computed at width N.
    fn trunc_tree(&mut self, f: &mut Function, iid: InstrId) -> Option<Value> {
        let (kind, to) = match &f.nodes[iid.0] {
            Instr { op: Op::Cast(k), ty, .. } => (*k, *ty),
            _ => return None,
        };
        if kind != CastKind::Trunc || !(to == MType::I8 || to == MType::I16) {
            return None;
        }
        let v = f.nodes[iid.0].ops[0].clone();
        let v_iid = match &v {
            Value::Instr(j) => *j,
            _ => return None,
        };
        let is_bin_or_phi = matches!(f.nodes[v_iid.0].op, Op::Bin(_) | Op::Phi { .. });
        if !is_bin_or_phi || !self.can_eval(f, &v, to, 0) {
            return None;
        }
        Some(self.eval(f, &v, to, iid))
    }

    fn can_eval(&self, f: &Function, v: &Value, n: MType, depth: i32) -> bool {
        match v {
            Value::Const { .. } => true,
            Value::Undef(_) => true,
            Value::Instr(i) => match &f.nodes[i.0].op {
                Op::Cast(k) => matches!(k, CastKind::Zext | CastKind::Sext | CastKind::Trunc),
                Op::Bin(op) => {
                    if depth >= 12 || self.uses.get(i).copied().unwrap_or(0) != 1 {
                        return false;
                    }
                    let a = &f.nodes[i.0].ops[0];
                    let b = &f.nodes[i.0].ops[1];
                    match op {
                        BinOp::Add | BinOp::Sub | BinOp::Mul
                        | BinOp::And | BinOp::Or | BinOp::Xor => {
                            self.can_eval(f, a, n, depth + 1) && self.can_eval(f, b, n, depth + 1)
                        }
                        BinOp::Shl => {
                            if let Value::Const { bits, .. } = b {
                                *bits < n.bits() as i64 && self.can_eval(f, a, n, depth + 1)
                            } else {
                                false
                            }
                        }
                        _ => false,
                    }
                }
                Op::Phi { .. } => {
                    if depth >= 12 || self.uses.get(i).copied().unwrap_or(0) != 1 {
                        return false;
                    }
                    let ops = f.nodes[i.0].ops.clone();
                    for o in &ops {
                        if let Value::Instr(j) = o {
                            if *j == *i {
                                return false;
                            }
                        }
                        if !self.can_eval(f, o, n, depth + 1) {
                            return false;
                        }
                    }
                    true
                }
                _ => false,
            },
            _ => false,
        }
    }

    /// The low n bits of v, computed at width n (new instructions go before `at`).
    fn eval(&mut self, f: &mut Function, v: &Value, n: MType, at: InstrId) -> Value {
        match v {
            Value::Const { bits, .. } => Value::Const { ty: n, bits: n.wrap(*bits) },
            Value::Undef(_) => Value::Undef(n),
            Value::Instr(i) => {
                let i = *i;
                let kind_or_bin = match &f.nodes[i.0].op {
                    Op::Cast(k) => Some(*k),
                    _ => None,
                };
                if let Some(kind) = kind_or_bin {
                    let src = f.nodes[i.0].ops[0].clone();
                    let pos = f.nodes[i.0].pos.clone();
                    let src_ty = src.ty(f);
                    if src_ty == n {
                        return src;
                    }
                    if src_ty.bits() > n.bits() {
                        let id = f.insert_before(at, Instr {
                            op: Op::Cast(CastKind::Trunc), ty: n,
                            ops: vec![src], pos, block: None,
                        });
                        return Value::Instr(id);
                    }
                    // narrower source: zext/sext extend it; a trunc never gets here
                    let id = f.insert_before(at, Instr {
                        op: Op::Cast(kind), ty: n,
                        ops: vec![src], pos, block: None,
                    });
                    return Value::Instr(id);
                }
                if let Op::Bin(bop) = f.nodes[i.0].op.clone() {
                    let a = f.nodes[i.0].ops[0].clone();
                    let b = f.nodes[i.0].ops[1].clone();
                    let pos = f.nodes[i.0].pos.clone();
                    let x = self.eval(f, &a, n, at);
                    let y = if bop == BinOp::Shl {
                        let k = match &b {
                            Value::Const { bits, .. } => *bits,
                            _ => unreachable!("Shl second operand not const"),
                        };
                        Value::Const { ty: n, bits: n.wrap(k) }
                    } else {
                        self.eval(f, &b, n, at)
                    };
                    let id = f.insert_before(at, Instr {
                        op: Op::Bin(bop), ty: n,
                        ops: vec![x, y], pos, block: None,
                    });
                    return Value::Instr(id);
                }
                if let Op::Phi { from } = f.nodes[i.0].op.clone() {
                    let p_block = f.nodes[i.0].block.expect("phi has no block");
                    let p_pos = f.nodes[i.0].pos.clone();
                    let narrow_id = f.add(p_block, Instr {
                        op: Op::Phi { from: Vec::new() }, ty: n,
                        ops: Vec::new(), pos: p_pos, block: None,
                    });
                    let p_ops = f.nodes[i.0].ops.clone();
                    for (k, pred) in from.iter().copied().enumerate() {
                        let op_v = p_ops[k].clone();
                        let pred_term = f.terminator(pred).expect("predecessor has no terminator");
                        let narrowed = self.eval(f, &op_v, n, pred_term);
                        if let Op::Phi { from } = &mut f.nodes[narrow_id.0].op {
                            from.push(pred);
                        }
                        f.nodes[narrow_id.0].ops.push(narrowed);
                    }
                    return Value::Instr(narrow_id);
                }
                panic!("cannot narrow {:?}", v);
            }
            _ => panic!("cannot narrow {:?}", v),
        }
    }

    // ------------------------------------------------------ extended operands

    fn extended(&mut self, f: &mut Function, iid: InstrId) -> Option<Value> {
        let a = f.nodes[iid.0].ops[0].clone();
        let b = f.nodes[iid.0].ops[1].clone();
        if matches!(&a, Value::Const { .. }) && matches!(&b, Value::Const { .. }) {
            return None;
        }
        let (op, t, pos) = match &f.nodes[iid.0] {
            Instr { op: Op::Bin(bop), ty, pos, .. } => (*bop, *ty, pos.clone()),
            _ => return None,
        };
        let zx = zero_width(f, &a);
        let zy = zero_width(f, &b);
        if zx > 0 && zy > 0 {
            let narrow_op: Option<BinOp> = match op {
                BinOp::And | BinOp::Or | BinOp::Xor
                | BinOp::Lshr | BinOp::Udiv | BinOp::Urem => Some(op),
                BinOp::Ashr => Some(BinOp::Lshr),
                BinOp::Sdiv => Some(BinOp::Udiv),
                BinOp::Srem => Some(BinOp::Urem),
                _ => None,
            };
            if let Some(narrow) = narrow_op {
                let w = of_width(zx.max(zy));
                let x = narrow_operand(f, &a, w, iid, false);
                let y = narrow_operand(f, &b, w, iid, false);
                let r = f.insert_before(iid, Instr {
                    op: Op::Bin(narrow), ty: w,
                    ops: vec![x, y], pos: pos.clone(), block: None,
                });
                let cast_id = f.insert_before(iid, Instr {
                    op: Op::Cast(CastKind::Zext), ty: t,
                    ops: vec![Value::Instr(r)], pos, block: None,
                });
                return Some(Value::Instr(cast_id));
            }
        }
        let sx = sign_width(f, &a);
        let sy = sign_width(f, &b);
        if sx > 0 && sy > 0 {
            let w = of_width(sx.max(sy));
            let ok = match op {
                BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Srem => true,
                BinOp::Ashr => matches!(&b, Value::Const { .. }),
                _ => false,
            };
            if ok {
                let x = narrow_operand(f, &a, w, iid, true);
                let y = if op == BinOp::Ashr {
                    let amount = match &b {
                        Value::Const { bits, .. } => *bits,
                        _ => unreachable!(),
                    };
                    let limit = (w.bits() as i64) - 1;
                    Value::Const { ty: w, bits: w.wrap(amount.min(limit)) }
                } else {
                    narrow_operand(f, &b, w, iid, true)
                };
                let r = f.insert_before(iid, Instr {
                    op: Op::Bin(op), ty: w,
                    ops: vec![x, y], pos: pos.clone(), block: None,
                });
                let cast_id = f.insert_before(iid, Instr {
                    op: Op::Cast(CastKind::Sext), ty: t,
                    ops: vec![Value::Instr(r)], pos, block: None,
                });
                return Some(Value::Instr(cast_id));
            }
        }
        None
    }

    // ------------------------------------------------------ pointer offsets

    /// An offset within an object fits in 16 bits (signed), so only the low 16 bits of a
    /// ptradd's offset matter: `ptradd p, x` becomes `ptradd p, trunc x to i16`, and the
    /// demanded-bits rule narrows the computation of x.
    fn offset(&mut self, f: &mut Function, iid: InstrId) {
        let x = f.nodes[iid.0].ops[1].clone();
        if x.ty(f) != MType::I32 {
            return;
        }
        let pos = f.nodes[iid.0].pos.clone();
        let new_op = match &x {
            Value::Const { bits, .. } => Value::Const { ty: MType::I16, bits: MType::I16.wrap(*bits) },
            _ => {
                let id = f.insert_before(iid, Instr {
                    op: Op::Cast(CastKind::Trunc), ty: MType::I16,
                    ops: vec![x], pos, block: None,
                });
                Value::Instr(id)
            }
        };
        f.nodes[iid.0].ops[1] = new_op;
        self.changed = true;
    }

    // ------------------------------------------------------ comparisons

    fn compare(&mut self, f: &mut Function, iid: InstrId) -> Option<Value> {
        let a = f.nodes[iid.0].ops[0].clone();
        let b = f.nodes[iid.0].ops[1].clone();
        let t = a.ty(f);
        if t == MType::Ptr || (matches!(&a, Value::Const { .. }) && matches!(&b, Value::Const { .. })) {
            return None;
        }
        let (pred, pos) = match &f.nodes[iid.0] {
            Instr { op: Op::Cmp(p), pos, .. } => (*p, pos.clone()),
            _ => return None,
        };
        // cmp ne (zext i1 x), 0 is x
        if pred == Pred::Ne {
            if let Value::Const { bits: 0, .. } = &b {
                if let Value::Instr(j) = &a {
                    if let Op::Cast(CastKind::Zext) = &f.nodes[j.0].op {
                        if f.nodes[j.0].ops[0].ty(f) == MType::I1 {
                            return Some(f.nodes[j.0].ops[0].clone());
                        }
                    }
                }
            }
        }
        let zx = zero_width(f, &a);
        let zy = zero_width(f, &b);
        if zx > 0 && zy > 0 {
            let w = of_width(zx.max(zy));
            let np = match pred {
                Pred::Slt => Pred::Ult,
                Pred::Sle => Pred::Ule,
                Pred::Sgt => Pred::Ugt,
                Pred::Sge => Pred::Uge,
                p => p,
            };
            let x = narrow_operand(f, &a, w, iid, false);
            let y = narrow_operand(f, &b, w, iid, false);
            let id = f.insert_before(iid, Instr {
                op: Op::Cmp(np), ty: MType::I1,
                ops: vec![x, y], pos, block: None,
            });
            return Some(Value::Instr(id));
        }
        let sx = sign_width(f, &a);
        let sy = sign_width(f, &b);
        if sx > 0 && sy > 0 {
            let w = of_width(sx.max(sy));
            let x = narrow_operand(f, &a, w, iid, true);
            let y = narrow_operand(f, &b, w, iid, true);
            let id = f.insert_before(iid, Instr {
                op: Op::Cmp(pred), ty: MType::I1,
                ops: vec![x, y], pos, block: None,
            });
            return Some(Value::Instr(id));
        }
        None
    }
}

/// The narrowest width (8 or 16) a value is the zero extension of, or 0 if none below its type.
fn zero_width(f: &Function, v: &Value) -> u32 {
    let vt = v.ty(f);
    let w = match v {
        Value::Const { ty, bits } => {
            // Java stores `bits` already wrapped to `ty`; Rust keeps the raw value.
            let b = ty.wrap(*bits);
            if b < 0x100 { 8 } else if b < 0x10000 { 16 } else { 0 }
        }
        Value::Instr(i) => match &f.nodes[i.0].op {
            Op::Cast(CastKind::Zext) => {
                let src_bits = f.nodes[i.0].ops[0].ty(f).bits();
                src_bits.max(8)
            }
            _ => 0,
        },
        _ => 0,
    };
    if w < vt.bits() { w } else { 0 }
}

/// The narrowest width (8 or 16) a value is the sign extension of, or 0.
fn sign_width(f: &Function, v: &Value) -> u32 {
    let vt = v.ty(f);
    let w = match v {
        Value::Const { ty, bits } => {
            let s = ty.signed(*bits);
            if s >= -0x80 && s < 0x80 { 8 }
            else if s >= -0x8000 && s < 0x8000 { 16 }
            else { 0 }
        }
        Value::Instr(i) => match &f.nodes[i.0].op {
            Op::Cast(CastKind::Sext) => {
                let src_bits = f.nodes[i.0].ops[0].ty(f).bits();
                src_bits.max(8)
            }
            _ => 0,
        },
        _ => 0,
    };
    if w < vt.bits() { w } else { 0 }
}

fn of_width(w: u32) -> MType {
    if w == 8 { MType::I8 } else { MType::I16 }
}

/// v, known to be an extension from at most width t (or a constant that fits), as a value of type t.
fn narrow_operand(f: &mut Function, v: &Value, t: MType, at: InstrId, signed: bool) -> Value {
    if let Value::Const { ty, bits } = v {
        // Java passes signed(bits) or bits() (wrapped) into the new Const constructor, which
        // rewraps to `t`; mirror that so downstream key-equality matches Java byte-for-byte.
        let b = if signed { ty.signed(*bits) } else { ty.wrap(*bits) };
        return Value::Const { ty: t, bits: t.wrap(b) };
    }
    // v is a Cast — Java casts via `(Instr.Cast) v`.
    let iid = match v {
        Value::Instr(j) => *j,
        _ => panic!("narrow_operand: non-cast, non-const: {:?}", v),
    };
    let src = f.nodes[iid.0].ops[0].clone();
    if src.ty(f) == t {
        return src;
    }
    let pos = f.nodes[at.0].pos.clone();
    let kind = if signed { CastKind::Sext } else { CastKind::Zext };
    let new_id = f.insert_before(at, Instr {
        op: Op::Cast(kind), ty: t,
        ops: vec![src], pos, block: None,
    });
    Value::Instr(new_id)
}
