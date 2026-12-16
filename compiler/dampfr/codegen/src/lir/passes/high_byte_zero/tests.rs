use super::*;
use crate::lir::{Builder, DirectiveKind, LDirective, LLabel};

fn ins(mn: &str, op: Option<&str>, m16: bool) -> LInstr {
    LInstr::new_full(mn, op.map(Into::into), None, m16, true, false)
}

fn label(name: &str) -> LLabel {
    LLabel { name: name.to_string(), text: format!("{name}:") }
}

fn function_from(items: Vec<LItem>) -> LFunction {
    let mut builder = Builder::new();
    builder.add(LItem::directive(LDirective {
        kind: DirectiveKind::Proc, label: None, args: vec!["f".to_string()], comment: None,
        text: ".proc f".to_string(),
    })).unwrap();
    for i in items { builder.add(i).unwrap(); }
    builder.add(LItem::directive(LDirective {
        kind: DirectiveKind::EndProc, label: None, args: vec![], comment: None, text: ".endproc".to_string(),
    })).unwrap();
    let unit = builder.finish().unwrap();
    unit.functions().next().cloned().unwrap()
}

fn no_ext(_o: &Owner) -> bool { false }

#[test]
fn after_lda_small_imm_zeros_a() {
    let i = ins("lda", Some("#$12"), true);
    let s = after(&i, 0, &no_ext);
    assert_eq!(s & A, A);
}

#[test]
fn after_jsr_wipes_all() {
    let i = ins("jsr", Some("f"), true);
    let s = after(&i, A | X | Y, &no_ext);
    assert_eq!(s, 0);
}

#[test]
fn after_tax_copies_a_bit() {
    let s = after(&ins("tax", None, true), A, &no_ext);
    assert_eq!(s & X, X);
    let s = after(&ins("tax", None, true), 0, &no_ext);
    assert_eq!(s & X, 0);
}

#[test]
fn whole_stretch_narrows() {
    // The first stretch (rep/lda #$0001/sep) establishes B=0 and cannot narrow (entry
    // state is 0, so zero-at-REP is false). The second stretch (rep/lda #$0005/sep)
    // runs with B=0 known before the REP and after the SEP, so "whole" narrows it:
    // REP and SEP go, LDA #$0005 becomes LDA #$05 wrapped in .a8/.a16.
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("lda", Some("#$0001"), true)),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("sta", Some("_foo"), false)),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("lda", Some("#$0005"), true)),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    let changed = run(&mut f, &no_ext);
    assert!(changed > 0, "expected the second stretch to narrow");
    // The second LDA becomes 8-bit with its low byte.
    let has_narrowed = f.instrs().iter().any(|i|
        i.mnemonic == "lda" && !i.m16 && i.operand.as_deref() == Some("#$05")
    );
    assert!(has_narrowed, "expected lda #$05 (narrowed): got {:?}",
        f.instrs().iter().map(|i| (i.mnemonic, i.operand.clone(), i.m16)).collect::<Vec<_>>());
    // The first REP+SEP pair stays (enclosing the unreducible lda #$0001);
    // the second pair goes.
    let rep_count = f.instrs().iter().filter(|i| i.mnemonic == "rep").count();
    let sep_count = f.instrs().iter().filter(|i| i.mnemonic == "sep").count();
    assert_eq!(rep_count, 1, "only the first rep stays");
    assert_eq!(sep_count, 1, "only the first sep stays");
}

#[test]
fn up_narrowing_from_function_entry() {
    // A function that enters with B=0 (zero_extended on nothing but the pass starts with
    // state 0): no direct way to test the "up" branch's special `!rep && from==0` path,
    // because the pass's entry state is 0. Instead, verify the pass is idempotent on a
    // single 16-bit stretch when B is not known 0: it does nothing.
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("lda", Some("_foo"), true)),   // Mem, not small — doesn't narrow
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    let before = f.instrs().len();
    run(&mut f, &no_ext);
    // Pass must not change the shape (the single load from memory doesn't narrow).
    assert_eq!(f.instrs().len(), before);
}

#[test]
fn zero_before_wipes_on_call() {
    // Dataflow: after jsr, A/X/Y all 0 are gone.
    let f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("sep", Some("#$20"), false)),
        LItem::Instr(ins("lda", Some("#$12"), false)),
        LItem::Instr(ins("jsr", Some("other"), false)),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    let zb = zero_before(&f, &no_ext);
    // Instruction 0 of block 0 is "sep" — no high-byte-zero bits yet (A unknown).
    // After sep, A still 0? sep #$20 switches width but does not zero A.
    // The real guarantee: after jsr, nothing is zero.
    // Find the rtl's state.
    let rtl_pos = f.blocks[0].instrs().iter().position(|i| i.mnemonic == "rtl").unwrap();
    let s = zb.get(&(0, rtl_pos)).copied().unwrap_or(99);
    assert_eq!(s, 0, "jsr wiped everything");
}

