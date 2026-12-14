//! The analysis of a function written in assembly (DAMPF_ASM): what it reads from the code (the
//! cycles, the bytes of its locals) and what it rejects, each with the line it names. The cases are
//! those of `dampf.asm.AsmFunctionTest`.

use dampfr_frontend::collections::HashSet;
use dampfr_codegen::asm::asm_function::{self, Analysis, Param, SourceError, Spec};

const HEAD: &str = r#"        .p816
        .smart  off
        .a16
        .i16
        .importzp _f__a, _f__b, _f__locals, _g__x, dampf_ptr
        .import _global
        .export _f
        .segment "C_f"
.proc _f
"#;

/// `uint16_t f(uint16_t a, uint8_t b)`, in a file that exports _f; another function's parameter _g__x.
fn spec() -> Spec {
    let param = |symbol: &str| Param { symbol: symbol.to_string(), bytes: 2 };
    Spec {
        name: "f".to_string(),
        label: "_f".to_string(),
        params: vec![param("_f__a"), param("_f__b")],
        other_frames: HashSet::from_iter(["_g__x".to_string()]),
    }
}

fn analyse_file(text: &str) -> Result<Analysis, SourceError> {
    asm_function::analyse("f.s", text, &spec(), true)
}

fn analyse(body: &str) -> Analysis {
    analyse_file(&format!("{HEAD}{body}.endproc\n")).unwrap_or_else(|e| panic!("{e}"))
}

/// The error's line (in the body: line 1 is the first line after .proc) and message.
fn fails(body: &str) -> (usize, String) {
    let e = analyse_file(&format!("{HEAD}{body}.endproc\n")).expect_err("the body has an error");
    (e.pos.line as usize - HEAD.lines().count(), e.message)
}

#[track_caller]
fn rejected(body: &str, line: usize, why: &str) {
    let (at, message) = fails(body);
    assert!(message.contains(why), "{message}");
    assert_eq!(at, line, "{message}");
}

// Master cycles from FastROM: code reads and internal operations 6; the direct page, WRAM and the
// stack 8.
/// LDA dp in 16 bits.
const LDA_DP: i64 = 2 * 6 + 2 * 8;
/// An implied instruction or a branch not taken.
const IMPLIED: i64 = 2 * 6;
/// A branch taken.
const TAKEN: i64 = 3 * 6;
/// LDX # in 16 bits.
const IMM: i64 = 3 * 6;
const RTL: i64 = 6 + 3 * 8 + 2 * 6;

