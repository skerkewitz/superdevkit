//! RedundantLoads on small hand-written pieces: the loads that move or become transfers, and where they may not.
//! The cases are those of `dampf.lir.RedundantLoadsTest`.

mod support;

use dampfr_codegen::lir::passes::redundant_loads::RedundantLoads;
use support::{code, function_of};

/// `for (i = 0; i < n; i++) t[i] = c`
const FILL: &[&str] = &["ldx #$0000", "bra test",
    "body:", "lda #$0C01", "sta _w,x", "inx",
    "test:", "cpx #$0040", "bcc body", "rtl"];

#[test]
fn a_loop_heads_load_moves_to_the_entry_where_the_back_edge_holds_it() {
    // the back edge stores the counter from A; the entry jumps in without it: the head's load goes to the entry, and
    // then is redundant in the head (and so is the body's: the comparison leaves A as it is)
    let mut f = function_of(&["stz z:dampf_frame+0", "jmp head",
        "body:", "lda z:dampf_frame+0", "clc", "adc #$0001", "sta z:dampf_frame+0",
        "head:", "lda z:dampf_frame+0", "cmp #$0010", "bcc body", "rtl"]);
    RedundantLoads::new(true).run(&mut f);
    assert_eq!(code(&f), ["stz z:dampf_frame+0", "lda z:dampf_frame+0", "jmp head",
        "clc", "adc #$0001", "sta z:dampf_frame+0",
        "cmp #$0010", "bcc body", "rtl"]);
}

#[test]
fn a_load_whose_flags_are_read_stays() {
    // the head branches on the load's own flags: moving it would need a CMP #0 in the head
    let mut f = function_of(&["stz z:dampf_frame+0", "jmp head",
        "body:", "lda z:dampf_frame+2", "sta z:dampf_frame+0",
        "head:", "lda z:dampf_frame+0", "bne body", "rtl"]);
    RedundantLoads::new(true).run(&mut f);
    assert_eq!(code(&f), ["stz z:dampf_frame+0", "jmp head", "lda z:dampf_frame+2", "sta z:dampf_frame+0",
        "lda z:dampf_frame+0", "bne body", "rtl"]);
}

#[test]
fn nothing_moves_into_the_long_form_of_a_branch() {
    // the head's load is redundant from the entry, not from the "BRA head" that BNE falls through into: putting the
    // load there would keep BranchRelax from making it one BEQ
    let mut f = function_of(&["lda z:dampf_frame+2", "sta z:dampf_frame+0",
        "head:", "lda z:dampf_frame+0", "inc a", "sta z:dampf_frame+4", "cmp #$0010", "bne done", "bra head",
        "done:", "rtl"]);
    let before = code(&f);
    RedundantLoads::new(true).run(&mut f);
    assert_eq!(code(&f), before);
    assert_eq!(before, ["lda z:dampf_frame+2", "sta z:dampf_frame+0", "lda z:dampf_frame+0", "inc a",
        "sta z:dampf_frame+4", "cmp #$0010", "bne done", "bra head", "rtl"]);
}

#[test]
fn a_constant_the_body_loads_moves_before_the_loops_test() {
    // the body's LDA #c moves to the entry; the test (CPX) leaves A alone, and the function returns nothing, so A is
    // dead after the loop
    let mut f = function_of(FILL);
    RedundantLoads::new(false).run(&mut f);
    assert_eq!(code(&f), ["ldx #$0000", "lda #$0C01", "bra test", "sta _w,x", "inx", "cpx #$0040", "bcc body", "rtl"]);
}

#[test]
fn not_where_the_function_returns_a() {
    let mut f = function_of(FILL);
    RedundantLoads::new(true).run(&mut f);
    assert_eq!(code(&f), ["ldx #$0000", "bra test", "lda #$0C01", "sta _w,x", "inx", "cpx #$0040", "bcc body", "rtl"]);
}

#[test]
fn a_load_after_the_loop_does_not_move_into_it() {
    // the entry leaves _k in A, the body does not: the load after the loop (also reached only from the test) would
    // move to the end of the body and run every round
    let mut f = function_of(&["lda _k", "ldx #$0000", "bra test",
        "body:", "txa", "sta _w,x", "inx",
        "test:", "cpx #$0007", "bcc body", "bra done",
        "done:", "lda _k", "sta _m", "rtl"]);
    let before = code(&f);
    RedundantLoads::new(false).hoist_over_test(&mut f);
    assert_eq!(code(&f), before);
}

#[test]
fn a_load_of_what_another_register_holds_is_a_transfer() {
    // X was loaded with p and A stored to q: LDA p is TXA, LDX q is TAX, LDY p is TAY (A holds p too)
    let mut f = function_of(&["ldx z:dampf_frame+0", "lda z:dampf_frame+4", "sta z:dampf_frame+2",
        "lda z:dampf_frame+0", "sta z:dampf_frame+6", "ldy z:dampf_frame+0", "lda z:dampf_frame+4",
        "ldx z:dampf_frame+4", "rtl"]);
    RedundantLoads::new(true).run(&mut f);
    assert_eq!(code(&f), ["ldx z:dampf_frame+0", "lda z:dampf_frame+4", "sta z:dampf_frame+2", "txa",
        "sta z:dampf_frame+6", "tay", "lda z:dampf_frame+4", "tax", "rtl"]);
}
