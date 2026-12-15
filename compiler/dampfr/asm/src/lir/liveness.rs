//! Which of a few things (the flags, the registers) are read later before they are written, for
//! every block: the backward dataflow several passes ask for.

use crate::lir::{LFunction, LInstr};

/// What is live, one bit for each thing, where each block starts and where it ends.
pub struct Live {
    pub at_start: Vec<u32>,
    pub at_end: Vec<u32>,
}

/// `effect` gives what an instruction writes and what it reads. It writes first, seen backwards: a
/// thing it does both to is live before it.
pub fn of(f: &LFunction, successors: &[Vec<usize>], effect: impl Fn(&LInstr) -> (u32, u32)) -> Live {
    let blocks: Vec<(u32, u32)> = f.blocks.iter().map(|b| {
        b.code().rev().fold((0, 0), |(written, read), i| {
            let (w, r) = effect(i);
            (written | w, read & !w | r)
        })
    }).collect();
    let mut live = Live { at_start: vec![0; blocks.len()], at_end: vec![0; blocks.len()] };
    let mut changed = true;
    while changed {
        changed = false;
        for (b, (written, read)) in blocks.iter().enumerate().rev() {
            let end = successors[b].iter().fold(0, |l, &s| l | live.at_start[s]);
            let start = end & !written | read;
            changed |= start != live.at_start[b];
            live.at_end[b] = end;
            live.at_start[b] = start;
        }
    }
    live
}
