//! A negative byte constant is loaded with a high byte of 0. A callee takes the high byte of a
//! byte parameter to be 0, so `#$FFFF` for an int8_t -1 gives it a wrong value.

use std::sync::Arc;

fn lir(src: &str) -> String {
    let toks = dampfr_frontend::lex::lex(src, Arc::new("t.c".to_string())).expect("lex");
    let mut prog = dampfr_frontend::parse::parse(toks).expect("parse");
    dampfr_frontend::check::check(&mut prog).expect("check");
    let speeds = dampfr_codegen::target::master_cycles::Code::fast();
    dampfr_codegen::codegen::emit_module_lir_text(&dampfr_mir::lower::lower(&prog), &speeds, &Default::default(), &Default::default()).expect("code")
}

#[test]
fn a_negative_byte_argument_has_a_clean_high_byte() {
    let text = lir("
        typedef signed char int8_t; typedef unsigned char uint8_t; typedef unsigned short uint16_t;
        uint16_t r;
        uint16_t low(int8_t x) { return (uint8_t)x; }
        void test_main(void) { r = low(-1); r = low(-128); }");
    assert!(text.contains("#$00FF") && text.contains("#$0080"), "{text}");
    assert!(!text.contains("#$FFFF") && !text.contains("#$FF80"), "{text}");
}

#[test]
fn an_argument_before_the_body_is_extended() {
    // The high word of `wide(a)` is the sign of a, not 0; 300 for a uint8_t is 44.
    let text = lir("
        typedef unsigned char uint8_t; typedef short int16_t; typedef int int32_t;
        int32_t r; int16_t a; uint8_t b;
        int32_t wide(int32_t x);
        uint8_t next(uint8_t x);
        void test_main(void) { r = wide(a); b = next(300); }
        int32_t wide(int32_t x) { return x; }
        uint8_t next(uint8_t x) { return x; }");
    assert!(text.contains("#$002C") && !text.contains("#$012C"), "{text}");
    assert!(text.contains("dex"), "no sign word is made: {text}");
}
