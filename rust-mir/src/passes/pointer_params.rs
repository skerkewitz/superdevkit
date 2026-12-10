//! Pointer compression across calls. Direct port of `dampf.mir.PointerParams`.
//!
//! A pointer parameter that every caller fills with a pointer into the same global object
//! becomes a 16-bit offset. The callee adds the object's address back at its start
//! (`ptradd @object, offset`); the callers pass two bytes instead of four. Needs every call
//! site — a function without calls (the entry) is left as it is.
//!
//! The new 16-bit offset parameter carries a `param.known` of `0..size(root)` (Java's
//! `Value.Param#known`) — its value is a pointer into the object, so by the C rule it lies
//! between 0 and the object's size inclusive.

use crate::mir::*;
use crate::range::Range;
use std::collections::HashMap;

/// Runs PointerParams on `m`. Returns whether anything changed.
pub fn run(m: &mut Module) -> bool {
    // Gather call sites per callee name.
    let mut sites: HashMap<String, Vec<(usize, InstrId)>> = HashMap::new(); // callee -> [(caller_idx, call_iid)]
    for (ci, f) in m.functions.iter().enumerate() {
        for b in &f.blocks {
            for iid in &b.instrs {
                if let Op::Call { callee } = &f.nodes[iid.0].op {
                    sites
                        .entry(callee.clone())
                        .or_default()
                        .push((ci, *iid));
                }
            }
        }
    }

    let mut changed = false;
    let n = m.functions.len();
    for fi in 0..n {
        let f_name = m.functions[fi].name.clone();
        let callers = sites.get(&f_name).cloned().unwrap_or_default();
        if callers.is_empty() || is_asm(&m.functions[fi]) {
            continue;
        }
        let params_len = m.functions[fi].params.len();
        for k in 0..params_len {
            if m.functions[fi].params[k].ty != MType::Ptr {
                continue;
            }
            // Each site must have arg k point into one global object.
            let mut root: Option<String> = None;
            let mut ok = true;
            for (caller_idx, call_iid) in &callers {
                let arg = m.functions[*caller_idx].nodes[call_iid.0].ops[k].clone();
                match root_of(&m.functions[*caller_idx], &arg, m) {
                    Some(sym) => {
                        if let Some(existing) = &root {
                            if existing != &sym {
                                ok = false;
                                break;
                            }
                        } else {
                            root = Some(sym);
                        }
                    }
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            let Some(root) = (if ok { root } else { None }) else {
                continue;
            };

            // Rewrite callee: param k becomes i16; insert `ptradd @root, param` at entry;
            // replace every use of the old Param in instrs' ops.
            let param_name = m.functions[fi].params[k].name.clone();
            m.functions[fi].params[k] = Param {
                name: param_name,
                ty: MType::I16,
            };
            let root_size = m
                .globals
                .iter()
                .find(|g| g.symbol == root)
                .expect("root global exists (checked above)")
                .size;
            m.functions[fi]
                .param_known
                .insert(ParamId(k), Range::new(0, root_size as i64));
            let entry = m.functions[fi].entry();
            let first = m.functions[fi].blocks[entry.0].instrs[0];
            // Java uses `f.pos()` (the function-definition line); fall back to the first
            // instruction's pos if the function has no recorded pos.
            let pos = m.functions[fi]
                .pos
                .clone()
                .unwrap_or_else(|| m.functions[fi].nodes[first.0].pos.clone());
            let ptr_instr = Instr {
                op: Op::PtrAdd,
                ty: MType::Ptr,
                ops: vec![Value::GlobalAddr(root.clone()), Value::Param(ParamId(k))],
                pos,
                block: None,
            };
            let new_ptr_id = m.functions[fi].insert_before(first, ptr_instr);
            // Replace every use of Value::Param(k) by Value::Instr(new_ptr_id).
            {
                let f = &mut m.functions[fi];
                for b in 0..f.blocks.len() {
                    let iids = f.blocks[b].instrs.clone();
                    for iid in iids {
                        if iid == new_ptr_id {
                            continue;
                        }
                        let ops_len = f.nodes[iid.0].ops.len();
                        for j in 0..ops_len {
                            if let Value::Param(p) = f.nodes[iid.0].ops[j] {
                                if p.0 == k {
                                    f.nodes[iid.0].ops[j] = Value::Instr(new_ptr_id);
                                }
                            }
                        }
                    }
                }
            }

            // Rewrite each caller: the arg k becomes the offset.
            for (caller_idx, call_iid) in &callers {
                let arg = m.functions[*caller_idx].nodes[call_iid.0].ops[k].clone();
                let off =
                    offset_of_at(&mut m.functions[*caller_idx], &arg, *call_iid);
                m.functions[*caller_idx].nodes[call_iid.0].ops[k] = off;
            }

            changed = true;
        }
    }
    changed
}

/// A function with no blocks is considered "assembly" in Java's `MFunction.isAsm()`.
pub(crate) fn is_asm(f: &Function) -> bool {
    f.blocks.is_empty()
}

/// Walks a chain of ptradds back to a `GlobalAddr`; `None` if the chain does not land on a
/// known global.
fn root_of(f: &Function, v: &Value, m: &Module) -> Option<String> {
    let mut cur = v.clone();
    loop {
        match cur {
            Value::Instr(iid) => {
                let n = &f.nodes[iid.0];
                if !matches!(n.op, Op::PtrAdd) {
                    return None;
                }
                cur = n.ops[0].clone();
            }
            Value::GlobalAddr(sym) => {
                return if m.globals.iter().any(|g| g.symbol == sym) {
                    Some(sym)
                } else {
                    None
                };
            }
            _ => return None,
        }
    }
}

/// The 16-bit offset of `v` (a chain of ptradds from the object), computed just before `at`.
fn offset_of_at(f: &mut Function, v: &Value, at: InstrId) -> Value {
    match v {
        Value::GlobalAddr(_) => Value::Const {
            ty: MType::I16,
            bits: 0,
        },
        Value::Instr(iid) => {
            let (base, kk, pos) = {
                let n = &f.nodes[iid.0];
                assert!(matches!(n.op, Op::PtrAdd));
                (n.ops[0].clone(), n.ops[1].clone(), n.pos.clone())
            };
            let base_off = offset_of_at(f, &base, at);
            let kk_cur = if kk.ty(f) == MType::I32 {
                match kk {
                    Value::Const { bits, .. } => Value::Const {
                        ty: MType::I16,
                        bits,
                    },
                    other => {
                        let cast = Instr {
                            op: Op::Cast(CastKind::Trunc),
                            ty: MType::I16,
                            ops: vec![other],
                            pos: f.nodes[at.0].pos.clone(),
                            block: None,
                        };
                        let id = f.insert_before(at, cast);
                        Value::Instr(id)
                    }
                }
            } else {
                kk
            };
            let _ = pos;
            match &base_off {
                Value::Const { bits: 0, .. } => kk_cur,
                _ => {
                    let add_pos = f.nodes[at.0].pos.clone();
                    let sum = Instr {
                        op: Op::Bin(BinOp::Add),
                        ty: MType::I16,
                        ops: vec![base_off, kk_cur],
                        pos: add_pos,
                        block: None,
                    };
                    let id = f.insert_before(at, sum);
                    Value::Instr(id)
                }
            }
        }
        _ => panic!("offset_of_at: unexpected value {:?}", v),
    }
}
