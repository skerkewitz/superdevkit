//! Java's `PlaceCheckTest`: hand-written functions whose operands name their owners, the parameter
//! `p` and the values `v` and `w`.

use super::*;
use crate::lir::{DirectiveKind, LDirective, LLabel, LMark, MarkCopy, Mem, Width, FRAME};

fn owner(key: &str) -> Owner {
    Owner { key: key.into(), incoming: false, word: 0 }
}

/// An instruction on the word at `at`, owned by `key`.
fn on(mnemonic: &str, at: i32, key: &str) -> LItem {
    let m = Mem::new(Width::Dp, FRAME, at, Index::None, false);
    LItem::Instr(LInstr::new(mnemonic, Some(m.text().into()), None, true).with_owner(Some(owner(key))))
}

fn ins(mnemonic: &str, operand: Option<&str>) -> LItem {
    LItem::Instr(LInstr::new(mnemonic, operand.map(Into::into), None, true))
}

fn mark(to: &str, from: &str) -> LItem {
    LItem::mark(LMark { copies: vec![MarkCopy { to: owner(to), from: owner(from), bytes: 2 }] })
}

fn function(items: Vec<LItem>) -> LFunction {
    let proc = LDirective { kind: DirectiveKind::Proc, label: None, args: vec!["f".into()], comment: None, text: ".proc f".into() };
    let mut f = LFunction { proc: proc.into(), endproc: None, blocks: Vec::new() };
    f.rebuild(items.into_iter().chain([ins("rtl", None)]).collect());
    f
}

fn tracked(o: &Owner) -> bool {
    matches!(o.key.as_str(), "p" | "v" | "w")
}

fn parameter(o: &Owner) -> bool {
    o.key == "p"
}

fn checked(items: Vec<LItem>) -> Vec<String> {
    check(&function(items), &tracked, &parameter)
}

fn unwritten(items: Vec<LItem>) -> Vec<String> {
    written(&function(items), &tracked, &parameter)
}

const NONE: [&str; 0] = [];

#[test]
fn value_written_then_read_is_fine() {
    assert_eq!(checked(vec![on("lda", 0, "p"), on("sta", 2, "v"), on("ldx", 2, "v")]), NONE);
}

#[test]
fn read_of_a_place_never_written_is_found() {
    let code = || vec![on("lda", 0, "p"), on("ldx", 2, "v")];
    let errors = [
        "f: ldx z:dampf_frame+2 reads byte 0 of v where it was not written on every way",
        "f: ldx z:dampf_frame+2 reads byte 1 of v where it was not written on every way",
    ];
    assert_eq!(checked(code()), errors);
    assert_eq!(unwritten(code()), errors);
}

#[test]
fn read_written_on_one_way_only_is_found() {
    let label = LItem::label(LLabel { name: "skip".into(), text: "skip:".into() });
    let code = |before: LItem| vec![on("lda", 0, "p"), before, ins("beq", Some("skip")), on("sta", 2, "v"), label.clone(), on("ldx", 2, "v")];
    assert_eq!(checked(code(on("sta", 4, "w"))).len(), 2);
    assert_eq!(checked(code(on("sta", 2, "v"))), NONE);
}

#[test]
fn byte_written_alone_leaves_the_other_one_unwritten() {
    let LItem::Instr(narrow) = on("sta", 2, "v") else { unreachable!() };
    let narrow = narrow.with_m16(false);
    let errors = unwritten(vec![on("lda", 0, "p"), LItem::Instr(narrow), on("ldx", 2, "v")]);
    assert_eq!(errors, ["f: ldx z:dampf_frame+2 reads byte 1 of v where it was not written on every way"]);
}

#[test]
fn before_the_addresses_places_at_one_offset_are_no_overlap() {
    let code = || vec![on("lda", 0, "p"), on("sta", 2, "v"), ins("lda", Some("#$0001")), on("sta", 2, "w"), on("ldx", 2, "v"), on("ldy", 2, "w")];
    assert_eq!(unwritten(code()), NONE);
    assert_eq!(checked(code()).len(), 2);
}

#[test]
fn write_over_a_live_value_is_found() {
    assert_eq!(checked(vec![
        on("lda", 0, "p"), on("sta", 2, "v"), ins("lda", Some("#$0001")), on("sta", 2, "w"), on("lda", 2, "w"), on("ldx", 2, "v"),
    ]), [
        "f: sta z:dampf_frame+2 writes byte 0 of w over byte 0 of v, which is live",
        "f: sta z:dampf_frame+2 writes byte 1 of w over byte 1 of v, which is live",
    ]);
}

#[test]
fn write_over_a_value_live_on_the_next_round_is_found() {
    // v is read at the loop's start: the write at its end goes over it
    let label = LItem::label(LLabel { name: "loop".into(), text: "loop:".into() });
    assert_eq!(checked(vec![
        on("lda", 0, "p"), on("sta", 2, "v"), label, on("ldx", 2, "v"), ins("lda", Some("#$0001")), on("sta", 2, "w"), ins("bne", Some("loop")),
    ]).len(), 2);
}

#[test]
fn copy_between_values_that_share_a_place_is_fine() {
    // w = v in v's place: what is stored is what is there already
    assert_eq!(checked(vec![
        on("lda", 0, "p"), on("sta", 2, "v"), on("lda", 2, "v"), on("sta", 2, "w"), on("ldx", 2, "v"), on("ldy", 2, "w"),
    ]), NONE);
}

#[test]
fn value_stepped_in_place_needs_its_mark() {
    let step = |mark: Option<LItem>| {
        let mut items = vec![on("lda", 0, "p"), on("sta", 2, "v")];
        items.extend(mark);
        items.extend([on("inc", 2, "w"), on("ldx", 2, "w")]);
        checked(items)
    };
    assert_eq!(step(Some(mark("w", "v"))), NONE);
    assert_eq!(step(None)[0], "f: inc z:dampf_frame+2 reads byte 0 of w where it was not written on every way");
}

#[test]
fn memory_and_places_of_others_are_not_followed() {
    let LItem::Instr(element) = on("lda", 4, "v") else { unreachable!() };
    let element = element.with_operand("z:dampf_frame+4,x").with_owner(element.owner);
    assert_eq!(checked(vec![LItem::Instr(element), on("ldx", 6, "s0"), on("ldy", 8, "c_g_p0")]), NONE);
}

#[test]
fn pointer_read_through_needs_its_three_bytes() {
    let LItem::Instr(load) = on("lda", 2, "v") else { unreachable!() };
    let load = load.with_operand("[dampf_frame+2],y").with_owner(load.owner);
    let errors = unwritten(vec![on("lda", 0, "p"), on("sta", 2, "v"), LItem::Instr(load)]);
    assert_eq!(errors, ["f: lda [dampf_frame+2],y reads byte 2 of v where it was not written on every way"]);
}