#[test]
fn empty_function_is_noop() {
    let mut f = function_from(vec![]);
    let changed = run(&mut f, &no_ext);
    assert_eq!(changed, 0);
}

#[test]
fn no_sixteen_bit_code_is_noop() {
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(ins("sep", Some("#$20"), false)),
        LItem::Instr(ins("lda", Some("#$42"), false)),
        LItem::Instr(ins("sta", Some("_g"), false)),
        LItem::Instr(ins("rtl", None, false)),
    ]);
    let changed = run(&mut f, &no_ext);
    assert_eq!(changed, 0);
}

/// Only the owner "clean" names a place whose high byte is 0.
fn ext(o: &Owner) -> bool { o.key == "clean" }

fn owned(i: LInstr, key: &str, word: i32) -> LInstr {
    i.with_owner(Some(Owner { key: key.into(), incoming: false, word }))
}

/// `load` in 16 bits, then a byte load whose mask is needed unless `load` left B 0. Whether
/// the mask is still there after the pass.
fn keeps_mask_after(load: LInstr) -> bool {
    let mut f = function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(load),
        LItem::Instr(ins("sta", Some("_w"), true)),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("lda", Some("_b"), false)),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("and", Some("#$00FF"), true)),
        LItem::Instr(ins("sta", Some("_v"), true)),
        LItem::Instr(ins("rtl", None, true)),
    ]);
    run(&mut f, &ext);
    f.instrs().iter().any(|i| i.mnemonic == "and")
}

#[test]
fn mask_goes_after_a_clean_place_only() {
    let lda = |op: &str| ins("lda", Some(op), true);
    assert!(!keeps_mask_after(owned(lda("z:dampf_frame+4"), "clean", 0)));
    // a byte whose high byte its code left as it was
    assert!(keeps_mask_after(owned(lda("z:dampf_frame+4"), "dirty", 0)));
    // nobody's place
    assert!(keeps_mask_after(lda("z:dampf_frame+4")));
    // not the clean place itself, but what lies behind it
    assert!(keeps_mask_after(owned(lda("z:dampf_frame+6"), "clean", 2)));
    assert!(keeps_mask_after(owned(lda("a:dampf_frame+4,x"), "clean", 0)));
    assert!(keeps_mask_after(owned(lda("[dampf_frame+4],y"), "clean", 0)));
}

#[test]
fn mask_stays_after_a_clean_place_took_another_operand() {
    // what RedundantLoads does where it fuses a load with the operation after it: the operand
    // names another place, about which the old owner says nothing
    let load = owned(ins("lda", Some("z:dampf_frame+4"), true), "clean", 0);
    assert!(keeps_mask_after(load.with_operand("z:dampf_frame+8")));
}

#[test]
fn mask_stays_where_one_way_in_is_not_clean() {
    let function = |key: &str| function_from(vec![
        LItem::label(label("entry")),
        LItem::Instr(owned(ins("lda", Some("z:dampf_frame+4"), true), "clean", 0)),
        LItem::Instr(ins("bne", Some("join"), true)),
        LItem::label(label("other")),
        LItem::Instr(owned(ins("lda", Some("z:dampf_frame+6"), true), key, 0)),
        LItem::label(label("join")),
        LItem::Instr(ins("sep", Some("#$20"), true)),
        LItem::Instr(ins("lda", Some("_b"), false)),
        LItem::Instr(ins("rep", Some("#$20"), false)),
        LItem::Instr(ins("and", Some("#$00FF"), true)),
        LItem::Instr(ins("sta", Some("_v"), true)),
        LItem::Instr(ins("rtl", None, true)),
    ]);
    for (key, stays) in [("clean", false), ("dirty", true)] {
        let mut f = function(key);
        run(&mut f, &ext);
        assert_eq!(f.instrs().iter().any(|i| i.mnemonic == "and"), stays, "{key}");
    }
}

#[test]
fn compare_narrows_with_a_clean_place_only() {
    let compare_runs_in_16_bits = |key: &str| {
        let mut f = function_from(vec![
            LItem::label(label("entry")),
            LItem::Instr(ins("lda", Some("#$0001"), true)),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("lda", Some("_b"), false)),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(owned(ins("cmp", Some("z:dampf_frame+4"), true), key, 0)),
            LItem::Instr(ins("bcc", Some("less"), true)),
            LItem::label(label("more")),
            LItem::Instr(ins("rtl", None, true)),
            LItem::label(label("less")),
            LItem::Instr(ins("rtl", None, true)),
        ]);
        run(&mut f, &ext);
        f.instrs().iter().find(|i| i.mnemonic == "cmp").unwrap().m16
    };
    assert!(!compare_runs_in_16_bits("clean"));
    assert!(compare_runs_in_16_bits("dirty"));
}

#[test]
fn narrowed_index_load_keeps_its_owner() {
    // the next round asks again what X holds after it
    let i = as8(&owned(ins("ldx", Some("z:dampf_frame+4"), true), "clean", 0));
    assert_eq!(after(&i, 0, &ext), X);
}
