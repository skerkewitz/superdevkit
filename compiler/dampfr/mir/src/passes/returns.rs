//! Returns — direct port of `dampf.mir.Returns`.
//!
//! A block whose first instructions are phis followed by just a `ret` is copied into each of
//! its predecessors (or a thin shim block for a Branch/Switch predecessor). After this, each
//! path returns its own value instead of funneling through a shared phi. Run just before code
//! generation: earlier passes rely on the phis this pass dissolves.

use crate::cfg;
use crate::mir::*;
use std::collections::BTreeSet;

/// Returns whether any block was copied.
pub fn duplicate(f: &mut Function) -> bool {
    let mut changed = false;
    // Snapshot block ids: we may add new blocks (shim blocks) during the pass but only process
    // the original ones.
    let originals: Vec<BlockId> = (0..f.blocks.len()).map(BlockId).collect();
    for b in originals {
        // Skip blocks we no longer want to touch.
        if !is_return_phi_block(f, b) {
            continue;
        }
        // Sanity: a Ret at the end.
        let tid = f.terminator(b).unwrap();
        let ret_pos = f.nodes[tid.0].pos.clone();
        let ret_val = f.nodes[tid.0].ops.first().cloned();
        // Collect distinct predecessors (LinkedHashSet in Java — order of first appearance).
        let mut seen: BTreeSet<usize> = BTreeSet::new();
        let mut unique_preds: Vec<BlockId> = Vec::new();
        for p in f.blocks[b.0].preds.clone() {
            if seen.insert(p.0) {
                unique_preds.push(p);
            }
        }

        for p in unique_preds {
            // Does this pred reach b with a plain Jump, or via Branch/Switch?
            let p_tid = f.terminator(p).unwrap();
            let p_is_jump = matches!(&f.nodes[p_tid.0].op, Op::Jump { .. });

            // The value along `p` (same along every edge from p: one value per pred).
            let along: Option<Value> = match &ret_val {
                None => None,
                Some(v) => Some(match v {
                    Value::Instr(iid) => {
                        if let Op::Phi { from } = &f.nodes[iid.0].op {
                            if f.nodes[iid.0].block == Some(b) {
                                let k = from.iter().position(|q| *q == p)
                                    .expect("p not a phi source");
                                f.nodes[iid.0].ops[k].clone()
                            } else {
                                v.clone()
                            }
                        } else {
                            v.clone()
                        }
                    }
                    other => other.clone(),
                }),
            };

            let at: BlockId;
            if !p_is_jump {
                // Create a shim block, retarget p -> b edges to p -> shim.
                at = f.new_block(Some("ret"));
                let moved = cfg::retarget(f, p, b, at);
                if moved == 0 {
                    panic!("cannot move the edges {:?} -> {:?}", p, b);
                }
            } else {
                // Remove the Jump from p (and its single p -> b edge) and take over `p`.
                at = p;
                // Drop the pred entry in b for p.
                if let Some(k) = f.blocks[b.0].preds.iter().position(|q| *q == p) {
                    f.blocks[b.0].preds.remove(k);
                }
                // Pop the Jump terminator from p's block.
                let old_tid = f.blocks[p.0].instrs.pop().unwrap();
                f.nodes[old_tid.0].block = None;
            }

            // Emit a Ret in `at`.
            let new_ret = Instr {
                op: Op::Ret,
                ty: MType::Void,
                ops: match &along {
                    Some(v) => vec![v.clone()],
                    None => vec![],
                },
                pos: ret_pos.clone(),
                block: None,
            };
            f.add(at, new_ret);

            // Shrink the phis of b to drop pred p's operand (any count of it).
            let phis: Vec<InstrId> = f.blocks[b.0].instrs.iter()
                .take_while(|i| matches!(f.nodes[i.0].op, Op::Phi { .. }))
                .copied().collect();
            for phi_id in phis {
                // Collect the indices to drop from `from`, then drop them from both lists.
                let drop: Vec<usize> = if let Op::Phi { from } = &f.nodes[phi_id.0].op {
                    from.iter().enumerate().filter_map(|(k, q)| if *q == p { Some(k) } else { None }).collect()
                } else {
                    Vec::new()
                };
                for k in drop.into_iter().rev() {
                    if let Op::Phi { from } = &mut f.nodes[phi_id.0].op {
                        from.remove(k);
                    }
                    f.nodes[phi_id.0].ops.remove(k);
                }
            }
        }
        changed = true;
    }
    if changed {
        cfg::remove_unreachable(f);
    }
    changed
}

/// A block whose instructions are `(phi*) + ret` only — matches Java's shape check.
fn is_return_phi_block(f: &Function, b: BlockId) -> bool {
    let is = &f.blocks[b.0].instrs;
    if is.is_empty() {
        return false;
    }
    if !matches!(f.nodes[is[0].0].op, Op::Phi { .. }) {
        return false;
    }
    let last = *is.last().unwrap();
    if !matches!(f.nodes[last.0].op, Op::Ret) {
        return false;
    }
    let phis = is.iter().take_while(|i| matches!(f.nodes[i.0].op, Op::Phi { .. })).count();
    is.len() - 1 == phis
}