#[test]
fn straight_code_has_its_cycles_from_the_table() {
    let r = analyse("        lda     z:_f__a
        clc
        adc     _global
        rtl
");
    assert_eq!(r.best, LDA_DP + IMPLIED + (3 * 6 + 2 * 8) + RTL);
    assert_eq!(r.worst, r.best);
    assert_eq!(r.locals_bytes, 0);
}

#[test]
fn a_branch_gives_a_best_and_a_worst_case() {
    let r = analyse("        lda     z:_f__a
        beq     @zero
        inc     a
@zero:  rtl
");
    assert_eq!(r.best, LDA_DP + TAKEN + RTL);
    assert_eq!(r.worst, LDA_DP + IMPLIED + IMPLIED + RTL);
}

#[test]
fn a_loop_runs_as_often_as_its_bound_says() {
    // the analysis believes the comment, also one that is too low (dampf's check against C finds it)
    for rounds in [16, 2] {
        let r = analyse(&format!("        ldx     #16
@loop:  dex
        bne     @loop                   ; dampf: at most {rounds}
        rtl
"));
        // best: the shortest way out (one round), as for C
        assert_eq!(r.best, IMM + IMPLIED + IMPLIED + RTL);
        assert_eq!(r.worst, IMM + (rounds - 1) * (IMPLIED + TAKEN) + IMPLIED + IMPLIED + RTL);
    }
}

#[test]
fn nested_loops_multiply() {
    let r = analyse("        ldy     #4
@outer: ldx     #8
@inner: dex
        bne     @inner                  ; dampf: at most 8
        dey
        bne     @outer                  ; dampf: at most 4
        rtl
");
    let inner = 7 * (IMPLIED + TAKEN) + IMPLIED + IMPLIED;
    let round = IMM + inner + IMPLIED;
    assert_eq!(r.worst, IMM + 3 * (round + TAKEN) + round + IMPLIED + RTL);
}

#[test]
fn the_locals_are_the_bytes_the_code_uses() {
    let r = analyse("        lda     z:_f__a
        sta     z:_f__locals+4
        sep     #$20
        .a8
        sta     z:_f__locals+6
        rep     #$20
        .a16
        lda     [_f__locals],y
        rtl
");
    assert_eq!(r.locals_bytes, 7);
}

#[test]
fn the_scratch_registers_and_an_eight_bit_parameter_as_a_word_are_allowed() {
    analyse("        lda     z:_f__b                 ; the byte and the undefined one after it
        and     #$00FF
        sta     z:dampf_ptr+4
        rtl
");
}

#[test]
fn a_loop_needs_a_bound_that_is_a_number_from_1() {
    let body = |comment: &str| format!("        ldx     #16\n@loop:  dex\n        bne     @loop {comment}\n        rtl\n");
    rejected(&body(""), 3, "a loop without a bound");
    rejected(&body("; dampf: at most"), 3, "; dampf: at most 16");
    rejected(&body("; dampf: at most 16x"), 3, "a loop without a bound");
    rejected(&body("; dampf: at most 0"), 3, "a loop runs at least once");
    rejected(&body("; dampf: at most 99999999999999999999"), 3, "too large");
}

#[test]
fn a_place_that_is_not_the_functions_is_an_error() {
    rejected("        lda     z:_f__a\n        sta     z:_g__x\n        rtl\n", 2, "another function's frame");
    rejected("        stz     $40\n        rtl\n", 1, "a fixed address in the frames ($0020-$1DFF)");
    rejected("        sta     f:$801E00\n        rtl\n", 1, "a fixed address in the stack ($1E00-$1FFF)");
    rejected("        lda     #0\n        sta     z:_f__b+2\n        rtl\n", 2, "beyond the 2 bytes of the parameter _f__b");
    rejected("        lda     z:_f__a-1\n        rtl\n", 1, "an address before _f__a");
    rejected("        ldx     #2\n        stz     z:_f__locals,x\n        rtl\n", 2, "indexed access to _f__locals");
    rejected("        lda     dampf_frame\n        rtl\n", 1, "reaches into the frames");
    rejected("        lda     3,s\n        rtl\n", 1, "reaches into the stack");
    // $7F is no mirror of low RAM; an I/O register is allowed
    analyse("        sta     f:$7F0040\n        sta     f:$002100\n        rtl\n");
}

#[test]
fn an_equate_is_the_place_it_names() {
    rejected("place = _f__b+1\n        lda     z:place\n        rtl\n", 2, "beyond the 2 bytes of the parameter _f__b");
    rejected("one = two\ntwo = one\n        lda     one\n        rtl\n", 3, "defined by itself");
}

#[test]
fn a_call_is_an_error() {
    rejected("        jsl     _global\n        rtl\n", 1, "calls _global: an assembly function is a leaf");
}

#[test]
fn the_cpu_state_must_be_as_at_the_entry() {
    rejected("        sep     #$20\n        .a8\n        lda     z:_f__b\n        rtl\n", 4, "8-bit accumulator");
    rejected("        pha\n        rtl\n", 2, "still on the stack");
    rejected("        pla\n        rtl\n", 1, "pulls more than the function pushed");
    rejected("        pha\n        plb\n        plb\n        rtl\n", 4, "another data bank");
    rejected("        pha\n        pld\n        rtl\n", 3, "another direct page");
    rejected("        sei\n        rtl\n", 2, "interrupt flag");
    rejected("        sed\n        rtl\n", 2, "decimal mode");
    rejected("        sep     #$20\n        .a8\n        pha\n        plp\n        rtl\n", 4, "that PHP did not push");
    // PHP ... PLP and PHB ... PLB restore what they saved
    analyse("        php
        phb
        sep     #$30
        .a8
        .i8
        lda     #$80
        pha
        plb
        plb
        plp
        .a16
        .i16
        rtl
");
}

#[test]
fn an_immediate_of_the_wrong_size_is_an_error() {
    rejected("        sep     #$20\n        lda     #1\n        rep     #$20\n        rtl\n", 2, ".a8/.a16");
}

#[test]
fn widths_that_differ_where_ways_meet_are_an_error() {
    rejected("        lda     z:_f__a\n        beq     @join\n        sep     #$20\n@join:  rep     #$20\n        rtl\n", 4,
        "different states (A 16 bit, X/Y 16 bit, 0 byte(s) pushed, and from line 12: A 8 bit, X/Y 16 bit, 0 byte(s) pushed)");
}

#[test]
fn an_unsupported_directive_is_an_error_at_its_line() {
    let (line, message) = fails("        .macro  twice\n        .endmacro\n        rtl\n");
    assert_eq!(line, 1);
    assert!(message.contains(".macro") && message.contains("no macros"), "{message}");
}

#[test]
fn a_missing_label_is_an_error() {
    let fails = |head: String| analyse_file(&format!("{head}        rtl\n.endproc\n")).unwrap_err().to_string();
    let unexported = HEAD.replace(".export _f", "");
    assert!(fails(unexported.replace(".proc _f", ".proc _other")).starts_with("f.s:1:1: error: the file does not define the label _f"));
    assert!(fails(unexported).starts_with("f.s:9:1: error: the file does not export _f"));
    assert!(fails(HEAD.replace("C_f", "CODE")).contains("_f is in the segment CODE; code goes into a segment of its own"));
}

#[test]
fn jumps_out_of_the_function_and_other_returns_are_errors() {
    rejected("        jmp     _global\n", 1, "jumps out of the function's segment C_f");
    rejected("        rts\n", 1, "RTS: dampf calls the function with JSL, so it returns with RTL");
    rejected("        jmp     (_global)\n", 1, "indirect jump");
    rejected("        lda     z:_f__a\n", 1, "without an RTL");
    rejected("        bra     @data\n@data:  .byte   1\n", 2, "the code runs into data");
    rejected("@loop:  bra     @loop                   ; dampf: at most 4\n", 1, "the function never returns");
}

#[test]
fn a_jump_into_the_middle_of_a_loop_is_an_error() {
    rejected("        bra     @in
@loop:  dex
@in:    dex
        bne     @loop                   ; dampf: at most 4
        rtl
", 1, "into the middle of the loop");
}

#[test]
fn loops_that_overlap_are_an_error() {
    rejected("@a:     dex
@b:     dey
        bne     @a                      ; dampf: at most 4
        dex
        bne     @b                      ; dampf: at most 4
        rtl
", 5, "this loop overlaps the loop of line 12");
}
