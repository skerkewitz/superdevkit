//! ConstLoads — direct port of `dampf.mir.ConstLoads`.
//!
//! A load from a constant object (a `const` global, which lies in ROM) at a constant place
//! within it is the value of its initializer there. Not for a volatile load, a place outside
//! the object, bytes that hold an address, or a pointer-typed load.

use crate::cfg;
use crate::mir::*;
use dampfr_frontend::collections::HashMap;

/// Returns whether a load was replaced.
pub fn run(m: &Module, f: &mut Function) -> bool {
    let mut consts: HashMap<String, usize> = HashMap::default();
    for (i, g) in m.globals.iter().enumerate() {
        if g.read_only {
            consts.insert(g.symbol.clone(), i);
        }
    }
    if consts.is_empty() {
        return false;
    }
    let mut replaced: HashMap<InstrId, Value> = HashMap::default();
    let block_ids: Vec<BlockId> = (0..f.blocks.len()).map(BlockId).collect();
    for b in block_ids {
        let instrs: Vec<InstrId> = f.blocks[b.0].instrs.clone();
        for iid in instrs {
            let node = &f.nodes[iid.0];
            let Op::Load { is_volatile } = node.op else { continue };
            if is_volatile || !integer(node.ty) {
                continue;
            }
            if let Some(v) = folded(f, m, &consts, iid) {
                replaced.insert(iid, v);
            }
        }
    }
    cfg::replace_uses(f, &replaced);
    !replaced.is_empty()
}

fn integer(t: MType) -> bool {
    matches!(t, MType::I8 | MType::I16 | MType::I32)
}

/// The constant the load reads, or None.
fn folded(f: &Function, m: &Module, consts: &HashMap<String, usize>, load: InstrId) -> Option<Value> {
    let load_ty = f.nodes[load.0].ty;
    let mut offset: i64 = 0;
    let mut a = f.nodes[load.0].ops[0].clone();
    loop {
        let Value::Instr(iid) = &a else { break };
        let node = &f.nodes[iid.0];
        if !matches!(node.op, Op::PtrAdd) {
            break;
        }
        let Value::Const { ty, bits, .. } = &node.ops[1] else { return None };
        offset = offset.wrapping_add(ty.signed(*bits));
        a = node.ops[0].clone();
    }
    let Value::GlobalAddr(sym) = &a else { return None };
    let gi = *consts.get(sym)?;
    let global = &m.globals[gi];
    let size = load_ty.size() as i64;
    if offset < 0 || offset + size > global.size as i64 {
        return None;
    }
    let bits = bytes(&global.init, offset as i32, load_ty.size())?;
    Some(Value::constant(load_ty, bits))
}

/// `size` bytes at `offset` of an object with these initial contents, little endian, as the
/// interpreter lays them out (a later datum over an earlier one; bytes no datum covers are 0);
/// None where an address covers one of them.
pub(crate) fn bytes(init: &[Datum], offset: i32, size: i32) -> Option<i64> {
    let size_u = size as usize;
    let mut b = vec![0i64; size_u];
    let mut address = vec![false; size_u];
    for d in init {
        for k in 0..d.size {
            let at = d.offset + k - offset;
            if at >= 0 && at < size {
                address[at as usize] = d.symbol.is_some();
                b[at as usize] = ((d.value as u64) >> (8 * k) & 0xFF) as i64;
            }
        }
    }
    let mut v: i64 = 0;
    for k in (0..size_u).rev() {
        if address[k] {
            return None;
        }
        v = ((v as u64) << 8 | b[k] as u64) as i64;
    }
    Some(v)
}
