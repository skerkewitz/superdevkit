//! The choice of X and Y for places (B3) on hand-written LIR whose operands name their owners. The cases are those
//! of `dampf.backend.RegisterChoiceTest` but its last two, on blank lines: the first is
//! `a_store_at_a_blank_line_goes_to_that_line_only` in `register_choice/tests.rs`, and the second checks that Java
//! never has one object twice in the code, which dampfr, telling items apart by position, does not need. Java's
//! `LCopy` is dampfr's pair of copy instructions here: `lda` from the source and `sta` to the destination, both
//! marked as a copy.

use std::cell::Cell;
use std::sync::Arc;

use dampfr_codegen::backend::place_colouring::{analyse, Analysis, OwnerLookup};
use dampfr_codegen::backend::register_choice::{run, run_parts, ReturnShape};
use dampfr_codegen::lir::{DirectiveKind, LDirective, LFunction, LInstr, LItem, LLabel, LOperand, Name, Owner, FRAME};
use dampfr_frontend::collections::{HashMap, HashSet};
use dampfr_mir::pass_limit::PassLimit;

const P: &str = "p";
const V: &str = "v";
const W: &str = "w";

/// An instruction on `key`'s place, at its own predicted address (what RedundantLoads would find matters to the
/// cost).
fn on(mnemonic: &str, key: &str) -> LItem {
    let at = match key { P => 0, V => 2, _ => 4 };
    LItem::Instr(LInstr::new(mnemonic, Some(format!("z:{FRAME}+{at}").into()), None, true)
        .with_owner(Some(Owner { key: Name::new(key), incoming: false, word: 0 })))
}

/// An instruction with this operand, or none.
fn ins(mnemonic: &str, operand: &str) -> LItem {
    LItem::Instr(LInstr::new(mnemonic, (!operand.is_empty()).then(|| operand.into()), None, true))
}

fn label(name: &str) -> LItem { LItem::label(LLabel { name: name.to_string(), text: format!("{name}:") }) }

/// Java's `LCopy(to, from)`: the two instructions of a φ copy.
fn copy(to: &str, from: &str) -> [LItem; 2] {
    let half = |item: LItem| match item {
        LItem::Instr(i) => LItem::Instr(i.with_from_copy(true)),
        other => other,
    };
    [half(on("lda", from)), half(on("sta", to))]
}

fn function(items: Vec<LItem>) -> LFunction {
    let mut f = LFunction {
        proc: Arc::new(LDirective {
            kind: DirectiveKind::Proc, label: None, args: vec!["f".to_string()], comment: None,
            text: ".proc f".to_string(),
        }),
        endproc: None,
        blocks: vec![],
    };
    f.rebuild(items);
    f
}

/// The analysis the choice asks for: p fixed at 0, every place 2 bytes, p, v and w the function's own.
fn analysis(lf: &LFunction) -> Analysis {
    let keys = [P, V, W];
    let lookup = OwnerLookup {
        bytes: keys.iter().map(|&k| ((Name::new(k), false), 2)).collect(),
        fixed: keys.iter().map(|&k| ((Name::new(k), false), (k == P).then_some(0))).collect(),
        external: HashSet::default(),
    };
    analyse(lf, &|key: Name, _incoming: bool| keys.contains(&&*key), &lookup)
}

fn tracked(owner: &Owner) -> bool { [P, V, W].contains(&&*owner.key) }

/// The code, one instruction per line, frame places by owner; with `labels`, the labels too.
fn listing(f: &LFunction, labels: bool) -> Vec<String> {
    f.items().iter().filter_map(|item| match item {
        LItem::Instr(i) => Some(match (i.op(), &i.owner) {
            (None, _) => i.mnemonic.to_string(),
            (Some(LOperand::Mem(_)), Some(owner)) => format!("{} {}", i.mnemonic, owner.key),
            (Some(op), _) => format!("{} {}", i.mnemonic, op.text()),
        }),
        LItem::Label(l) if labels => Some(format!("{}:", l.name)),
        _ => None,
    }).collect()
}

