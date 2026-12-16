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

/// loops_of: a tight self-loop at block 1, header found.
#[test]
fn natural_loop_detected() {
    // b0: ldx #n ; bra head
    // b1 (head): dex ; cpx #0 ; bne head
    // b2: rtl
    let mut f = function_from(vec![
        LItem::Instr(ins("ldx", Some("#$0005"), true)),
        LItem::Instr(ins("bra", Some("head"), true)),
        LItem::label(label("head")),
        LItem::Instr(ins("dex", None, true)),
        LItem::Instr(ins("cpx", Some("#$0000"), true)),
        LItem::Instr(ins("bne", Some("head"), true)),
        LItem::Instr(ins("rtl", None, true)),
    ]);
    let succ = f.successors();
    let loops = loops_of(&succ, &LFunction::predecessors(&succ));
    assert_eq!(loops.len(), 1);
    assert!(loops[0].contains(&f.block_index("head").unwrap()));
    // run touches nothing in this shape: no REP/SEP inside the loop, switches == 0.
    let changed = run(&mut f, false);
    assert_eq!(changed, 0);
}

/// endsIn16: a block with a REP at the end ends in 16-bit.
#[test]
fn ends_in_16_tracks_width_switches() {
    let f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("rtl", None, true)),
    ]);
    assert!(ends_in_16(&f.blocks[0]));

    let f2 = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    assert!(!ends_in_16(&f2.blocks[0]));
}

/// narrows: ADC with a CLC before it narrows; without it, no.
#[test]
fn narrows_adc_needs_clc_before() {
    let f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("clc", None, true)),
        LItem::Instr(ins("adc", Some("#$0001"), true)),
        LItem::Instr(ins("rtl", None, true)),
    ]);
    let code = f.blocks[0].instrs();
    // adc is at index 1 within instrs (clc first)
    assert!(narrows(&code, 1));

    let f2 = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("adc", Some("#$0001"), true)),
        LItem::Instr(ins("rtl", None, true)),
    ]);
    let code2 = f2.blocks[0].instrs();
    assert!(!narrows(&code2, 0));
}

/// drop_pairs: SEP ; LDX ; REP collapses when the SEP/REP are the two to drop.
#[test]
fn drop_pairs_collapses_mismatched_switches() {
    // Before: REP ; NOP ; SEP (LDX between would be ANY_WIDTH too). The REP and SEP are
    // opposite, with a width-indifferent nop between: both go.
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("ldx", Some("#$0000"), true)),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    drop_pairs(&mut f.blocks[0]);
    let mnems: Vec<_> = f.blocks[0]
        .instrs()
        .iter()
        .map(|i| i.mnemonic)
        .collect();
    assert_eq!(mnems, vec!["ldx", "rtl"]);
}

/// Loop with an inner SEP/STZ-indexed/REP pair should move the SEP before the loop and the
/// REP to the exit. This matches the Java javadoc's clearing-loop example.
#[test]
fn simple_loop_converts() {
    // b0 (entry): ldx #0 ; bra head
    // b1 (head): sep #$20 ; stz t,x ; rep #$20 ; inx ; cpx #n ; bne head
    // b2 (exit): rtl
    let mut f = function_from(vec![
        LItem::Instr(ins("ldx", Some("#$0000"), true)),
        LItem::Instr(ins("bra", Some("head"), true)),
        LItem::label(label("head")),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("stz", Some("a:_t,x"), false)),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("inx", None, true)),
        LItem::Instr(ins("cpx", Some("#$0005"), true)),
        LItem::Instr(ins("bne", Some("head"), true)),
        LItem::Instr(ins("rtl", None, true)),
    ]);
    let n = run(&mut f, false);
    assert_eq!(n, 1, "the loop should convert");
    // Entry block now ends with SEP ; BRA head
    let entry = &f.blocks[0];
    let entry_mnems: Vec<_> = entry.instrs().iter().map(|i| i.mnemonic).collect();
    assert_eq!(entry_mnems, vec!["ldx", "sep", "bra"]);
    // Loop head: no inner REP/SEP left (switches dropped)
    let head_idx = f.block_index("head").unwrap();
    let head_mnems: Vec<_> = f.blocks[head_idx]
        .instrs()
        .iter()
        .map(|i| i.mnemonic)
        .collect();
    assert_eq!(head_mnems, vec!["stz", "inx", "cpx", "bne"]);
    // Exit (rtl's block) now starts with REP #$20
    let exit_block = f
        .blocks
        .iter()
        .find(|b| b.instrs().iter().any(|i| i.mnemonic == "rtl"))
        .unwrap();
    let exit_mnems: Vec<_> = exit_block.instrs().iter().map(|i| i.mnemonic).collect();
    assert_eq!(exit_mnems, vec!["rep", "rtl"]);
}

/// A simple loop that opens/closes in 8-bit around an unknown-immediate body should NOT be
/// converted (no width switches inside the loop, switches==0).
#[test]
fn no_switches_no_conversion() {
    let mut f = function_from(vec![
        LItem::Instr(ins("ldx", Some("#$0005"), true)),
        LItem::Instr(ins("bra", Some("head"), true)),
        LItem::label(label("head")),
        LItem::Instr(ins("dex", None, true)),
        LItem::Instr(ins("cpx", Some("#$0000"), true)),
        LItem::Instr(ins("bne", Some("head"), true)),
        LItem::Instr(ins("rtl", None, true)),
    ]);
    let n = run(&mut f, false);
    assert_eq!(n, 0);
}
