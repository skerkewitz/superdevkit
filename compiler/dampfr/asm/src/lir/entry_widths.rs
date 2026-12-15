//! The width of the accumulator at the start of each block, from the `rep` and `sep` in the code: part of
//! `dampf.lir.Widths`, kept here because the parser of the text form needs it too.

use std::collections::VecDeque;

use dampfr_frontend::collections::HashMap;

use crate::lir::{LFunction, LInstr, LOperand};

pub fn is_width(i: &LInstr) -> bool {
    (i.mnemonic == "rep" || i.mnemonic == "sep")
        && matches!(i.op(), Some(LOperand::Imm(imm)) if imm.expr == "$20")
}

/// Width (16 or 8) at the start of each reachable block; `None` where two ways into a block disagree.
pub fn entry_widths(f: &LFunction) -> Option<HashMap<usize, i32>> {
    let mut entry: HashMap<usize, i32> = HashMap::default();
    let mut work: VecDeque<usize> = VecDeque::new();
    entry.insert(0, 16);
    work.push_back(0);
    let succ = f.successors();
    while let Some(bi) = work.pop_front() {
        let mut width = entry[&bi];
        for i in f.blocks[bi].instrs() {
            if is_width(i) {
                width = if i.mnemonic == "rep" { 16 } else { 8 };
            }
        }
        for &s in &succ[bi] {
            match entry.get(&s).copied() {
                None => {
                    entry.insert(s, width);
                    work.push_back(s);
                }
                Some(w) if w != width => return None,
                _ => {}
            }
        }
    }
    Some(entry)
}