/// The choice on this code with an `rtl` after it, without weights or loops.
fn chosen(items: Vec<LItem>, limit: &PassLimit) -> LFunction {
    let mut all = items;
    all.push(ins("rtl", ""));
    let mut f = function(all);
    run(&mut f, &analysis, &tracked, &HashMap::default(), &[], ReturnShape::default(), limit);
    f
}

fn choose(items: Vec<LItem>) -> Vec<String> { listing(&chosen(items, &PassLimit::none()), false) }

fn choose_with_labels(items: Vec<LItem>) -> Vec<String> { listing(&chosen(items, &PassLimit::none()), true) }

/// `lda p; inc a; sta v`: a value made from the parameter.
fn v_from_p() -> Vec<LItem> { vec![on("lda", P), ins("inc", "a"), on("sta", V)] }

/// The loop's blocks, by their labels, and their weights.
fn loops_of(f: &LFunction, weights: &[(&str, f64)]) -> (HashMap<usize, f64>, Vec<HashSet<usize>>) {
    let index = |name: &str| f.block_index(name).unwrap_or_else(|| panic!("a block {name}"));
    (weights.iter().map(|&(name, w)| (index(name), w)).collect(), vec![weights.iter().map(|&(name, _)| index(name)).collect()])
}

#[test]
fn a_value_used_as_an_index_and_loaded_lies_in_x() {
    assert_eq!(choose(vec![on("lda", P), ins("clc", ""), ins("adc", "#$0001"), on("sta", V),
        on("ldx", V), ins("lda", "_t,x"), ins("sta", "_out"), on("lda", V), ins("sta", "_out2")]),
        ["lda p", "clc", "adc #$0001", "tax", "lda _t,x", "sta _out", "txa", "sta _out2", "rtl"]);
}

#[test]
fn each_choice_is_an_application_of_the_pass_limit() {
    // dev/bisect_passes.sh can stop the choice before any group goes to a register
    let code = || vec![on("lda", P), ins("clc", ""), ins("adc", "#$0001"), on("sta", V), on("ldx", V),
        ins("lda", "_t,x"), ins("sta", "_out"), on("lda", V), ins("sta", "_out2")];
    let none = PassLimit::new(Some(0), "");
    assert_eq!(listing(&chosen(code(), &none), false),
        ["lda p", "clc", "adc #$0001", "sta v", "ldx v", "lda _t,x", "sta _out", "lda v", "sta _out2", "rtl"]);
    assert_eq!(none.applied(), 0);
    let all = PassLimit::none();
    chosen(code(), &all);
    assert_eq!(all.applied(), 1);
}

#[test]
fn an_operand_of_a_subtraction_stays_in_memory() {
    // SBC has no form with X, and the operands cannot change places
    assert_eq!(choose(vec![on("lda", P), ins("clc", ""), ins("adc", "#$0001"), on("sta", V),
        ins("lda", "_g"), ins("sec", ""), on("sbc", V), ins("sta", "_out")]),
        ["lda p", "clc", "adc #$0001", "sta v", "lda _g", "sec", "sbc v", "sta _out", "rtl"]);
}

#[test]
fn where_x_is_needed_for_another_index_y_takes_it() {
    let mut code = v_from_p();
    code.extend([ins("ldx", "#$0005"), ins("lda", "_t,x"), ins("sta", "_out"), on("lda", V), ins("sta", "_out2")]);
    assert_eq!(choose(code), ["lda p", "inc a", "tay", "ldx #$0005", "lda _t,x", "sta _out", "tya", "sta _out2", "rtl"]);
}

#[test]
fn a_value_live_over_a_call_stays_in_memory() {
    let mut code = v_from_p();
    code.extend([ins("jsl", "g"), on("lda", V), ins("sta", "_out")]);
    assert_eq!(choose(code), ["lda p", "inc a", "sta v", "jsl g", "lda v", "sta _out", "rtl"]);
}

