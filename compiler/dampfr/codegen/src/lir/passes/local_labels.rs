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
mod tests {
    use super::*;
    use crate::lir::{Builder, DirectiveKind, LDirective, LInstr, LLabel};

    fn ins(mn: &str, op: Option<&str>) -> LInstr {
        LInstr::new_full(mn, op.map(Into::into), None, true, true, false)
    }

    fn label(name: &str) -> LLabel {
        LLabel { name: name.to_string(), text: format!("{name}:") }
    }

    fn function_from(items: Vec<LItem>) -> LFunction {
        let mut builder = Builder::new();
        builder
            .add(LItem::directive(LDirective {
                kind: DirectiveKind::Proc,
                label: None,
                args: vec!["f".to_string()],
                comment: None,
                text: ".proc f".to_string(),
            }))
            .unwrap();
        for i in items {
            builder.add(i).unwrap();
        }
        builder
            .add(LItem::directive(LDirective {
                kind: DirectiveKind::EndProc,
                label: None,
                args: vec![],
                comment: None,
                text: ".endproc".to_string(),
            }))
            .unwrap();
        let unit = builder.finish().unwrap();
        unit.functions().next().cloned().unwrap()
    }

    #[test]
    fn renumbers_in_definition_order() {
        let mut f = function_from(vec![
            LItem::label(label("entry")),
            LItem::Instr(ins("lda", Some("#$00"))),
            LItem::Instr(ins("bne", Some("@L5"))),
            LItem::Instr(ins("bra", Some("@L9"))),
            LItem::label(label("@L5")),
            LItem::Instr(ins("nop", None)),
            LItem::Instr(ins("bne", Some("@L5"))),
            LItem::label(label("@L9")),
            LItem::Instr(ins("rts", None)),
        ]);
        let map = renumber(&mut f, "@L");
        assert_eq!(map.get("@L5").map(String::as_str), Some("@L0"));
        assert_eq!(map.get("@L9").map(String::as_str), Some("@L1"));
        let mnems_ops: Vec<(String, Option<String>)> = f
            .instrs()
            .into_iter()
            .map(|i| (i.mnemonic.to_string(), i.operand.as_deref().map(str::to_string)))
            .collect();
        assert!(mnems_ops.contains(&("bne".to_string(), Some("@L0".to_string()))));
        assert!(mnems_ops.contains(&("bra".to_string(), Some("@L1".to_string()))));
        let labels: Vec<String> = f
            .blocks
            .iter()
            .filter_map(|b| b.label().map(|l| l.name.clone()))
            .collect();
        assert!(labels.contains(&"@L0".to_string()));
        assert!(labels.contains(&"@L1".to_string()));
    }

    #[test]
    fn leaves_other_labels_alone() {
        let mut f = function_from(vec![
            LItem::label(label("entry")),
            LItem::Instr(ins("bne", Some("@L5"))),
            LItem::label(label("@L5")),
            LItem::Instr(ins("rts", None)),
        ]);
        let map = renumber(&mut f, "@L");
        assert_eq!(map.len(), 1);
        let labels: Vec<String> = f
            .blocks
            .iter()
            .filter_map(|b| b.label().map(|l| l.name.clone()))
            .collect();
        assert!(labels.contains(&"entry".to_string()));
    }

    #[test]
    fn empty_function_returns_empty_map() {
        let mut f = function_from(vec![]);
        let map = renumber(&mut f, "@L");
        assert!(map.is_empty());
    }

    #[test]
    fn prefix_does_not_match_anything() {
        let mut f = function_from(vec![
            LItem::label(label("entry")),
            LItem::Instr(ins("bne", Some("@M1"))),
            LItem::label(label("@M1")),
            LItem::Instr(ins("rts", None)),
        ]);
        let map = renumber(&mut f, "@L");
        assert!(map.is_empty());
        let labels: Vec<String> = f
            .blocks
            .iter()
            .filter_map(|b| b.label().map(|l| l.name.clone()))
            .collect();
        assert!(labels.contains(&"@M1".to_string()));
    }

    #[test]
    #[should_panic(expected = "local label with more on its line")]
    fn panics_when_label_text_is_not_plain() {
        let mut f = function_from(vec![
            LItem::label(LLabel {
                name: "@L0".to_string(),
                text: "@L0: ; with comment".to_string(),
            }),
            LItem::Instr(ins("rts", None)),
        ]);
        renumber(&mut f, "@L");
    }
}
