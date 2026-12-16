use super::*;
use crate::lir::{Builder, DirectiveKind, LDirective, LLabel};

fn ins(mn: &str, op: Option<&str>) -> LInstr {
    LInstr::new_full(mn, op.map(Into::into), None, true, true, false)
}

fn ins8(mn: &str, op: Option<&str>) -> LInstr {
    LInstr::new_full(mn, op.map(Into::into), None, false, true, false)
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

/// STA p / LDX p → STA p / TAX
#[test]
fn sta_ldx_becomes_sta_tax() {
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("lda", Some("_a"))),
        LItem::Instr(ins("sta", Some("_p"))),
        LItem::Instr(ins("ldx", Some("_p"))),
        LItem::Instr(ins("rtl", None)),
    ]);
    let n = Peephole::new().run(&mut f);
    assert!(n >= 1);
    let mnems: Vec<_> = f.instrs().iter().map(|i| i.mnemonic).collect();
    assert_eq!(mnems, vec!["lda", "sta", "tax", "rtl"]);
}

/// REP #$20 / SEP #$20 with 8-bit A before: both go.
#[test]
fn rep_sep_both_go_when_already_8bit() {
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins8("rep", Some("#$20"))), // m16=false (A is 8-bit before REP)
        LItem::Instr(ins("sep", Some("#$20"))),  // m16=true (A is 16-bit before SEP)
        LItem::Instr(ins8("sta", Some("_p"))),
        LItem::Instr(ins8("rtl", None)),
    ]);
    let n = Peephole::new().run(&mut f);
    assert!(n >= 1);
    let mnems: Vec<_> = f.instrs().iter().map(|i| i.mnemonic).collect();
    assert_eq!(mnems, vec!["sta", "rtl"]);
}

/// 2 × LSR A / 3 × ASL A → AND #$FFFC / ASL A
#[test]
fn lsr_asl_folds_to_and_mask() {
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("lsr", Some("a"))),
        LItem::Instr(ins("lsr", Some("a"))),
        LItem::Instr(ins("asl", Some("a"))),
        LItem::Instr(ins("asl", Some("a"))),
        LItem::Instr(ins("asl", Some("a"))),
        LItem::Instr(ins("rtl", None)),
    ]);
    let n = Peephole::new().run(&mut f);
    assert!(n >= 1);
    let items: Vec<_> = f.instrs().iter().map(|i| (i.mnemonic, i.operand.clone())).collect();
    // Expect: and #$FFFC ; asl a ; rtl
    assert!(items.iter().any(|(m, op)| m == "and" && op.as_deref() == Some("#$FFFC")));
    let asl_count = items.iter().filter(|(m, _)| m == "asl").count();
    assert_eq!(asl_count, 1);
}

/// LDA x / XBA / AND #$00FF → LDA x+1 / AND #$00FF for a plain memory operand.
#[test]
fn lda_xba_and_folds_to_lda_plus_one() {
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("lda", Some("_p"))),
        LItem::Instr(ins("xba", None)),
        LItem::Instr(ins("and", Some("#$00FF"))),
        LItem::Instr(ins("rtl", None)),
    ]);
    let n = Peephole::new().run(&mut f);
    assert!(n >= 1);
    let mnems: Vec<_> = f.instrs().iter().map(|i| (i.mnemonic, i.operand.clone())).collect();
    // xba gone; the LDA now reads +1.
    assert!(mnems.iter().any(|(m, _)| m == "and"));
    assert!(!mnems.iter().any(|(m, _)| m == "xba"));
    let lda = mnems.iter().find(|(m, _)| m == "lda").unwrap();
    assert_eq!(lda.1.as_deref(), Some("_p+1"));
}

/// CMP #0 after LDA with the same width is dropped when C is not read.
#[test]
fn cmp_zero_after_lda_dropped() {
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("lda", Some("_p"))),
        LItem::Instr(ins("cmp", Some("#$0000"))), // redundant: LDA sets N/Z for A already
        LItem::Instr(ins("bne", Some("L"))),
        LItem::Instr(ins("rtl", None)),
        LItem::label(label("L")),
        LItem::Instr(ins("rtl", None)),
    ]);
    Peephole::new().run(&mut f);
    let mnems: Vec<_> = f.instrs().iter().map(|i| i.mnemonic).collect();
    assert!(!mnems.contains(&"cmp".into()));
}

/// indexOpsAbove: LDA x / LDX #k / CMP #0 → LDX #k / LDA x ; CMP #0 is then dropped.
#[test]
fn index_load_moves_above_lda_for_cmp_zero() {
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("lda", Some("_p"))),
        LItem::Instr(ins("ldx", Some("#$0005"))),
        LItem::Instr(ins("cmp", Some("#$0000"))),
        LItem::Instr(ins("bne", Some("L"))),
        LItem::Instr(ins("rtl", None)),
        LItem::label(label("L")),
        LItem::Instr(ins("rtl", None)),
    ]);
    Peephole::new().run(&mut f);
    let mnems: Vec<_> = f.instrs().iter().map(|i| i.mnemonic).collect();
    // Expect LDX moved above LDA, then the CMP dropped by the second rule.
    let ldx_pos = mnems.iter().position(|m| m == "ldx").unwrap();
    let lda_pos = mnems.iter().position(|m| m == "lda").unwrap();
    assert!(ldx_pos < lda_pos, "ldx should come before lda: {mnems:?}");
    assert!(!mnems.contains(&"cmp".into()));
}
