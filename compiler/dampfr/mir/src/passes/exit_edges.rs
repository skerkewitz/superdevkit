//! ExitEdges. Direct port of `dampf.mir.ExitEdges`.
//!
//! Loop exits that carry φ values get a block of their own. The code generator writes a block's
//! φ values before the branch of a predecessor that branches, so on a loop's exit edge they were
//! written in every round although the loop is left once. With a block on the edge they are
//! written there, once. Run just before code generation (the passes would merge the block away).

use crate::cfg;
use crate::loops;
use crate::mir::*;

/// Returns whether any edge was split.
pub fn split(f: &mut Function) -> bool {
    let mut changed = false;
    for lp in loops::find(f) {
        for &p in &lp.blocks {
            let Some(tid) = f.terminator(p) else { continue };
            let (if_true, if_false) = match f.nodes[tid.0].op {
                Op::Branch { if_true, if_false, .. } if if_true != if_false => (if_true, if_false),
                _ => continue,
            };
            let pos = f.nodes[tid.0].pos.clone();
            for s in [if_true, if_false] {
                let first = f.blocks[s.0].instrs[0];
                if lp.contains(s) || !matches!(f.nodes[first.0].op, Op::Phi { .. }) {
                    continue;
                }
                let e = f.new_block(Some("exit"));
                cfg::retarget(f, p, s, e);
                f.add(e, Instr { op: Op::Jump { target: s }, ty: MType::Void, ops: vec![], pos, block: None });
                for iid in f.blocks[s.0].instrs.clone() {
                    let Op::Phi { from } = &mut f.nodes[iid.0].op else { break };
                    for b in from.iter_mut().filter(|b| **b == p) {
                        *b = e;
                    }
                }
                changed = true;
                break; // p's terminator changed; one exit per block is enough
            }
        }
    }
    changed
}
