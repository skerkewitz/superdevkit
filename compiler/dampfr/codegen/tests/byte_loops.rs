//! ByteLoops: the `SEP` / `REP` pairs of a loop that works on bytes leave it, and the shapes where nothing may
//! change. The cases are those of `dampf.lir.ByteLoopsTest`.

mod support;

use dampfr_codegen::lir::passes::byte_loops;
use support::{code, function};

/// A copy of 100 bytes, a pair of width switches around each store.
const COPY: &str = "        ldx #$0000
        bra test
body:
        lda _src,x
        sep #$20
        sta _dst,x
        rep #$20
        inx
test:
        cpx #$0064
        bcc body
        rtl";

/// Whether ByteLoops leaves the function as it is.
fn unchanged(body: &str, result_in_a: bool) {
    let mut f = function(body);
    let before = code(&f);
    byte_loops::run(&mut f, result_in_a);
    assert_eq!(code(&f), before);
}

#[test]
fn a_byte_copy_runs_in_eight_bits() {
    let mut f = function(COPY);
    byte_loops::run(&mut f, false);
    assert_eq!(code(&f), ["ldx #$0000", "sep #$20", "bra test", "lda _src,x", "sta _dst,x", "inx", "cpx #$0064",
        "bcc body", "rep #$20", "rtl"]);
}

#[test]
fn a_fill_moves_its_switches_out_of_the_loop() {
    // a memset: nothing in 16 bits but the counter; the REP / LDX / SEP at the entry go too
    let mut f = function("        sep #$20
        stz _n
        rep #$20
        ldx #$0200
        bra test
body:
        sep #$20
        stz _oam,x
        rep #$20
        inx
test:
        cpx #$0220
        bcc body
done:
        lda _k
        sta _m
        rtl");
    byte_loops::run(&mut f, false);
    assert_eq!(code(&f), ["sep #$20", "stz _n", "ldx #$0200", "bra test", "stz _oam,x", "inx", "cpx #$0220",
        "bcc body", "rep #$20", "lda _k", "sta _m", "rtl"]);
}

#[test]
fn not_where_the_function_returns_a() {
    // the high byte of A after the loop is another in 8 bits
    unchanged(COPY, true);
}

#[test]
fn not_where_a_branch_reads_the_flags_of_a_load() {
    unchanged(&COPY.replace("        inx\n", "        inx\n        lda _src,x\n        beq done\n")
        .replace("        rtl", "done:\n        rtl"), false);
}

#[test]
fn not_where_the_high_byte_is_read() {
    // TAX copies all of A whatever the width
    unchanged(&COPY.replace("        inx\n", "        tax\n        inx\n"), false);
}

#[test]
fn not_an_addition_whose_carry_comes_from_the_loop() {
    // the carry of an 8-bit ASL is another bit than that of a 16-bit one
    unchanged(&COPY.replace("        lda _src,x\n", "        lda _src,x\n        asl a\n        adc #$0003\n"), false);
}

#[test]
fn an_addition_after_clc_gets_its_low_byte() {
    let mut f = function(&COPY.replace("        lda _src,x\n", "        lda _src,x\n        clc\n        adc #$0103\n"));
    byte_loops::run(&mut f, false);
    assert_eq!(code(&f), ["ldx #$0000", "sep #$20", "bra test", "lda _src,x", "clc", "adc #$03", "sta _dst,x", "inx",
        "cpx #$0064", "bcc body", "rep #$20", "rtl"]);
}

#[test]
fn not_a_loop_entered_in_the_middle() {
    unchanged("        lda _k
        bne body
        ldx #$0000
        bra test
body:
        sep #$20
        stz _dst,x
        rep #$20
        inx
test:
        cpx #$0064
        bcc body
        rtl", false);
}

#[test]
fn not_where_the_entry_comes_after_the_loop_in_the_text() {
    // the width follows REP / SEP in the order of the text: the body would read back as 16 bits
    unchanged("        jmp pre
body:
        sep #$20
        stz _dst,x
        rep #$20
        inx
test:
        cpx #$0064
        bcc body
        rtl
pre:
        ldx #$0000
        jmp test", false);
}
