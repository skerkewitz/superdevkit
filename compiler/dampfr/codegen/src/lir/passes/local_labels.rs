//! Renumber ca65 cheap local labels — Rust port of `dampf.lir.LocalLabels`.
//!
//! Gives a function's local labels (ca65's cheap local labels, `@L...`) the numbers 0, 1, 2, …
//! in the order they are defined, so their names depend only on the code, not on how often or
//! in which order it was written.

use dampfr_frontend::collections::HashMap;

use crate::lir::{LFunction, LItem};

/// Renames the labels of `f` that start with `prefix`. Returns a map from the old name to the
/// new one.
pub fn renumber(f: &mut LFunction, prefix: &str) -> HashMap<String, String> {
    let mut to: HashMap<String, String> = HashMap::default();
    for b in &f.blocks {
        for i in &b.items {
            if let LItem::Label(l) = i {
                if l.name.starts_with(prefix) && !to.contains_key(&l.name) {
                    let new = format!("{prefix}{}", to.len());
                    to.insert(l.name.clone(), new);
                }
            }
        }
    }
    for b in f.blocks.iter_mut() {
        for k in 0..b.items.len() {
            let replacement = match &b.items[k] {
                LItem::Label(l) if to.contains_key(&l.name) => {
                    if l.text != format!("{}:", l.name) {
                        panic!("a local label with more on its line: {}", l.text);
                    }
                    let new_name = to[&l.name].clone();
                    Some(LItem::label(crate::lir::LLabel {
                        name: new_name.clone(),
                        text: format!("{new_name}:"),
                    }))
                }
                LItem::Instr(in_) => match in_.operand.as_deref() {
                    Some(op) if to.contains_key(op) => {
                        let new = in_.with_operand(to[op].clone());
                        Some(LItem::Instr(new))
                    }
                    _ => None,
                },
                _ => None,
            };
            if let Some(r) = replacement {
                b.items[k] = r;
            }
        }
    }
    let flat = f.items();
    f.rebuild(flat);
    to
}

#[cfg(test)]
mod tests;
