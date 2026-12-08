//! SinkCompares — direct port of `dampf.mir.SinkCompares`.
//!
//! A comparison that a branch in another block uses is computed again right before that
//! branch, so the code generator can test + branch in one instruction (LDA / BMI) instead of
//! keeping a 0/1 truth value across blocks. Value numbering before this pass may have merged
//! equal comparisons; by this point we're happy to re-emit them next to their branches. The
//! original compare is dropped by [`crate::dead_code::run`] when nothing else uses it.

use crate::dead_code;
use crate::mir::*;

/// Returns whether a comparison was copied.
pub fn run(f: &mut Function) -> bool {
    let mut changed = false;
    for bi in 0..f.blocks.len() {
        let bid = BlockId(bi);
        let Some(tid) = f.terminator(bid) else { continue };
        let (br_cond_iid, pred, op0, op1) = match &f.nodes[tid.0].op {
            Op::Branch { .. } => match &f.nodes[tid.0].ops[0] {
                Value::Instr(cmp_iid) => {
                    let cmp_node = &f.nodes[cmp_iid.0];
                    if let Op::Cmp(pred) = &cmp_node.op {
                        if cmp_node.block == Some(bid) {
                            continue; // already in this block
                        }
                        (*cmp_iid, *pred, cmp_node.ops[0].clone(), cmp_node.ops[1].clone())
                    } else {
                        continue;
                    }
                }
                _ => continue,
            },
            _ => continue,
        };
        let _ = br_cond_iid;
        let pos = f.nodes[tid.0].pos.clone();
        let copy = Instr {
            op: Op::Cmp(pred),
            ty: MType::I1,
            ops: vec![op0, op1],
            pos,
            block: None,
        };
        let new_iid = f.insert_before(tid, copy);
        f.nodes[tid.0].ops[0] = Value::Instr(new_iid);
        changed = true;
    }
    if changed {
        dead_code::run(f);
    }
    changed
}
