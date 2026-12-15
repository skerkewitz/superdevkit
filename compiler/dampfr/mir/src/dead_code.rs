//! DeadCode elimination. Direct port of `dampf.mir.DeadCode`.
//!
//! Live are instructions with an effect (store, copy, call, volatile load, terminator) and
//! everything they transitively use. Phis that only feed each other go too.

use crate::mir::*;
use dampfr_frontend::collections::{HashMap, HashSet};

/// Removes dead instructions from every block. Returns whether anything was removed.
pub fn run(f: &mut Function) -> bool {
    let mut live: HashSet<InstrId> = HashSet::default();
    let mut work: Vec<InstrId> = Vec::new();
    for b in &f.blocks {
        for iid in &b.instrs {
            if has_effect(&f.nodes[iid.0]) {
                if live.insert(*iid) {
                    work.push(*iid);
                }
            }
        }
    }
    while let Some(iid) = work.pop() {
        let ops = f.nodes[iid.0].ops.clone();
        for v in ops {
            if let Value::Instr(d) = v {
                if live.insert(d) {
                    work.push(d);
                }
            }
        }
    }
    let mut changed = false;
    // Collect all instr ids currently in blocks for inspection.
    let all_in_blocks: Vec<InstrId> = f.blocks.iter().flat_map(|b| b.instrs.iter().copied()).collect();
    for iid in all_in_blocks {
        if !live.contains(&iid) {
            f.remove_from_block(iid);
            changed = true;
        }
    }
    changed
}

pub(crate) fn has_effect(i: &Instr) -> bool {
    match &i.op {
        Op::Store { .. } | Op::Copy { .. } | Op::Call { .. } => true,
        Op::Load { is_volatile } => *is_volatile,
        op => op.is_terminator(),
    }
}

/// How often each instruction is used as an operand in the function (across every block).
pub fn use_counts(f: &Function) -> HashMap<InstrId, usize> {
    let mut uses: HashMap<InstrId, usize> = HashMap::default();
    for b in &f.blocks {
        for iid in &b.instrs {
            for v in &f.nodes[iid.0].ops {
                if let Value::Instr(d) = v {
                    *uses.entry(*d).or_insert(0) += 1;
                }
            }
        }
    }
    uses
}
