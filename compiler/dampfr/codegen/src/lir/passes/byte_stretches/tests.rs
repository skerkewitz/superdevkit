use super::*;
use crate::lir::{Builder, LDirective, LLabel};

fn ins(mn: &str, op: Option<&str>, m16: bool) -> LInstr {
    LInstr::new_full(mn, op.map(Into::into), None, m16, true, false)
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

/// A minimal convertible stretch: sep ; sta p8 ; rep ; lda ; sec ; sbc #1 ; sep ; sta q8 ;
/// and an m16 reload of A before the RTL (otherwise Java's conservative return-might-read-A
/// check rejects). The REP and the SEP go; the stretch runs in 8 bits.
#[test]
fn simple_stretch_narrows() {
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("sep", Some("#$20"), true)), // enter 8-bit
        LItem::Instr(ins("sta", Some("a:_q"), false)),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("lda", Some("a:_x"), true)),
        LItem::Instr(ins("sec", None, true)),
        LItem::Instr(ins("sbc", Some("#$0001"), true)),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("sta", Some("a:_r"), false)),
        LItem::Instr(ins("rep", Some("#$20"), false)), // back to 16-bit
        LItem::Instr(ins("lda", Some("a:_z"), true)),  // reloads whole A
        LItem::Instr(ins("rtl", None, true)),
    ]);
    let n = run(&mut f);
    assert_eq!(n, 1, "one stretch should narrow");
    let items = f.items();
    let mnems: Vec<&str> = items
        .iter()
        .filter_map(|i| {
            if let LItem::Instr(in_) = i {
                Some(in_.mnemonic.as_str())
            } else {
                None
            }
        })
        .collect();
    // REP/SEP of the stretch gone; trailing rep/lda/rtl kept
    assert_eq!(
        mnems,
        vec!["sep", "sta", "lda", "sec", "sbc", "sta", "rep", "lda", "rtl"]
    );
    let sbc = items
        .iter()
        .filter_map(|i| if let LItem::Instr(in_) = i { Some(in_) } else { None })
        .find(|i| i.mnemonic == "sbc")
        .unwrap();
    assert_eq!(sbc.operand.as_deref(), Some("#$01"));
    assert!(!sbc.m16, "sbc should be 8 bits after narrowing");
    let kinds: Vec<DirectiveKind> = items
        .iter()
        .filter_map(|i| if let LItem::Directive(d) = i { Some(d.kind) } else { None })
        .collect();
    assert!(kinds.contains(&DirectiveKind::A8));
    assert!(kinds.contains(&DirectiveKind::A16));
}

/// A stretch whose after-SEP reads flags set inside the stretch is rejected.
#[test]
fn stretch_rejected_when_flags_read_after() {
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("lda", Some("a:_x"), true)),
        LItem::Instr(ins("sec", None, true)),
        LItem::Instr(ins("sbc", Some("#$0001"), true)),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("bcc", Some("L"), false)), // C live after the SEP
        LItem::Instr(ins("rtl", None, false)),
        LItem::label(label("L")),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    let n = run(&mut f);
    assert_eq!(n, 0);
}

/// A stretch containing a store (STA/STZ) is rejected: a 16-bit store writes two bytes.
#[test]
fn stretch_rejected_when_contains_sta() {
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("lda", Some("a:_x"), true)),
        LItem::Instr(ins("sta", Some("a:_y"), true)), // store rejects
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    let n = run(&mut f);
    assert_eq!(n, 0);
}

/// Carry from inside the stretch forbids a later ADC/SBC that reads it.
#[test]
fn stretch_rejected_when_carry_from_stretch_used() {
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("lda", Some("a:_x"), true)),
        LItem::Instr(ins("asl", Some("a"), true)), // sets carry inside the stretch
        LItem::Instr(ins("adc", Some("#$0001"), true)), // reads that carry
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    let n = run(&mut f);
    assert_eq!(n, 0);
}

/// Immediate of A whose value is an expression (not $XX) is rejected.
#[test]
fn stretch_rejected_when_immediate_is_expression() {
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("lda", Some("#.loword(_sym)"), true)),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    let n = run(&mut f);
    assert_eq!(n, 0);
}

/// Hardware register in a long operand is rejected (reading two IO regs changes behaviour).
#[test]
fn stretch_rejected_when_reads_hw_register() {
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("lda", Some("f:$002137"), true)), // hw register (RDVRAMH etc.)
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    let n = run(&mut f);
    assert_eq!(n, 0);
}
