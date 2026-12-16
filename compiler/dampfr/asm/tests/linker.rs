//! The linker's RAM: the variables of bank $7E and of bank $7F (ADR-6FVM9QWS). The cases are those of
//! `dampf.asm.LinkerTest`.

use dampfr_asm::asm::assembler::assemble;
use dampfr_asm::asm::linker::{link, Image};

const HEAD: &str = r#"        .p816
        .smart  off
        .a16
        .i16
"#;

fn link_one(source: &str) -> Result<Image, String> {
    link(vec![assemble("m.s", &format!("{HEAD}{source}"), &[]).unwrap()], &[vec![]])
}

fn global(image: &Image, name: &str) -> Option<i64> {
    image.globals.iter().find(|(n, _)| n == name).map(|&(_, v)| v)
}

#[test]
fn variables_in_bank_7f_have_their_bank_and_their_initial_values_a_load_address() {
    let image = link_one(r#"        .segment "BSS"
_near:  .res    4
        .segment "BSS7F"
_far:   .res    100
        .segment "DATA7F"
_set:   .byte   1, 2, 3
        .segment "STARTUP"
        lda     f:_far+2
        sta     _near
        rtl
"#).unwrap();
    let symbols = &image.locals[0];
    assert_eq!(symbols.get("_near"), Some(&0x2000)); // bank $7E: without the bank
    assert_eq!(symbols.get("_far"), Some(&0x7F0000));
    assert_eq!(symbols.get("_set"), Some(&0x7F0064));
    assert_eq!(global(&image, "__BSS7F_SIZE__"), Some(100));
    assert_eq!(global(&image, "__DATA7F_SIZE__"), Some(3));
    assert_eq!(global(&image, "__DATA7F_RUN__"), Some(0x7F0064));
}

#[test]
fn a_sixteen_bit_address_of_a_variable_in_bank_7f_is_refused() {
    let Err(e) = link_one(r#"        .segment "BSS7F"
_far:   .res    2
        .segment "STARTUP"
        lda     a:_far
        rtl
"#) else { panic!("linked") };
    assert!(e.contains("$7f0000 is in bank $7F, which a 16-bit address does not reach"), "{e}");
}

#[test]
fn more_variables_than_a_bank_holds_are_refused() {
    let Err(e) = link_one(r#"        .segment "BSS"
_a:     .res    30000
_b:     .res    30000
"#) else { panic!("linked") };
    assert_eq!(e, "the variables in bank $7E take 60,000 bytes, more than its 57,343");
}
