//! Natural loops. Direct port of `dampf.mir.Loops`.
//!
//! A loop is its header block, every block that can reach a latch without leaving the loop,
//! and the latches (predecessors of the header that the header dominates). Sorted innermost
//! first (smallest block set first), so a pass that uses them hits an inner loop before its
//! outer loop.

use crate::cfg;
use crate::mir::*;
use dampfr_frontend::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
pub struct Loop {
    pub head: BlockId,
    /// The loop's blocks in insertion order (head first, then the backward walk from the
    /// latches). Matches Java's `LinkedHashSet` iteration.
    pub blocks: Vec<BlockId>,
    pub latches: Vec<BlockId>,
}

impl Loop {
    pub fn contains(&self, b: BlockId) -> bool {
        self.blocks.contains(&b)
    }
}

pub fn find(f: &Function) -> Vec<Loop> {
    let idom = cfg::idoms(f);
    let mut loops: Vec<Loop> = Vec::new();
    for h_idx in 0..f.blocks.len() {
        let head = BlockId(h_idx);
        let mut latches: Vec<BlockId> = Vec::new();
        for p in &f.blocks[head.0].preds {
            if idom.contains_key(p) && dominates(head, *p, &idom) && !latches.contains(p) {
                latches.push(*p);
            }
        }
        if latches.is_empty() {
            continue;
        }
        let mut set: HashSet<BlockId> = HashSet::default();
        let mut order: Vec<BlockId> = Vec::new();
        set.insert(head);
        order.push(head);
        // Java's `Loops.find` seeds an `ArrayDeque` with `latches` and uses `pop` (removes
        // from head) + `addAll(b.preds())` (adds to tail): FIFO walk. Keep the same order so
        // downstream passes that iterate `lp.blocks` (Licm, etc.) see the same sequence —
        // the Licm hoist order is observable in the preheader's instruction order.
        let mut work: std::collections::VecDeque<BlockId> = latches.iter().copied().collect();
        while let Some(b) = work.pop_front() {
            if set.insert(b) {
                order.push(b);
                for p in &f.blocks[b.0].preds {
                    work.push_back(*p);
                }
            }
        }
        loops.push(Loop { head, blocks: order, latches });
    }
    loops.sort_by_key(|l| l.blocks.len());
    loops
}

/// Does `a` dominate `b` (in the idom tree)?
pub fn dominates(a: BlockId, b: BlockId, idom: &HashMap<BlockId, BlockId>) -> bool {
    let mut x = Some(b);
    while let Some(cur) = x {
        if cur == a {
            return true;
        }
        let next = idom.get(&cur).copied();
        x = match next {
            Some(n) if n != cur => Some(n),
            _ => None, // entry's idom points at itself: stop
        };
    }
    false
}
