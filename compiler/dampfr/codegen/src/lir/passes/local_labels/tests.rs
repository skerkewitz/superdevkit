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