#[test]
fn a_step_in_place_is_an_increment_of_the_register() {
    // v = p + 1 stepped again in its place (a counter), then read as an index twice
    let mut code = v_from_p();
    code.extend([on("inc", V), on("ldx", V), ins("lda", "_t,x"), ins("sta", "_out"),
        on("ldx", V), ins("lda", "_u,x"), ins("sta", "_out2")]);
    assert_eq!(choose(code), ["lda p", "inc a", "tax", "inx", "lda _t,x", "sta _out", "lda _u,x", "sta _out2", "rtl"]);
}

#[test]
fn a_copy_between_registers_is_a_transfer() {
    // w is v on one way and 0 on the other (a φ): written there while v is live, so the two do not coalesce; w goes
    // to X for the index, v to Y (its ADC takes the other operand)
    let mut code = v_from_p();
    code.extend([ins("lda", "_g"), ins("beq", "other")]);
    code.extend(copy(W, V));
    code.extend([ins("bra", "join"), label("other"), on("stz", W),
        label("join"), on("ldx", W), ins("lda", "_t,x"), ins("sta", "_out"),
        ins("lda", "_h"), ins("clc", ""), on("adc", V), ins("sta", "_out2")]);
    assert_eq!(choose(code), ["lda p", "inc a", "tay", "lda _g", "beq other", "tyx", "bra join", "ldx #$0000",
        "lda _t,x", "sta _out", "tya", "clc", "adc _h", "sta _out2", "rtl"]);
}

#[test]
fn a_value_nobody_reads_is_left_to_dead_stores() {
    assert_eq!(choose(v_from_p()), ["lda p", "inc a", "sta v", "rtl"]);
}

#[test]
fn a_load_whose_flags_a_branch_reads_is_a_transfer() {
    // the branch reads the load's Z: TXA, which sets it the same, not nothing
    assert_eq!(choose(vec![on("lda", P), ins("and", "#$00FF"), on("sta", V), ins("lda", "_g"), ins("sta", "_out0"),
        on("lda", V), ins("beq", "done"), on("lda", V), ins("sta", "_out"), label("done")]),
        ["lda p", "and #$00FF", "tax", "lda _g", "sta _out0", "txa", "beq done", "txa", "sta _out", "rtl"]);
}

#[test]
fn a_commutative_operation_takes_its_other_operand_instead() {
    // LDA q / CLC / ADC v with v in X: TXA / CLC / ADC q
    let mut code = v_from_p();
    code.extend([on("ldx", V), ins("lda", "_t,x"), ins("sta", "_out"),
        ins("lda", "_g"), ins("clc", ""), on("adc", V), ins("sta", "_out2")]);
    assert_eq!(choose(code),
        ["lda p", "inc a", "tax", "lda _t,x", "sta _out", "txa", "clc", "adc _g", "sta _out2", "rtl"]);
}

#[test]
fn a_loop_counter_steps_and_compares_in_x() {
    // v = 0; loop: t[v] = 1; v = v + 2; while v < 16 (A is not read after the loop)
    assert_eq!(choose(vec![on("stz", V), label("loop"),
        ins("lda", "#$0001"), on("ldx", V), ins("sta", "_t,x"),
        ins("clc", ""), on("lda", V), ins("adc", "#$0002"), on("sta", V),
        on("lda", V), ins("cmp", "#$0010"), ins("bcc", "loop")]),
        ["ldx #$0000", "lda #$0001", "sta _t,x", "inx", "inx", "cpx #$0010", "bcc loop", "rtl"]);
}

#[test]
fn a_call_after_the_last_use_does_not_keep_a_value_out_of_x() {
    // a call writes X and Y, but takes no arguments in them: X is free again before it
    let mut code = v_from_p();
    code.extend([on("ldx", V), ins("lda", "_t,x"), ins("sta", "_out"),
        on("ldx", V), ins("lda", "_u,x"), ins("sta", "_out2"), ins("jsl", "g")]);
    assert_eq!(choose(code),
        ["lda p", "inc a", "tax", "lda _t,x", "sta _out", "lda _u,x", "sta _out2", "jsl g", "rtl"]);
}

