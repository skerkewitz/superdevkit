//! StrengthReduce — direct port of `dampf.mir.StrengthReduce`.
//!
//! Multiplication and division by constants. The 65816 has no multiply in the CPU; dampf's
//! runtime multiplies in a loop of 16/32 steps. Most game-code multiplications are by a
//! small constant (indexing an array of structs), so rewriting them as shifts + adds pays
//! off. The pass also handles power-of-two division and remainder.
//!
//! Rules (match Java's commentary byte-for-byte):
//! - `mul x, c` (only when the result type is i32): non-adjacent-form expansion if ≤ 4
//!   non-zero digits, else leave as a runtime call.
//! - `udiv x, 2^k` → `lshr x, k`; `urem x, 2^k` → `and x, 2^k - 1`.
//! - `sdiv x, 2^k` rounds towards zero (C's semantics): `((x >> (bits-1)) >> (bits-k))`
//!   biases the negative case; the final `ashr k` is then exact.
//! - `srem x, 2^k` = `x - ((x + bias) & -2^k)`.

use crate::cfg;
use crate::mir::*;
use std::collections::HashMap;

/// Returns whether anything changed.
pub fn run(f: &mut Function) -> bool {
    let mut replaced: HashMap<InstrId, Value> = HashMap::new();
    let all_instrs: Vec<InstrId> = f
        .blocks
        .iter()
        .flat_map(|b| b.instrs.iter().copied())
        .collect();
    for iid in all_instrs {
        // Follow replacement chains for operands.
        let ops = f.nodes[iid.0].ops.clone();
        for (k, v) in ops.into_iter().enumerate() {
            let mut cur = v;
            while let Value::Instr(d) = &cur {
                match replaced.get(d) {
                    Some(next) => cur = next.clone(),
                    None => break,
                }
            }
            if !Value::same(&cur, &f.nodes[iid.0].ops[k]) {
                f.nodes[iid.0].ops[k] = cur;
            }
        }
        if matches!(f.nodes[iid.0].op, Op::Bin(_)) {
            if let Some(r) = reduce(f, iid) {
                replaced.insert(iid, r);
            }
        }
    }
    let n = replaced.len();
    cfg::replace_uses(f, &replaced);
    n > 0
}

/// More digits than this: the runtime multiplication is cheaper or about the same.
const MAX_DIGITS: usize = 4;

fn reduce(f: &mut Function, iid: InstrId) -> Option<Value> {
    let (bop, ty) = match &f.nodes[iid.0].op {
        Op::Bin(b) => (*b, f.nodes[iid.0].ty),
        _ => return None,
    };
    let bits = ty.bits() as i32;
    let mut x = f.nodes[iid.0].ops[0].clone();
    let mut y = f.nodes[iid.0].ops[1].clone();
    // For commutative mul, bring the constant to the right.
    if bop == BinOp::Mul && matches!(x, Value::Const { .. }) && !matches!(y, Value::Const { .. }) {
        std::mem::swap(&mut x, &mut y);
    }
    // Only act when exactly one side is a constant.
    let Value::Const { bits: c, .. } = y else { return None };
    if matches!(x, Value::Const { .. }) {
        return None;
    }
    let log: i32 = if c != 0 && (c & (c - 1)) == 0 {
        c.trailing_zeros() as i32
    } else {
        -1
    };
    let pos = f.nodes[iid.0].pos.clone();
    match bop {
        BinOp::Mul => {
            if ty != MType::I32 {
                // 8/16-bit: generator uses shift-and-add directly in A.
                None
            } else {
                multiply(f, iid, x, c, ty, pos)
            }
        }
        BinOp::Udiv => {
            if log < 0 {
                None
            } else if log == 0 {
                Some(x)
            } else {
                let shl = emit_bin(f, iid, BinOp::Lshr, ty, x, Value::Const { ty, bits: log as i64 });
                Some(Value::Instr(shl))
            }
        }
        BinOp::Urem => {
            if log < 0 {
                None
            } else {
                let mask = Value::Const { ty, bits: c - 1 };
                let a = emit_bin(f, iid, BinOp::And, ty, x, mask);
                Some(Value::Instr(a))
            }
        }
        BinOp::Sdiv => {
            if log < 0 || log > bits - 2 {
                None
            } else if log == 0 {
                Some(x)
            } else {
                let rounded = rounded_for_shift(f, iid, x, log, ty);
                let shl = emit_bin(f, iid, BinOp::Ashr, ty, rounded, Value::Const { ty, bits: log as i64 });
                Some(Value::Instr(shl))
            }
        }
        BinOp::Srem => {
            if log < 0 || log > bits - 2 {
                None
            } else if log == 0 {
                Some(Value::Const { ty, bits: 0 })
            } else {
                let rounded = rounded_for_shift(f, iid, x.clone(), log, ty);
                let mask = Value::Const { ty, bits: ty.wrap(-(1i64 << log)) };
                let multiple = emit_bin(f, iid, BinOp::And, ty, rounded, mask);
                let sub = emit_bin(f, iid, BinOp::Sub, ty, x, Value::Instr(multiple));
                Some(Value::Instr(sub))
            }
        }
        _ => None,
    }
}

