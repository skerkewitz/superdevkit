//! ByteLoads — direct port of `dampf.mir.ByteLoads`.
//!
//! A 16-bit non-volatile load whose uses shift it right by 8 or more, or take its low byte,
//! and which has at least one such shift, becomes byte loads: of its high byte (little endian:
//! the address plus one), widened for the shifts, and of its low byte for the truncations.
//! Volatile loads are left as they are: a hardware register may care how it is read.

use crate::cfg;
use crate::mir::*;
use std::collections::HashMap;

/// Returns whether anything changed.
pub fn run(f: &mut Function) -> bool {
    // Collect non-volatile i16 loads in block order.
    let mut load_order: Vec<InstrId> = Vec::new();
    for b in &f.blocks {
        for iid in &b.instrs {
            let n = &f.nodes[iid.0];
            if let Op::Load { is_volatile: false } = n.op {
                if n.ty == MType::I16 {
                    load_order.push(*iid);
                }
            }
        }
    }
    // Users of each such load, in block order of their defining instruction.
    let mut users: HashMap<InstrId, Vec<InstrId>> = HashMap::new();
    for iid in &load_order {
        users.insert(*iid, Vec::new());
    }
    for b in &f.blocks {
        for iid in &b.instrs {
            let node = &f.nodes[iid.0];
            for v in &node.ops {
                if let Value::Instr(j) = v {
                    if let Some(list) = users.get_mut(j) {
                        list.push(*iid);
                    }
                }
            }
        }
    }
    let mut replaced: HashMap<InstrId, Value> = HashMap::new();
    for load_id in load_order {
        let use_list = users.remove(&load_id).unwrap_or_default();
        let load_block = match f.nodes[load_id.0].block {
            Some(b) => b,
            None => continue,
        };
        if use_list.is_empty() { continue; }
        if !use_list.iter().all(|u| is_shift(f, *u, load_id) || is_low_byte(f, *u, load_id)) {
            continue;
        }
        if !use_list.iter().any(|u| is_shift(f, *u, load_id)) {
            continue;
        }
        let load_addr = f.nodes[load_id.0].ops[0].clone();
        let load_pos = f.nodes[load_id.0].pos.clone();
        // ptradd load_addr, 1 : i16 constant 1 (little-endian: high byte at +1)
        let high_ptr = f.insert_before(load_id, Instr {
            op: Op::PtrAdd, ty: MType::Ptr,
            ops: vec![load_addr.clone(), Value::Const { ty: MType::I16, bits: 1 }],
            pos: load_pos.clone(), block: None,
        });
        let high_load = f.insert_before(load_id, Instr {
            op: Op::Load { is_volatile: false }, ty: MType::I8,
            ops: vec![Value::Instr(high_ptr)], pos: load_pos.clone(), block: None,
        });
        let mut low_load: Option<InstrId> = None;
        for u in use_list {
            if is_low_byte(f, u, load_id) {
                let ll = match low_load {
                    Some(id) => id,
                    None => {
                        let id = f.insert_before(load_id, Instr {
                            op: Op::Load { is_volatile: false }, ty: MType::I8,
                            ops: vec![load_addr.clone()], pos: load_pos.clone(), block: None,
                        });
                        low_load = Some(id);
                        id
                    }
                };
                replaced.insert(u, Value::Instr(ll));
                continue;
            }
            // Shift: Bin(LSHR/ASHR) of load by const k in [8..=15].
            let (s_op, k, s_pos) = match &f.nodes[u.0] {
                Instr { op: Op::Bin(op), pos, ops, .. } => {
                    let k = match &ops[1] {
                        Value::Const { bits, .. } => *bits,
                        _ => continue,
                    };
                    (*op, k, pos.clone())
                }
                _ => continue,
            };
            let cast_kind = if s_op == BinOp::Lshr { CastKind::Zext } else { CastKind::Sext };
            let wide = f.insert_before(load_id, Instr {
                op: Op::Cast(cast_kind), ty: MType::I16,
                ops: vec![Value::Instr(high_load)], pos: s_pos.clone(), block: None,
            });
            let result: Value = if k > 8 {
                let rest = f.insert_before(u, Instr {
                    op: Op::Bin(s_op), ty: MType::I16,
                    ops: vec![Value::Instr(wide), Value::Const { ty: MType::I16, bits: k - 8 }],
                    pos: s_pos, block: None,
                });
                Value::Instr(rest)
            } else {
                Value::Instr(wide)
            };
            replaced.insert(u, result);
        }
        let _ = load_block;
    }
    cfg::replace_uses(f, &replaced);
    !replaced.is_empty()
}

/// A shift right of the load by 8 to 15.
fn is_shift(f: &Function, u: InstrId, l: InstrId) -> bool {
    let node = &f.nodes[u.0];
    let Op::Bin(op) = node.op else { return false };
    if node.ty != MType::I16 { return false; }
    if !(op == BinOp::Lshr || op == BinOp::Ashr) { return false; }
    // op(0) == l
    let Value::Instr(a) = &node.ops[0] else { return false };
    if *a != l { return false; }
    // op(1) != l and is a constant 8..=15
    if let Value::Instr(b) = &node.ops[1] {
        if *b == l { return false; }
    }
    if let Value::Const { bits, .. } = &node.ops[1] {
        return *bits >= 8 && *bits <= 15;
    }
    false
}

/// The load's low byte.
fn is_low_byte(f: &Function, u: InstrId, l: InstrId) -> bool {
    let node = &f.nodes[u.0];
    let Op::Cast(CastKind::Trunc) = node.op else { return false };
    if node.ty != MType::I8 { return false; }
    let Value::Instr(a) = &node.ops[0] else { return false };
    *a == l
}