#[test]
fn a_step_in_x_leaves_nothing_in_a() {
    // the loop's test reloads v, which A held after STA v; as INX the step leaves A as it was, so the reload stays
    // (TXA) (a random loop program, seed 20778041)
    assert_eq!(choose(vec![on("stz", V), label("loop"),
        ins("lda", "#$7FFF"), ins("sta", "_g"),
        ins("clc", ""), on("lda", V), ins("adc", "#$0003"), on("sta", V),
        on("lda", V), ins("eor", "#$8000"), ins("cmp", "#$002A"), ins("bcc", "loop")]),
        ["ldx #$0000", "lda #$7FFF", "sta _g", "inx", "inx", "inx", "txa", "eor #$8000", "cmp #$002A", "bcc loop", "rtl"]);
}

#[test]
fn a_constant_stored_to_a_place_in_x_is_loaded_into_x() {
    // LDA #k / STA v with A not read afterwards: LDX #k
    assert_eq!(choose(vec![ins("lda", "#$0040"), on("sta", V),
        on("ldx", V), ins("lda", "_t,x"), ins("sta", "_out"), on("ldx", V), ins("lda", "_u,x"), ins("sta", "_out2")]),
        ["ldx #$0040", "lda _t,x", "sta _out", "lda _u,x", "sta _out2", "rtl"]);
}

#[test]
fn a_zero_stored_before_a_branch_keeps_the_flags_of_a() {
    // STZ v between AND (which sets Z from A) and BNE: LDX #0, then CMP #0 sets Z from A again
    assert_eq!(choose_with_labels(vec![ins("lda", "_g"), ins("and", "#$00FF"), on("stz", V), ins("bne", "skip"),
        on("inc", V), label("skip"),
        on("ldx", V), ins("lda", "_t,x"), ins("sta", "_out"), on("ldx", V), ins("lda", "_u,x"), ins("sta", "_out2")]),
        ["lda _g", "and #$00FF", "ldx #$0000", "cmp #$0000", "bne skip", "inx", "skip:", "lda _t,x", "sta _out",
            "lda _u,x", "sta _out2", "rtl"]);
}

#[test]
fn an_index_in_y_is_addressed_with_y() {
    // X holds another index while v is live: v goes to Y, and its LDX / LDA t,X is LDA t,Y
    let mut code = v_from_p();
    code.extend([ins("ldx", "#$0005"), ins("lda", "_a,x"), ins("sta", "_o"),
        on("ldx", V), ins("lda", "_t,x"), ins("sta", "_o2"), on("lda", V), ins("sta", "_o3"),
        ins("ldx", "#$0007"), ins("lda", "_c,x"), ins("sta", "_o4")]);
    assert_eq!(choose(code), ["lda p", "inc a", "tay", "ldx #$0005", "lda _a,x", "sta _o", "lda _t,y", "sta _o2", "tya",
        "sta _o3", "ldx #$0007", "lda _c,x", "sta _o4", "rtl"]);
}

#[test]
fn a_place_goes_to_x_for_a_loop_only() {
    // v is an operand of SBC before and after the loop, so it lives in memory there; in the loop it is X: loaded
    // before, stored after (the loop changes it)
    let mut code = v_from_p();
    code.extend([ins("lda", "_g"), ins("sec", ""), on("sbc", V), ins("sta", "_o1"),
        label("loop"),
        on("ldx", V), ins("lda", "_t,x"), ins("sta", "_o2"),
        on("inc", V), on("lda", V), ins("cmp", "#$0010"), ins("bcc", "loop"),
        ins("lda", "_h"), ins("sec", ""), on("sbc", V), ins("sta", "_o3"),
        ins("rtl", "")]);
    let mut f = function(code);
    let (weights, loops) = loops_of(&f, &[("loop", 8.0)]);
    run(&mut f, &analysis, &tracked, &weights, &loops, ReturnShape::default(), &PassLimit::none());
    assert_eq!(listing(&f, false), ["lda p", "inc a", "sta v", "lda _g", "sec", "sbc v", "sta _o1", "ldx v",
        "lda _t,x", "sta _o2", "inx", "cpx #$0010", "bcc loop",
        "stx v", "lda _h", "sec", "sbc v", "sta _o3", "rtl"]);
}

