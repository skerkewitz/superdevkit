//! Peephole's comparisons with 0 on small hand-written pieces (the lists leave out the labels). The cases are those
//! of `dampf.lir.PeepholeTest`.

mod support;

use dampfr_codegen::lir::passes::peephole::Peephole;
use support::{code, function_of};

fn peephole(lines: &[&str]) -> Vec<String> {
    let mut f = function_of(lines);
    Peephole::new().run(&mut f);
    code(&f)
}

#[test]
fn an_index_load_moves_above_the_mask_and_the_compare_goes() {
    // the mask set N and Z from A, the constant into X set them again: X goes first
    assert_eq!(peephole(&["lda _t,x", "and #$00FF", "ldx #$0000", "cmp #$0000", "beq done", "inx", "done:", "rtl"]),
        ["lda _t,x", "ldx #$0000", "and #$00FF", "beq done", "inx", "rtl"]);
}

#[test]
fn index_loads_move_past_stores_of_a() {
    // the store of A stays where it is; the loads of X and Y go above the mask, in their order
    assert_eq!(peephole(&["lda _t,x", "and #$00FF", "sta z:dampf_frame+0", "ldx #$0001", "ldy z:dampf_frame+4",
        "cmp #$0000", "bne done", "inx", "done:", "rtl"]),
        ["lda _t,x", "ldx #$0001", "ldy z:dampf_frame+4", "and #$00FF", "sta z:dampf_frame+0", "bne done", "inx", "rtl"]);
    // not past a store indexed by X, nor a load past a store to its place
    assert_eq!(peephole(&["lda _t,y", "and #$00FF", "sta _u,x", "ldx #$0001", "cmp #$0000", "bne done", "inx", "done:",
        "rtl"]),
        ["lda _t,y", "and #$00FF", "sta _u,x", "ldx #$0001", "cmp #$0000", "bne done", "inx", "rtl"]);
    assert_eq!(peephole(&["lda _t", "and #$00FF", "sta z:dampf_frame+0", "ldx z:dampf_frame+1", "cmp #$0000", "bne done",
        "inx", "done:", "rtl"]),
        ["lda _t", "and #$00FF", "sta z:dampf_frame+0", "ldx z:dampf_frame+1", "cmp #$0000", "bne done", "inx", "rtl"]);
}

#[test]
fn an_index_load_stays_where_the_instruction_reads_x() {
    assert_eq!(peephole(&["lda _t,x", "ldx #$0000", "cmp #$0000", "beq done", "inx", "done:", "rtl"]),
        ["lda _t,x", "ldx #$0000", "cmp #$0000", "beq done", "inx", "rtl"]);
}

#[test]
fn the_flags_of_every_way_in_count() {
    // both ways into join leave N and Z describing A
    assert_eq!(peephole(&["lda z:dampf_frame+0", "beq join", "sta z:dampf_frame+2", "join:", "cmp #$0000", "bpl done",
        "inx", "done:", "rtl"]),
        ["lda z:dampf_frame+0", "beq join", "sta z:dampf_frame+2", "bpl done", "inx", "rtl"]);
    // one way loads X after A: the comparison stays
    assert_eq!(peephole(&["lda z:dampf_frame+0", "beq join", "ldx z:dampf_frame+2", "join:", "cmp #$0000", "bpl done",
        "inx", "done:", "rtl"]),
        ["lda z:dampf_frame+0", "beq join", "ldx z:dampf_frame+2", "cmp #$0000", "bpl done", "inx", "rtl"]);
}

#[test]
fn index_registers_too() {
    assert_eq!(peephole(&["ldx z:dampf_frame+0", "sta z:dampf_frame+2", "cpx #$0000", "beq done", "inx", "done:", "rtl"]),
        ["ldx z:dampf_frame+0", "sta z:dampf_frame+2", "beq done", "inx", "rtl"]);
    assert_eq!(peephole(&["tay", "cpy #$0000", "bne done", "inx", "done:", "rtl"]), ["tay", "bne done", "inx", "rtl"]);
    // TAY sets the flags from Y, not X
    assert_eq!(peephole(&["tay", "cpx #$0000", "bne done", "inx", "done:", "rtl"]),
        ["tay", "cpx #$0000", "bne done", "inx", "rtl"]);
}

#[test]
fn a_carry_read_afterwards_keeps_the_compare() {
    assert_eq!(peephole(&["lda z:dampf_frame+0", "cmp #$0000", "bcs done", "inx", "done:", "rtl"]),
        ["lda z:dampf_frame+0", "cmp #$0000", "bcs done", "inx", "rtl"]);
}

#[test]
fn another_width_keeps_the_compare() {
    // the flags of the 16-bit load do not describe the byte an 8-bit compare tests
    assert_eq!(peephole(&["lda z:dampf_frame+0", "sep #$20", "cmp #$00", "rep #$20", "beq done", "inx", "done:", "rtl"]),
        ["lda z:dampf_frame+0", "sep #$20", "cmp #$00", "rep #$20", "beq done", "inx", "rtl"]);
    // XBA sets them from the new low byte only
    assert_eq!(peephole(&["xba", "cmp #$0000", "beq done", "inx", "done:", "rtl"]),
        ["xba", "cmp #$0000", "beq done", "inx", "rtl"]);
}

#[test]
fn a_call_leaves_nothing_known() {
    assert_eq!(peephole(&["lda z:dampf_frame+0", "jsl _g", "cmp #$0000", "beq done", "inx", "done:", "rtl"]),
        ["lda z:dampf_frame+0", "jsl _g", "cmp #$0000", "beq done", "inx", "rtl"]);
}
