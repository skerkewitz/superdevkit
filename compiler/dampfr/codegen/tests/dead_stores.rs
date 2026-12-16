//! DeadStores on small hand-written pieces: a store only a rare way reads moves there. The cases are those of
//! `dampf.lir.DeadStoresTest`.

mod support;

use dampfr_codegen::backend::place_colouring::BitSet;
use dampfr_codegen::lir::passes::dead_stores::DeadStores;
use support::{code, function_of};

/// The function's own frame bytes: 0 to 3.
fn own() -> BitSet {
    let mut own = BitSet::new();
    own.set_range(0, 4);
    own
}

#[test]
fn a_store_only_the_rare_way_reads_moves_there() {
    let mut f = function_of(&["lda _t", "and #$000F", "sta z:dampf_frame+0", "cmp #$0004", "bcs rare",
        "common:", "lda #$0001", "sta _o", "rtl",
        "rare:", "lda z:dampf_frame+0", "sta _o", "rtl"]);
    assert_eq!(DeadStores::new(own()).sink(&mut f), 1);
    assert_eq!(code(&f), ["lda _t", "and #$000F", "cmp #$0004", "bcs rare", "lda #$0001", "sta _o", "rtl",
        "sta z:dampf_frame+0", "lda z:dampf_frame+0", "sta _o", "rtl"]);
}

#[test]
fn a_store_stays_where_a_change_of_the_register_follows_it() {
    // the AND after the store changes A: at the rare way's start A no longer holds the value
    let mut f = function_of(&["lda _t", "sta z:dampf_frame+0", "and #$000F", "cmp #$0004", "bcs rare",
        "common:", "lda #$0001", "sta _o", "rtl",
        "rare:", "lda z:dampf_frame+0", "sta _o", "rtl"]);
    assert_eq!(DeadStores::new(own()).sink(&mut f), 0);
    assert_eq!(code(&f), ["lda _t", "sta z:dampf_frame+0", "and #$000F", "cmp #$0004", "bcs rare",
        "lda #$0001", "sta _o", "rtl", "lda z:dampf_frame+0", "sta _o", "rtl"]);
}

#[test]
fn a_store_goes_through_the_long_form_of_a_branch() {
    // selection writes every branch in its long form: BCC over a JMP to the rare way
    let mut f = function_of(&["lda _t", "sta z:dampf_frame+0", "cmp #$0004", "bcc common", "jmp rare",
        "common:", "lda #$0001", "sta _o", "rtl",
        "rare:", "lda z:dampf_frame+0", "sta _o", "rtl"]);
    assert_eq!(DeadStores::new(own()).sink(&mut f), 1);
    assert_eq!(code(&f), ["lda _t", "cmp #$0004", "bcc common", "jmp rare", "lda #$0001", "sta _o", "rtl",
        "sta z:dampf_frame+0", "lda z:dampf_frame+0", "sta _o", "rtl"]);
}
