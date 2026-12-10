//! RangeNarrow — direct port of `dampf.mir.RangeNarrow`.
//!
//! The second half of width narrowing (see `dampf.mir.Narrow` for the first half). Uses
//! `Ranges` to prove that an i32 operation's operands (and result, where it matters) fit 16
//! bits, and narrows them. Also decides comparisons the ranges prove and turns signed
//! comparisons of non-negative values into their unsigned counterparts.

use crate::analysis::ranges::{self, Range, Ranges};
use crate::cfg;
use crate::mir::*;
use std::collections::HashMap;

const S16: Range = Range { lo: -0x8000, hi: 0x7FFF };
const U16: Range = Range { lo: 0, hi: 0xFFFF };

/// Returns whether anything changed.
pub fn run(f: &mut Function) -> bool {
    let ranges = Ranges::analyze(f);
    let mut replaced: HashMap<InstrId, Value> = HashMap::new();
    let block_ids: Vec<BlockId> = (0..f.blocks.len()).map(BlockId).collect();
    for b in block_ids {
        let snapshot: Vec<InstrId> = f.blocks[b.0].instrs.clone();
        for iid in snapshot {
            let r: Option<Value> = match &f.nodes[iid.0].op {
                Op::Cmp(_) => compare(f, &ranges, iid, b),
                Op::Bin(_) => {
                    let ty = f.nodes[iid.0].ty;
                    let w = if ty == MType::I32 { bin(f, &ranges, iid, b) } else { None };
                    w.or_else(|| unsigned_op(f, &ranges, iid, b))
                }
                _ => None,
            };
            if let Some(v) = r {
                replaced.insert(iid, v);
            }
        }
    }
    cfg::replace_uses(f, &replaced);
    !replaced.is_empty()
}

/// A constant, or an extension (from at most 16 bits): narrowing it costs nothing.
fn cheap(f: &Function, v: &Value) -> bool {
    match v {
        Value::Const { .. } => true,
        Value::Instr(i) => match &f.nodes[i.0].op {
            Op::Cast(k) if matches!(k, CastKind::Zext | CastKind::Sext) => {
                f.nodes[i.0].ops[0].ty(f).bits() <= 16
            }
            _ => false,
        },
        _ => false,
    }
}

fn bin(f: &mut Function, ranges: &Ranges, iid: InstrId, b: BlockId) -> Option<Value> {
    let p = f.nodes[iid.0].ops[0].clone();
    let q = f.nodes[iid.0].ops[1].clone();
    if matches!(&p, Value::Const { .. }) && matches!(&q, Value::Const { .. }) {
        return None;
    }
    if !cheap(f, &p) || !cheap(f, &q) {
        return None;
    }
    let ra = ranges.at(f, &p, b)?;
    let rb = ranges.at(f, &q, b)?;
    let rr = ranges.of(f, &Value::Instr(iid))?;
    let op = match &f.nodes[iid.0].op {
        Op::Bin(x) => *x,
        _ => return None,
    };
    if ra.within(S16.lo, S16.hi) && rb.within(S16.lo, S16.hi) {
        let ok = match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Sdiv => rr.within(S16.lo, S16.hi),
            BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Srem => true,
            BinOp::Shl => rb.lo >= 0 && rb.hi < 16 && rr.within(S16.lo, S16.hi),
            BinOp::Ashr => rb.lo >= 0,
            BinOp::Lshr | BinOp::Udiv | BinOp::Urem => ra.lo >= 0 && rb.lo >= 0,
            BinOp::Abds => false,
        };
        if ok {
            // neither is negative: the unsigned operation at once, since StrengthReduce,
            // later in this round, would give a signed division its correction for negatives.
            let narrow = if ra.lo < 0 || rb.lo < 0 {
                op
            } else {
                match op {
                    BinOp::Sdiv => BinOp::Udiv,
                    BinOp::Srem => BinOp::Urem,
                    BinOp::Ashr => BinOp::Lshr,
                    other => other,
                }
            };
            return Some(make(f, iid, narrow, CastKind::Sext));
        }
    }
    if ra.within(U16.lo, U16.hi) && rb.within(U16.lo, U16.hi) {
        let narrow: Option<BinOp> = match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                if rr.within(U16.lo, U16.hi) { Some(op) } else { None }
            }
            BinOp::And | BinOp::Or | BinOp::Xor
            | BinOp::Udiv | BinOp::Urem | BinOp::Lshr => Some(op),
            BinOp::Sdiv => Some(BinOp::Udiv),
            BinOp::Srem => Some(BinOp::Urem),
            BinOp::Ashr => Some(BinOp::Lshr),
            BinOp::Shl => {
                if rb.hi < 16 && rr.within(U16.lo, U16.hi) { Some(op) } else { None }
            }
            BinOp::Abds => None,
        };
        if let Some(narrow) = narrow {
            return Some(make(f, iid, narrow, CastKind::Zext));
        }
    }
    None
}