#[test]
fn a_place_goes_to_x_for_the_common_part_of_a_loop() {
    // the loop's rare way needs X for another index and a call: v stays in X on the common way, is stored where the
    // rare way starts and loaded where it ends
    let mut code = v_from_p();
    code.extend([ins("lda", "_g"), ins("sec", ""), on("sbc", V), ins("sta", "_o1"),
        label("loop"),
        on("ldx", V), ins("lda", "_t,x"), ins("beq", "step"),
        label("rare"),
        ins("ldx", "#$0005"), ins("lda", "_a,x"), ins("sta", "_o"), ins("jsl", "g"),
        label("step"),
        on("inc", V), on("lda", V), ins("cmp", "#$0010"), ins("bcc", "loop"),
        ins("lda", "_h"), ins("sec", ""), on("sbc", V), ins("sta", "_o3"),
        ins("rtl", "")]);
    let mut f = function(code);
    let parts = [("loop", 8.0), ("rare", 1.0), ("step", 8.0)];
    let (weights, loops) = loops_of(&f, &parts);
    run(&mut f, &analysis, &tracked, &weights, &loops, ReturnShape::default(), &PassLimit::none());
    // (the first phase may cut the code into new blocks)
    let (weights, loops) = loops_of(&f, &parts);
    let asked = Cell::new(0);
    let worst = |_: &LFunction| {
        asked.set(asked.get() + 1);
        0
    };
    run_parts(&mut f, &analysis, &tracked, &weights, Some(&worst), &loops, ReturnShape::default(), &PassLimit::none());
    assert_eq!(asked.get(), 2, "the worst case is found before and after the one part that is tried");
    assert_eq!(listing(&f, false), ["lda p", "inc a", "sta v", "lda _g", "sec", "sbc v", "sta _o1", "ldx v",
        "lda _t,x", "beq step",
        "stx v", "ldx #$0005", "lda _a,x", "sta _o", "jsl g", "ldx v",
        "inx", "cpx #$0010", "bcc loop",
        "stx v", "lda _h", "sec", "sbc v", "sta _o3", "rtl"]);
}

#[test]
fn the_loops_are_known_after_an_earlier_choice() {
    // w goes to X first, which cuts the code into new blocks; v, in Y for the loop only (the loop needs X for another
    // index), must still find the loop among them
    let mut f = function(vec![on("lda", P), ins("inc", "a"), on("sta", W),
        on("ldx", W), ins("lda", "_s,x"), ins("sta", "_o0"),
        on("lda", P), ins("inc", "a"), on("sta", V),
        ins("lda", "_g"), ins("sec", ""), on("sbc", V), ins("sta", "_o1"),
        label("loop"),
        ins("ldx", "#$0005"), ins("lda", "_a,x"), ins("sta", "_o"),
        on("ldx", V), ins("lda", "_t,x"), ins("sta", "_o2"),
        on("inc", V), on("lda", V), ins("cmp", "#$0010"), ins("bcc", "loop"),
        ins("lda", "_h"), ins("sec", ""), on("sbc", V), ins("sta", "_o3"),
        ins("rtl", "")]);
    let (weights, loops) = loops_of(&f, &[("loop", 8.0)]);
    run(&mut f, &analysis, &tracked, &weights, &loops, ReturnShape::default(), &PassLimit::none());
    assert_eq!(listing(&f, false), ["lda p", "inc a", "tax", "lda _s,x", "sta _o0", "lda p", "inc a", "sta v",
        "lda _g", "sec", "sbc v", "sta _o1", "ldy v",
        "ldx #$0005", "lda _a,x", "sta _o", "lda _t,y", "sta _o2", "iny", "cpy #$0010", "bcc loop",
        "sty v", "lda _h", "sec", "sbc v", "sta _o3", "rtl"]);
}

