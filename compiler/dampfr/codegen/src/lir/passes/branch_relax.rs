//! Branch relaxation — Rust port of `dampf.lir.BranchRelax`.
//!
//! The code generator writes every jump and conditional branch between blocks in its long form,
//! marked [`LInstr::relaxable`]. This pass gives them the short form where it reaches. It runs
//! in rounds — each round shortens every marked branch that reaches its target in the code of
//! the round before — until nothing changes. Shorter code only brings targets closer, so what
//! reached once still reaches.
//!
//! The forms, with `@s` a local label only the branch refers to:
//!
//! - `JMP T` → `BRA T`
//! - `Bc @s / JMP T / @s:` → `B!c T`
//! - `Bc @s / ... / @s: JMP T`, where nothing falls into `@s`, → `Bc T / ...`, and the jump
//!   after `@s` goes.

use dampfr_frontend::collections::{HashMap, HashSet};

use crate::lir::layout;
use crate::lir::{LFunction, LInstr, LItem};

/// Run the pass to a fixed point.
pub fn run(f: &mut LFunction) {
    while round(f) {
        // again, on the shorter code
    }
}

fn round(f: &mut LFunction) -> bool {
    let items = f.items();
    let n = items.len();
    let mut pos: Vec<u32> = vec![0; n + 1];
    let mut label_pos: HashMap<String, u32> = HashMap::default();
    let mut label_index: HashMap<String, usize> = HashMap::default();
    let mut refs: HashMap<String, u32> = HashMap::default();
    for (k, i) in items.iter().enumerate() {
        pos[k + 1] = pos[k] + match i {
            LItem::Instr(in_) => in_.length(),
            LItem::Directive(d) => d.data_bytes(),
            _ => 0,
        };
        if let LItem::Label(l) = i {
            if !l.unnamed() {
                label_pos.insert(l.name.clone(), pos[k]);
                label_index.insert(l.name.clone(), k);
            }
        }
        if let LItem::Instr(in_) = i {
            if let Some(op) = in_.operand.as_deref() {
                *refs.entry(op.to_string()).or_insert(0) += 1;
            }
        }
        if let LItem::Directive(d) = i {
            for entry in d.table_entries() {
                *refs.entry(entry).or_insert(0) += 1;
            }
        }
    }

    let mut replace: HashMap<usize, LItem> = HashMap::default();
    let mut remove: HashSet<usize> = HashSet::default();

    for k in 0..n {
        if remove.contains(&k) { continue; }
        let in_ = match &items[k] {
            LItem::Instr(in_) => in_.clone(),
            _ => continue,
        };
        if !in_.relaxable { continue; }
        if in_.is_conditional_branch() {
            let skip = match in_.operand.as_deref() {
                Some(s) if s.starts_with('@') => s.to_string(),
                _ => continue,
            };
            if refs.get(&skip).copied().unwrap_or(0) != 1 { continue; }
            let Some(&s) = label_index.get(&skip) else { continue };

            // (1) branch to a jump that nothing falls into: Bc @s / ... / @s: JMP T → Bc T / ... / the jump goes.
            let m = next_code(&items, s);
            let before = previous_code(&items, s);
            if let (Some(m), Some(before)) = (m, before) {
                if let (LItem::Instr(jump), LItem::Instr(prev)) = (&items[m], &items[before]) {
                    if is_relaxable_jump(jump) && !prev.falls_through() {
                        if let Some(&to) = label_pos.get(jump.operand.as_deref().unwrap_or("")) {
                            let to_i = to as i32;
                            let adjusted = if to > pos[m] { to_i - jump.length() as i32 } else { to_i };
                            if layout::reaches(pos[k] as i32, adjusted) {
                                let op_text = jump.operand.clone().unwrap();
                                replace.insert(k, LItem::Instr(in_.with_operand(op_text)));
                                remove.insert(s);
                                remove.insert(m);
                                continue;
                            }
                        }
                    }
                }
            }

            // (2) branch over a jump: Bc @s / JMP T / @s: → B!c T.
            let j = next_code(&items, k);
            if let Some(j) = j {
                if let LItem::Instr(jump) = &items[j] {
                    if is_relaxable_jump(jump) && next_code(&items, j) == Some(s) {
                        if let Some(&to) = label_pos.get(jump.operand.as_deref().unwrap_or("")) {
                            let to_i = to as i32;
                            let adjusted = if to > pos[j] { to_i - jump.length() as i32 } else { to_i };
                            if layout::reaches(pos[k] as i32, adjusted) {
                                let inv = inverse(&in_.mnemonic);
                                let new = LInstr::new_full(inv, jump.operand.clone(), in_.comment.clone(), in_.m16, in_.x16, true);
                                replace.insert(k, LItem::Instr(new));
                                remove.insert(j);
                                remove.insert(s);
                            }
                        }
                    }
                }
            }
        } else if in_.mnemonic == "jmp" && is_relaxable_jump(&in_) {
            if let Some(op) = in_.operand.as_deref() {
                if let Some(&to) = label_pos.get(op) {
                    if layout::reaches(pos[k] as i32, to as i32) {
                        replace.insert(k, LItem::Instr(in_.with_mnemonic("bra")));
                    }
                }
            }
        }
    }

    if replace.is_empty() && remove.is_empty() {
        return false;
    }
    let mut out = Vec::new();
    for k in 0..n {
        if remove.contains(&k) { continue; }
        out.push(replace.remove(&k).unwrap_or_else(|| items[k].clone()));
    }
    f.rebuild(out);
    true
}

fn is_relaxable_jump(in_: &LInstr) -> bool {
    in_.relaxable && (in_.mnemonic == "jmp" || in_.mnemonic == "bra") && in_.operand.is_some()
}

/// Index of the next instruction or label after `k` (comments and directives skipped).
fn next_code(items: &[LItem], k: usize) -> Option<usize> {
    for j in (k + 1)..items.len() {
        if matches!(items[j], LItem::Instr(_) | LItem::Label(_)) {
            return Some(j);
        }
    }
    None
}

fn previous_code(items: &[LItem], k: usize) -> Option<usize> {
    for j in (0..k).rev() {
        if matches!(items[j], LItem::Instr(_) | LItem::Label(_)) {
            return Some(j);
        }
    }
    None
}

/// The branch with inverted condition (bcc ↔ bcs, beq ↔ bne, …). Panics for non-branch names.
pub fn inverse(branch: &str) -> &'static str {
    match branch {
        "bcc" => "bcs",
        "bcs" => "bcc",
        "beq" => "bne",
        "bne" => "beq",
        "bmi" => "bpl",
        "bpl" => "bmi",
        "bvc" => "bvs",
        "bvs" => "bvc",
        other => panic!("not a conditional branch: {other}"),
    }
}

#[cfg(test)]
mod tests;
