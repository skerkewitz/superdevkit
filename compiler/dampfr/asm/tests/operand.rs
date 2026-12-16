//! Every operand form dampf writes reads as a typed operand and prints back the same (ADR-6F8NBFAQ). The cases are
//! those of `dampf.lir.LOperandTest`.

use dampfr_asm::lir::{LOperand, Mem};

fn p(mnemonic: &str, text: &str) -> LOperand { LOperand::parse(mnemonic, text) }

fn mem(text: &str) -> Mem { p("lda", text).as_mem().cloned().unwrap() }

#[test]
fn every_form_dampf_writes_is_typed() {
    for (mnemonic, text) in [
        ("lda", "z:dampf_frame+0"), ("sta", "a:dampf_frame+270"), ("lda", "z:dampf_frame+0,x"), ("lda", "#$0001"),
        ("lda", "_sum"), ("lda", "_keep+2"), ("lda", "_arr,x"), ("lda", "_oam+2,x"), ("lda", "_xs,y"),
        ("lda", "_cats+2,y"), ("sta", "f:$002105"), ("lda", "f:_SIN,x"), ("lda", "f:_CAVE_DEFS+11,x"),
        ("lda", "f:$00210B,x"), ("lda", "f:_version+2"), ("lda", "f:_version"), ("lda", "z:R0"), ("lda", "z:R14"),
        ("lda", "[dampf_frame+0],y"), ("lda", "[dampf_ptr],y"), ("lda", "[dampf_ptr+4],y"), ("lda", "z:dampf_ptr"),
        ("lda", "z:dampf_ptr+2"), ("lda", "#.loword(_arr)"), ("lda", "#^_rom"), ("lda", "#.loword(dampf_frame+0)"),
        ("asl", "a"), ("bra", "b1_for"), ("jsl", "dampf_mul16"), ("bcc", "@L52"),
    ] {
        let op = p(mnemonic, text);
        assert_eq!(op.text(), text);
        assert!(!matches!(op, LOperand::Raw(_)), "{text} is {op:?}");
    }
    // the one form that stays text: two offsets
    assert!(matches!(p("lda", "z:dampf_ptr+4+2"), LOperand::Raw(_)));
}

#[test]
fn a_frame_place_says_where_it_is() {
    assert_eq!(mem("z:dampf_frame+6").frame_offset(), 6);
    assert_eq!(mem("a:dampf_frame+270").frame_offset(), 270);
    assert_eq!(mem("z:dampf_frame+0,x").frame_offset(), -1); // indexed
    assert_eq!(mem("[dampf_frame+0],y").frame_offset(), -1); // a pointer there
    assert!(mem("[dampf_frame+0],y").frame());
    assert_eq!(mem("_sum").frame_offset(), -1);
    assert_eq!(p("and", "#$00FF").as_imm().unwrap().value(), Some(0x00FF));
    assert_eq!(p("lda", "#^_rom").as_imm().unwrap().value(), None);
}
