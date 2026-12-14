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
mod tests {
    use super::*;
    use crate::mir::{InstrId, ParamId, Value};
    use crate::parser::parse;
    use crate::range::Range;

    /// The block of the hint's check lies before the blocks that stay, so removing it changes
    /// their ids: each must still have the ranges of its own conditions afterwards.
    #[test]
    fn ranges_of_a_block_survive_the_removal_of_the_check() {
        let mut m = parse("\
func @f(i8 %n) -> i8 {
entry:
    %0 = cmp ult i8 %n, 11
    br %0, range, hint
hint:
    unreachable
range:
    %1 = cmp ult i8 %n, 3
    br %1, small, large
small:
    %2 = add i8 %n, 1
    ret i8 %2
large:
    ret i8 %n
}
");
        let ranges = Hints::strip(&mut m).remove(0);
        let f = &m.functions[0];
        let names: Vec<&str> = f.blocks.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["entry", "range", "small", "large"]);
        let n = |b: usize| ranges.at_unsigned(f, &Value::Param(ParamId(0)), BlockId(b)).unwrap();
        assert_eq!(n(0), Range::new(0, 255));
        assert_eq!(n(1), Range::new(0, 10));
        assert_eq!(n(2), Range::new(0, 2));
        assert_eq!(n(3), Range::new(3, 10));
        let add: InstrId = f.blocks[2].instrs[0];
        assert_eq!(ranges.of(f, &Value::Instr(add)), Some(Range::new(1, 3)));
    }
}
