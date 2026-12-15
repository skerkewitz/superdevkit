//! Byte offsets inside a function's code and the reach of short branches. Port of
//! `dampf.lir.LLayout`.

use dampfr_frontend::collections::HashMap;

use crate::lir::{LBlock, LFunction, LInstr, LItem};

/// Byte offset of every named label in `f`, from the start of the function.
pub fn label_offsets(f: &LFunction) -> HashMap<String, u32> {
    let mut at = HashMap::default();
    let mut position: u32 = 0;
    for b in &f.blocks {
        for i in &b.items {
            match i {
                LItem::Label(l) if !l.unnamed() => {
                    at.insert(l.name.clone(), position);
                }
                LItem::Instr(in_) => position += in_.length(),
                LItem::Directive(d) => position += d.data_bytes(),
                _ => {}
            }
        }
    }
    at
}

/// Byte offset where each block starts.
pub fn block_offsets(f: &LFunction) -> Vec<u32> {
    let mut at = Vec::with_capacity(f.blocks.len());
    let mut position: u32 = 0;
    for b in &f.blocks {
        at.push(position);
        position += b.bytes();
    }
    at
}

/// Whether a short branch from `at` (its first byte) reaches `to` — the branch displacement
/// (`to - (at + 2)`) must fit in a signed 8-bit field.
pub fn reaches(at: i32, to: i32) -> bool {
    let d = to - (at + 2);
    (-128..=127).contains(&d)
}

/// Whether every short branch (conditional branch or `bra`) in `f` reaches its target.
pub fn short_branches_reach(f: &LFunction) -> bool {
    let start = block_offsets(f);
    let labels = label_offsets(f);
    for (k, b) in f.blocks.iter().enumerate() {
        let Some(last) = b.last() else { continue };
        if !last.is_short_branch() { continue; }
        let Some(target) = last.target() else { continue };
        let Some(&to) = labels.get(target) else { continue };
        let mut at = start[k];
        for in_ in b.instrs() {
            if std::ptr::eq(in_, last) { break; }
            at += in_.length();
        }
        if !reaches(at as i32, to as i32) {
            return false;
        }
    }
    true
}

// LBlock helper: reproduces Java's `LBlock.last()` through the LInstr iterator.
impl LBlock {
    /// Byte offset of a specific instruction from the start of this block. Returns `None`
    /// if the instruction is not in this block (by identity).
    pub fn offset_of(&self, needle: *const LInstr) -> Option<u32> {
        let mut at: u32 = 0;
        for i in &self.items {
            if let LItem::Instr(in_) = i {
                if std::ptr::eq(in_ as *const _, needle) {
                    return Some(at);
                }
                at += in_.length();
            } else if let LItem::Directive(d) = i {
                at += d.data_bytes();
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaches_window() {
        assert!(reaches(0, 2));          // d = 0
        assert!(reaches(0, 129));        // d = +127
        assert!(!reaches(0, 130));       // d = +128
        assert!(reaches(0, -126));       // d = -128
        assert!(!reaches(0, -127));      // d = -129
    }
}
