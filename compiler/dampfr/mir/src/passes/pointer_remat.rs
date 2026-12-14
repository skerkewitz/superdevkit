//! PointerRemat. Direct port of `dampf.mir.PointerRemat`.
//!
//! Pointer sums computed again where their value is needed, so that the code generator need not
//! compute them where they are defined. A sum of a global and an index that only addresses loads
//! and stores is folded into them; one call that takes the pointer, on a rare way through the
//! loop, made the code generator compute the whole pointer in every round. Here such a use gets
//! its own copy of the sum, just before it.
//!
//! A sum qualifies when it is a chain of `ptradd`s on a global or a frame slot, no use of its
//! value is a φ or lies in a loop that the definition does not, and a base of the chain lies in
//! another block than a use (else nothing is won). Run just before code generation (GVN would
//! merge the copies again).

use crate::loops;
use crate::mir::*;
use dampfr_frontend::collections::{HashMap, HashSet};

/// Returns whether anything changed.
pub fn run(f: &mut Function) -> bool {
    // the loops each block lies in, by their index
    let mut loops_of: HashMap<BlockId, HashSet<usize>> = HashMap::default();
    for (n, l) in loops::find(f).iter().enumerate() {
        for &b in &l.blocks {
            loops_of.entry(b).or_default().insert(n);
        }
    }
    // The uses of every instruction, taken once: the copies made below are not in it, as in Java.
    // An instruction that uses another twice is listed twice.
    let mut users: HashMap<InstrId, Vec<InstrId>> = HashMap::default();
    for b in &f.blocks {
        for &i in &b.instrs {
            for v in &f.nodes[i.0].ops {
                if let Value::Instr(d) = v {
                    users.entry(*d).or_default().push(i);
                }
            }
        }
    }
    let none = HashSet::default();
    let mut changed = false;
    for b in (0..f.blocks.len()).map(BlockId) {
        for p in f.blocks[b.0].instrs.clone() {
            if f.nodes[p.0].block.is_none() || !chain(f, p) {
                continue; // (removed as an unused base of an earlier chain)
            }
            let here = loops_of.get(&b).unwrap_or(&none);
            let mut value_uses: Vec<InstrId> = Vec::new();
            let mut ok = true;
            for &u in users.get(&p).map_or(&[][..], Vec::as_slice) {
                if address_use(f, u, p) {
                    continue;
                }
                // a use that was removed since lies in no loop
                let at = f.nodes[u.0].block.and_then(|ub| loops_of.get(&ub)).unwrap_or(&none);
                if matches!(f.nodes[u.0].op, Op::Phi { .. }) || !at.is_subset(here) {
                    ok = false;
                    break;
                }
                value_uses.push(u);
            }
            // worth it only if a base of the chain lies in another block than the uses: its
            // computation leaves that (more frequent) block
            if !ok || value_uses.is_empty() || !base_elsewhere(f, p, &value_uses) {
                continue;
            }
            for &u in &value_uses {
                let copied = copy(f, p, u);
                for v in &mut f.nodes[u.0].ops {
                    if matches!(v, Value::Instr(d) if *d == p) {
                        *v = Value::Instr(copied);
                    }
                }
            }
            // the original is unused now: it goes, and so do the bases nothing else uses
            let mut gone = Some(p);
            while let Some(g) = gone.filter(|&g| unused(f, g)) {
                f.remove_from_block(g);
                gone = base_sum(f, g);
            }
            changed = true;
        }
    }
    changed
}

/// The sum that `p` (a `ptradd`) adds to, if its base is one.
fn base_sum(f: &Function, p: InstrId) -> Option<InstrId> {
    match f.nodes[p.0].ops[0] {
        Value::Instr(q) if matches!(f.nodes[q.0].op, Op::PtrAdd) => Some(q),
        _ => None,
    }
}

fn base_elsewhere(f: &Function, p: InstrId, uses: &[InstrId]) -> bool {
    uses.iter().any(|u| {
        std::iter::successors(Some(p), |&q| base_sum(f, q)).any(|q| f.nodes[q.0].block != f.nodes[u.0].block)
    })
}

fn unused(f: &Function, i: InstrId) -> bool {
    !f.blocks.iter().flat_map(|b| &b.instrs)
        .any(|u| f.nodes[u.0].ops.iter().any(|v| matches!(v, Value::Instr(d) if *d == i)))
}

/// Whether `p` is a chain of sums on a global or a frame slot.
fn chain(f: &Function, p: InstrId) -> bool {
    if !matches!(f.nodes[p.0].op, Op::PtrAdd) {
        return false;
    }
    let last = std::iter::successors(Some(p), |&q| base_sum(f, q)).last().unwrap();
    matches!(f.nodes[last.0].ops[0], Value::GlobalAddr(_) | Value::SlotAddr(_))
}

/// `u` uses `p` only as an address: of a load or store, or as the base of another sum.
fn address_use(f: &Function, u: InstrId, p: InstrId) -> bool {
    let n = &f.nodes[u.0];
    n.ops.iter().enumerate().filter(|(_, v)| matches!(v, Value::Instr(d) if *d == p))
        .all(|(k, _)| k == 0 && matches!(n.op, Op::Load { .. } | Op::Store { .. } | Op::PtrAdd))
}

/// A copy of the chain `p`, inserted just before `u`.
fn copy(f: &mut Function, p: InstrId, u: InstrId) -> InstrId {
    let base = match base_sum(f, p) {
        Some(q) => Value::Instr(copy(f, q, u)),
        None => f.nodes[p.0].ops[0].clone(),
    };
    let n = &f.nodes[p.0];
    let c = Instr { op: Op::PtrAdd, ty: n.ty, ops: vec![base, n.ops[1].clone()], pos: n.pos.clone(), block: None };
    f.insert_before(u, c)
}