/// x + (2^k - 1 if x is negative, else 0), so that `ashr k` rounds toward zero.
fn rounded_for_shift(f: &mut Function, at: InstrId, x: Value, k: i32, t: MType) -> Value {
    let bits = t.bits() as i32;
    let sign = emit_bin(f, at, BinOp::Ashr, t, x.clone(), Value::Const { ty: t, bits: (bits - 1) as i64 });
    let bias = emit_bin(f, at, BinOp::Lshr, t, Value::Instr(sign), Value::Const { ty: t, bits: (bits - k) as i64 });
    let sum = emit_bin(f, at, BinOp::Add, t, x, Value::Instr(bias));
    Value::Instr(sum)
}

fn multiply(
    f: &mut Function,
    at: InstrId,
    x: Value,
    c: i64,
    t: MType,
    pos: dampf_rs::source::SourcePos,
) -> Option<Value> {
    if c == 0 {
        return Some(Value::Const { ty: t, bits: 0 });
    }
    let digits = naf(c, t.bits() as u32);
    if digits.len() > MAX_DIGITS {
        return None;
    }
    let mut acc: Option<Value> = None;
    for &(shift, plus) in digits.iter().rev() {
        let term = if shift == 0 {
            x.clone()
        } else {
            Value::Instr(emit_bin(
                f,
                at,
                BinOp::Shl,
                t,
                x.clone(),
                Value::Const { ty: t, bits: shift as i64 },
            ))
        };
        acc = Some(match acc {
            None => {
                if plus {
                    term
                } else {
                    Value::Instr(emit_bin(
                        f,
                        at,
                        BinOp::Sub,
                        t,
                        Value::Const { ty: t, bits: 0 },
                        term,
                    ))
                }
            }
            Some(prev) => Value::Instr(emit_bin(
                f,
                at,
                if plus { BinOp::Add } else { BinOp::Sub },
                t,
                prev,
                term,
            )),
        });
    }
    let _ = pos;
    Some(acc.unwrap_or(Value::Const { ty: t, bits: 0 }))
}

/// Non-adjacent form of `c`: (position, +1/-1) from the lowest digit up; digits at or above
/// `bits` are dropped (modulo 2^bits).
pub fn naf(c: i64, bits: u32) -> Vec<(u32, bool)> {
    let mut c = c as u64;
    let mut digits = Vec::new();
    let mut k: u32 = 0;
    while c != 0 && k < bits {
        if (c & 1) != 0 {
            // 2 - (c & 3) is +1 or -1 in NAF.
            let d: i64 = 2 - (c & 3) as i64;
            digits.push((k, d > 0));
            if d > 0 {
                c = c.wrapping_sub(d as u64);
            } else {
                c = c.wrapping_sub(d as u64); // d is -1 → add 1
            }
        }
        c >>= 1;
        k += 1;
    }
    digits
}

fn emit_bin(f: &mut Function, at: InstrId, op: BinOp, ty: MType, a: Value, b: Value) -> InstrId {
    let pos = f.nodes[at.0].pos.clone();
    f.insert_before(
        at,
        Instr {
            op: Op::Bin(op),
            ty,
            ops: vec![a, b],
            pos,
            block: None,
        },
    )
}