fn make(f: &mut Function, iid: InstrId, op: BinOp, ext: CastKind) -> Value {
    let a = f.nodes[iid.0].ops[0].clone();
    let c = f.nodes[iid.0].ops[1].clone();
    let pos = f.nodes[iid.0].pos.clone();
    let a16 = to16(f, &a, iid);
    let c16 = to16(f, &c, iid);
    let r = f.insert_before(iid, Instr {
        op: Op::Bin(op), ty: MType::I16,
        ops: vec![a16, c16], pos: pos.clone(), block: None,
    });
    let cast_id = f.insert_before(iid, Instr {
        op: Op::Cast(ext), ty: MType::I32,
        ops: vec![Value::Instr(r)], pos, block: None,
    });
    Value::Instr(cast_id)
}

fn to16(f: &mut Function, v: &Value, at: InstrId) -> Value {
    if let Value::Const { bits, .. } = v {
        return Value::Const { ty: MType::I16, bits: MType::I16.wrap(*bits) };
    }
    let pos = f.nodes[at.0].pos.clone();
    let id = f.insert_before(at, Instr {
        op: Op::Cast(CastKind::Trunc), ty: MType::I16,
        ops: vec![v.clone()], pos, block: None,
    });
    Value::Instr(id)
}

fn compare(f: &mut Function, ranges: &Ranges, iid: InstrId, b: BlockId) -> Option<Value> {
    let a = f.nodes[iid.0].ops[0].clone();
    let c = f.nodes[iid.0].ops[1].clone();
    let t = a.ty(f);
    if !ranges::is_int(t) || t == MType::I1 {
        return None;
    }
    let pred = match &f.nodes[iid.0].op {
        Op::Cmp(p) => *p,
        _ => return None,
    };
    let ra = ranges.at(f, &a, b)?;
    let rc = ranges.at(f, &c, b)?;
    let ua = ranges.at_unsigned(f, &a, b)?;
    let uc = ranges.at_unsigned(f, &c, b)?;
    if let Some(known) = decide(pred, ra, rc, ua, uc) {
        return Some(Value::Const { ty: MType::I1, bits: if known { 1 } else { 0 } });
    }
    let pos = f.nodes[iid.0].pos.clone();
    if signed_pred(pred) && ra.lo >= 0 && rc.lo >= 0 {
        // neither is negative: the unsigned comparison is the same, and cheaper on the 65816
        let new_id = f.insert_before(iid, Instr {
            op: Op::Cmp(unsigned_pred(pred)), ty: MType::I1,
            ops: vec![a, c], pos, block: None,
        });
        return Some(Value::Instr(new_id));
    }
    if t != MType::I32 || (matches!(&a, Value::Const { .. }) && matches!(&c, Value::Const { .. }))
        || !cheap(f, &a) || !cheap(f, &c)
    {
        return None;
    }
    if ra.within(S16.lo, S16.hi) && rc.within(S16.lo, S16.hi) {
        let a16 = to16(f, &a, iid);
        let c16 = to16(f, &c, iid);
        let id = f.insert_before(iid, Instr {
            op: Op::Cmp(pred), ty: MType::I1,
            ops: vec![a16, c16], pos, block: None,
        });
        return Some(Value::Instr(id));
    }
    if ra.within(U16.lo, U16.hi) && rc.within(U16.lo, U16.hi) {
        let np = match pred {
            Pred::Slt => Pred::Ult,
            Pred::Sle => Pred::Ule,
            Pred::Sgt => Pred::Ugt,
            Pred::Sge => Pred::Uge,
            p => p,
        };
        let a16 = to16(f, &a, iid);
        let c16 = to16(f, &c, iid);
        let id = f.insert_before(iid, Instr {
            op: Op::Cmp(np), ty: MType::I1,
            ops: vec![a16, c16], pos, block: None,
        });
        return Some(Value::Instr(id));
    }
    None
}

