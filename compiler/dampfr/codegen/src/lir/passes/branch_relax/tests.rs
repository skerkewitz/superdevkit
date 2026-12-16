use super::*;
use crate::lir::{Builder, DirectiveKind, LBlock, LDirective, LLabel};

fn ins(mn: &str, op: Option<&str>, relaxable: bool) -> LInstr {
    LInstr::new_full(mn, op.map(Into::into), None, true, true, relaxable)
}
fn label(name: &str) -> LLabel { LLabel { name: name.to_string(), text: format!("{name}:") } }
fn proc(name: &str) -> LDirective {
    LDirective { kind: DirectiveKind::Proc, label: None, args: vec![name.to_string()], comment: None, text: format!(".proc {name}") }
}

fn function_from(items: Vec<LItem>) -> LFunction {
    let mut builder = Builder::new();
    builder.add(LItem::directive(proc("f"))).unwrap();
    for i in items { builder.add(i).unwrap(); }
    builder.add(LItem::directive(LDirective { kind: DirectiveKind::EndProc, label: None, args: vec![], comment: None, text: ".endproc".to_string() })).unwrap();
    let unit = builder.finish().unwrap();
    unit.functions().next().cloned().unwrap()
}

#[test]
fn jmp_within_reach_becomes_bra() {
    // start: jmp @L0 ; @L0: rtl
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("jmp", Some("@L0"), true)),
        LItem::label(label("@L0")),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    run(&mut f);
    let mnems: Vec<_> = f.instrs().iter().map(|i| i.mnemonic).collect();
    assert_eq!(mnems, vec!["bra", "rtl"]);
}

#[test]
fn jmp_without_relaxable_marker_stays() {
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("jmp", Some("@L0"), false)),
        LItem::label(label("@L0")),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    run(&mut f);
    assert_eq!(f.instrs()[0].mnemonic, "jmp");
}

#[test]
fn branch_over_jump_inverts_and_folds() {
    // bne @skip / jmp T / @skip: rtl / T: rtl  → beq T / rtl / T: rtl
    //
    // The pass should rewrite into:
    //   beq T
    //   @skip: (removed because refs becomes 0)
    //   rtl
    //   T:
    //   rtl
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("bne", Some("@skip"), true)),
        LItem::Instr(ins("jmp", Some("T"), true)),
        LItem::label(label("@skip")),
        LItem::Instr(ins("rtl", None, false)),
        LItem::label(label("T")),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    run(&mut f);
    let mnems: Vec<_> = f.instrs().iter().map(|i| i.mnemonic).collect();
    assert_eq!(mnems, vec!["beq", "rtl", "rtl"]);
    assert_eq!(f.instrs()[0].operand.as_deref(), Some("T"));
}

#[test]
fn long_jump_out_of_reach_stays() {
    // A long body between jmp and its target, so BRA can't fit in a signed 8-bit displacement.
    let mut items = vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("jmp", Some("@far"), true)),
    ];
    for _ in 0..200 {
        items.push(LItem::Instr(ins("nop", None, false)));
    }
    items.push(LItem::label(label("@far")));
    items.push(LItem::Instr(ins("rtl", None, false)));

    let mut f = function_from(items);
    run(&mut f);
    assert_eq!(f.instrs()[0].mnemonic, "jmp");
}

// keep LBlock import live for compile symmetry with other passes
#[test]
fn empty_function_is_noop() {
    let mut f = LFunction {
        proc: proc("f").into(),
        endproc: Some(LDirective { kind: DirectiveKind::EndProc, label: None, args: vec![], comment: None, text: ".endproc".to_string() }.into()),
        blocks: vec![LBlock::default()],
    };
    run(&mut f);
    assert!(f.blocks.iter().all(|b| b.instrs().is_empty()));
}
