//! Range hints. Direct port of `dampf.mir.Hints`.
//!
//! A hint such as `DAMPF_RANGE(i, 0, 15)` is lowered to comparisons that branch to an
//! `Unreachable` block: the range analysis learns from the branches what the hint says, and
//! the interpreter fails if it does not hold. The SNES code must not pay for them, so the
//! ranges are computed first, with the checks, and then every branch to such a block becomes a
//! jump to its other side. The ranges stay true: the code that remains is the same, only
//! without the checks.

use crate::analysis::Ranges;
use crate::cfg;
use crate::dead_code;
use crate::mir::{BlockId, Function, Module, Op};

pub struct Hints;

impl Hints {
    /// Removes the checks for every function of `m`; returns each function's ranges, computed
    /// while they were there. Module functions are indexed by their position in `m.functions`.
    pub fn strip(m: &mut Module) -> Vec<Ranges> {
        let mut out = Vec::with_capacity(m.functions.len());
        for f in &mut m.functions {
            let mut ranges = Ranges::analyze(f);
            let changed = strip_function(f);
            if changed {
                if let Some(new_ids) = cfg::remove_unreachable_renumbering(f) {
                    ranges.renumber_blocks(&new_ids);
                }
                dead_code::run(f);
            }
            out.push(ranges);
        }
        out
    }
}

/// Rewrites each branch that targets an Unreachable-only block as a jump to its other side.
/// Returns whether any branch was rewritten.
fn strip_function(f: &mut Function) -> bool {
    let mut changed = false;
    let block_ids: Vec<BlockId> = (0..f.blocks.len()).map(BlockId).collect();
    for b in block_ids {
        let Some(tid) = f.terminator(b) else { continue };
        let (if_true, if_false) = match f.nodes[tid.0].op {
            Op::Branch { if_true, if_false, .. } if if_true != if_false => (if_true, if_false),
            _ => continue,
        };
        if is_unreachable(f, if_false) {
            cfg::jump_to(f, b, if_true);
            changed = true;
        } else if is_unreachable(f, if_true) {
            cfg::jump_to(f, b, if_false);
            changed = true;
        }
    }
    changed
}

fn is_unreachable(f: &Function, b: BlockId) -> bool {
    let block = &f.blocks[b.0];
    block.instrs.len() == 1 && matches!(f.nodes[block.instrs[0].0].op, Op::Unreachable)
}

#[cfg(test)]
mod tests;