fn signed_pred(p: Pred) -> bool {
    matches!(p, Pred::Slt | Pred::Sle | Pred::Sgt | Pred::Sge)
}

fn unsigned_pred(p: Pred) -> Pred {
    match p {
        Pred::Slt => Pred::Ult,
        Pred::Sle => Pred::Ule,
        Pred::Sgt => Pred::Ugt,
        Pred::Sge => Pred::Uge,
        p => p,
    }
}

/// ashr, sdiv and srem of values that are not negative are lshr, udiv and urem (cheaper).
fn unsigned_op(f: &mut Function, ranges: &Ranges, iid: InstrId, b: BlockId) -> Option<Value> {
    let bop = match &f.nodes[iid.0].op {
        Op::Bin(x) => *x,
        _ => return None,
    };
    let narrow = match bop {
        BinOp::Ashr => BinOp::Lshr,
        BinOp::Sdiv => BinOp::Udiv,
        BinOp::Srem => BinOp::Urem,
        _ => return None,
    };
    let a = f.nodes[iid.0].ops[0].clone();
    let c = f.nodes[iid.0].ops[1].clone();
    let ra = ranges.at(f, &a, b)?;
    let rb = ranges.at(f, &c, b)?;
    if ra.lo < 0 || (bop != BinOp::Ashr && rb.lo < 0) {
        return None;
    }
    let pos = f.nodes[iid.0].pos.clone();
    let ty = f.nodes[iid.0].ty;
    let id = f.insert_before(iid, Instr {
        op: Op::Bin(narrow), ty,
        ops: vec![a, c], pos, block: None,
    });
    Some(Value::Instr(id))
}

/// The outcome of a comparison if the ranges decide it, else `None`.
pub fn decide(pred: Pred, a: Range, b: Range, ua: Range, ub: Range) -> Option<bool> {
    match pred {
        Pred::Eq | Pred::Ne => {
            let eq = if a.lo == a.hi && b.lo == b.hi && a.lo == b.lo {
                Some(true)
            } else if a.hi < b.lo || b.hi < a.lo {
                Some(false)
            } else {
                None
            }?;
            Some(if pred == Pred::Eq { eq } else { !eq })
        }
        Pred::Slt | Pred::Sle | Pred::Sgt | Pred::Sge => ordered(pred, a, b),
        _ => {
            let signed_pred = match pred {
                Pred::Ult => Pred::Slt,
                Pred::Ule => Pred::Sle,
                Pred::Ugt => Pred::Sgt,
                _ => Pred::Sge,
            };
            ordered(signed_pred, ua, ub)
        }
    }
}

fn ordered(p: Pred, a: Range, b: Range) -> Option<bool> {
    match p {
        Pred::Slt => {
            if a.hi < b.lo { Some(true) }
            else if a.lo >= b.hi { Some(false) }
            else { None }
        }
        Pred::Sle => {
            if a.hi <= b.lo { Some(true) }
            else if a.lo > b.hi { Some(false) }
            else { None }
        }
        Pred::Sgt => {
            if a.lo > b.hi { Some(true) }
            else if a.hi <= b.lo { Some(false) }
            else { None }
        }
        Pred::Sge => {
            if a.lo >= b.hi { Some(true) }
            else if a.hi < b.lo { Some(false) }
            else { None }
        }
        _ => None,
    }
}
