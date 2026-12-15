//! Rust port of `dampf.backend.Timing.lineCosts` — sets the per-visit cycle bounds on every C
//! source-line header of a post-selection [`LFunction`]. Mutates the function in place; the
//! [`crate::lir::printer`] then prints the `[ n mc ]` (or `[ best-worst mc + calls ]`) suffix
//! on each header.
//!
//! A conditional branch contributes its not-taken cost to the best case and its taken cost to
//! the worst case; everything else contributes its fixed cost to both. A line that contains a
//! label gets no sum (entry from a branch skips the preceding instructions), and neither does one
//! with a block move of unknown length. `calls` is set
//! when any contributing instruction is `jsl`/`jsr`.

use crate::backend::timing::{self, UNBOUNDED};
use crate::lir::{block_moves, Cycles, LBlock, LFunction, LInstr, LItem, LSourceLine};
use crate::target::master_cycles::Code;

/// Set `LSourceLine.cycles` on every header of `f` in place, using `code` for FastROM /
/// SlowROM / bank-$7F variable widths. Matches `dampf.backend.Timing.lineCosts` byte-for-byte on
/// its output.
pub fn set(f: &mut LFunction, code: &Code) {
    let moves = block_moves::bytes(f);
    let mut header_idx: Option<(usize, usize)> = None; // (block, item)
    let mut best: u64 = 0;
    let mut worst: u64 = 0;
    let mut labeled = false;
    let mut calls = false;
    for b_idx in 0..f.blocks.len() {
        for i_idx in 0..f.blocks[b_idx].items.len() {
            match &f.blocks[b_idx].items[i_idx] {
                LItem::SourceLine(_) => {
                    commit(&mut f.blocks, header_idx, best, worst, labeled, calls);
                    header_idx = Some((b_idx, i_idx));
                    best = 0;
                    worst = 0;
                    labeled = false;
                    calls = false;
                }
                LItem::Label(_) => {
                    labeled = true;
                }
                LItem::Instr(ins) => {
                    let (b_add, w_add) = cost(ins, code, moves.get(&(b_idx, i_idx)).copied());
                    best = best.saturating_add(b_add);
                    worst = worst.saturating_add(w_add);
                    if ins.is_call() {
                        calls = true;
                    }
                }
                _ => {}
            }
        }
    }
    commit(&mut f.blocks, header_idx, best, worst, labeled, calls);
}

fn cost(ins: &LInstr, code: &Code, moved: Option<i64>) -> (u64, u64) {
    if ins.is_conditional_branch() {
        let nt = ins.master(code);
        let t = ins.master_taken(code);
        (nt.best as u64, t.worst as u64)
    } else {
        let m = timing::cost_of(ins, code, moved);
        (m.best as u64, m.worst as u64)
    }
}

fn commit(blocks: &mut [LBlock], header: Option<(usize, usize)>, best: u64, worst: u64, labeled: bool, calls: bool) {
    let Some((b, i)) = header else { return; };
    let LItem::SourceLine(sl) = &mut blocks[b].items[i] else { return; };
    *sl = std::sync::Arc::new(LSourceLine {
        text: sl.text.clone(),
        cycles: if !labeled && worst > 0 && worst < UNBOUNDED as u64 {
            Some(Cycles { best: best as u32, worst: worst as u32, calls })
        } else {
            None
        },
    });
}