#[test]
fn a_load_left_out_never_relies_on_a_store_the_load_form_takes() {
    // v = g1, w = g6, both indexes later (registers); the reload of v before EOR must stay (A held v after STA v only
    // while LDA _g1 / STA v was not LDY _g1; a random loop program, seed 27879, compared the wrong value)
    let out = choose(vec![ins("lda", "_g1"), on("sta", V), ins("lda", "_g6"), on("sta", W),
        on("lda", V), ins("eor", "#$8000"), ins("sta", "_r"),
        on("ldx", W), ins("lda", "_t,x"), ins("sta", "_o"),
        on("ldx", V), ins("lda", "_u,x"), ins("sta", "_o2")]);
    let eor = out.iter().position(|l| l == "eor #$8000").expect("the EOR");
    assert!(["tya", "txa", "lda v", "lda _g1"].contains(&out[eor - 1].as_str()), "{out:?}");
}

#[test]
fn an_index_stays_in_x_where_the_commutative_form_needs_it() {
    // v in Y (X is taken while v is live); LDA t,X / CLC / ADC v becomes TYA / CLC / ADC t,X, which needs X = v: the
    // LDX before stays (as TYX), the access is not made Y-indexed (a random loop program, seed 29577)
    let mut code = v_from_p();
    code.extend([ins("ldx", "#$0005"), ins("lda", "_a,x"), ins("sta", "_o"),
        on("ldx", V), ins("lda", "_t,x"), ins("clc", ""), on("adc", V), ins("sta", "_t,x"),
        ins("ldx", "#$0007"), ins("lda", "_c,x"), ins("sta", "_o4")]);
    let out = choose(code);
    if let Some(adc) = out.iter().position(|l| l == "adc _t,x") {
        assert!(out[..adc].iter().any(|l| l == "tyx" || l == "ldx v"), "{out:?}");
    }
}

#[test]
fn a_counter_going_down_steps_with_dex_and_tests_the_flags_of_it() {
    // v = 126; loop: t[v] = 1; v = v - 2 (ADC #$FFFE, as MIR writes it); while v >= 0: the step is DEX DEX, and the
    // test needs no TXA (N describes X on both ways in)
    assert_eq!(choose_with_labels(vec![ins("lda", "#$007E"), on("sta", V), ins("bra", "test"),
        label("body"),
        ins("lda", "#$0001"), on("ldx", V), ins("sta", "_t,x"),
        ins("clc", ""), on("lda", V), ins("adc", "#$FFFE"), on("sta", V),
        label("test"),
        on("lda", V), ins("bpl", "body")]),
        ["ldx #$007E", "bra test", "body:", "lda #$0001", "sta _t,x", "dex", "dex", "test:", "bpl body", "rtl"]);
}

#[test]
fn a_transfer_for_the_flags_stays_after_a_phi_copy() {
    // LDY sets N and Z from Y, but the φ copy between (LDA / STA) sets them from A: the TYA before BEQ stays (a random
    // loop program, seed 32199)
    let mut code = vec![ins("lda", "_g"), on("sta", V)];
    code.extend(copy(W, P));
    code.extend([on("lda", V), ins("beq", "done"), on("lda", W), ins("sta", "_o"),
        label("done"),
        on("ldy", V), ins("lda", "_t,y"), ins("sta", "_o2")]);
    let out = choose_with_labels(code);
    let beq = out.iter().position(|l| l == "beq done").expect("the BEQ");
    assert!(beq > 0 && !out[beq - 1].starts_with("sta"), "{out:?}");
}
