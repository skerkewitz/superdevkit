use super::*;
use crate::lir::{LBlock, LDirective, LLabel};

fn mk_fn(blocks: Vec<Vec<LItem>>) -> LFunction {
    LFunction {
        proc: LDirective::blank_line().into(),
        endproc: None,
        blocks: blocks.into_iter().map(|items| LBlock { items }).collect(),
    }
}

fn label(name: &str) -> LItem {
    LItem::label(LLabel { name: name.into(), text: format!("{name}:") })
}

fn instr(mn: &str, op: Option<&str>, m16: bool) -> LItem {
    LItem::Instr(LInstr::new(mn, op.map(Into::into), None, m16))
}

#[test]
fn after_clc_sec() {
    assert_eq!(after(&LInstr::new("clc", None, None, true), -1), 0);
    assert_eq!(after(&LInstr::new("sec", None, None, true), -1), 1);
}

#[test]
fn after_rep_sep_bit0() {
    let rep_20 = LInstr::new("rep", Some("#$20".into()), None, true);
    assert_eq!(after(&rep_20, 1), 1);
    let rep_21 = LInstr::new("rep", Some("#$21".into()), None, true);
    assert_eq!(after(&rep_21, 1), UNKNOWN);
}

#[test]
fn after_arithmetic_clobbers() {
    let adc = LInstr::new("adc", Some("#$10".into()), None, true);
    assert_eq!(after(&adc, 1), UNKNOWN);
}

#[test]
fn removes_sec_after_sec() {
    let mut f = mk_fn(vec![vec![
        label("a"),
        instr("sec", None, true),
        instr("sec", None, true),
        instr("rtl", None, true),
    ]]);
    assert_eq!(run(&mut f), 1);
}

#[test]
fn keeps_clc_before_adc_when_carry_unknown() {
    let mut f = mk_fn(vec![vec![
        label("a"),
        instr("adc", Some("#$1"), true),
        instr("clc", None, true),
        instr("adc", Some("#$1"), true),
        instr("rtl", None, true),
    ]]);
    assert_eq!(run(&mut f), 0);
}

#[test]
fn removes_clc_after_clc() {
    let mut f = mk_fn(vec![vec![
        label("a"),
        instr("clc", None, true),
        instr("clc", None, true),
        instr("rtl", None, true),
    ]]);
    assert_eq!(run(&mut f), 1);
}

#[test]
fn empty_function_returns_zero() {
    let mut f = mk_fn(vec![]);
    assert_eq!(run(&mut f), 0);
}

#[test]
fn carry_after_bcc_known_on_both_edges() {
    // body: cmp #$10 / bcc then / clc / adc #$1 / rtl (fall-through = clc path)
    // then: clc / adc #$1 / rtl
    // On the bcc-taken edge carry = 0 (BCC taken => C clear), so `clc` in `then` is redundant.
    // On the fall-through edge carry = 1 (BCC not taken => C set), so `clc` on fall-through
    // is NOT redundant (we clear carry before ADC).
    let mut f = mk_fn(vec![
        vec![
            label("b0"),
            instr("cmp", Some("#$10"), true),
            instr("bcc", Some("then"), true),
        ],
        vec![
            // fall-through: carry is set, so clc is NOT redundant
            instr("clc", None, true),
            instr("adc", Some("#$1"), true),
            instr("rtl", None, true),
        ],
        vec![
            label("then"),
            instr("clc", None, true),  // carry is clear here (BCC taken); redundant
            instr("adc", Some("#$1"), true),
            instr("rtl", None, true),
        ],
    ]);
    assert_eq!(run(&mut f), 1);
}

#[test]
fn carry_merge_is_unknown() {
    // Two reachable predecessors with different carry states merge to UNKNOWN; CLC stays.
    // b0: cmp #$1 / beq other (taken→other, fall-through→first bra)
    // fall-through block: clc / bra join (carry = 0 at end)
    // other: sec / bra join (carry = 1 at end)
    // join: clc / rtl — carry merge is unknown, clc stays.
    let mut f = mk_fn(vec![
        vec![
            label("b0"),
            instr("cmp", Some("#$1"), true),
            instr("beq", Some("other"), true),
        ],
        vec![
            instr("clc", None, true),
            instr("bra", Some("join"), true),
        ],
        vec![
            label("other"),
            instr("sec", None, true),
            instr("bra", Some("join"), true),
        ],
        vec![
            label("join"),
            instr("clc", None, true),  // merge of 0 and 1 → unknown; NOT redundant
            instr("rtl", None, true),
        ],
    ]);
    assert_eq!(run(&mut f), 0);
}
