use super::*;
use crate::lir::{DirectiveKind, LDirective};

fn ins(mnemonic: &str, operand: Option<&str>, comment: Option<&str>, m16: bool) -> LInstr {
    LInstr::new(mnemonic, operand.map(Into::into), comment.map(Into::into), m16)
}

#[test]
fn rts_prints_computed_fast_rom_cycles() {
    // rts: program 1 * 6 + stack 2 * 8 + io 3 * 6 = 6 + 16 + 18 = 40 master cycles.
    let line = instr_line(&ins("rts", None, None, true));
    assert_eq!(&line[..11], "        rts");
    assert_eq!(line.chars().nth(35), Some(' '));
    assert_eq!(line.chars().nth(36), Some(';'));
    assert!(line.ends_with("   40"), "line was {line:?}");
    assert_eq!(line.chars().count(), 97);
}

#[test]
fn lda_dp_with_m16_prints_28_mc() {
    // lda z:dampf_frame+2 (M=0): program 2 * 6 + direct 2 * 8 = 12 + 16 = 28.
    let line = instr_line(&ins("lda", Some("z:dampf_frame+2"), Some("u8 x"), true));
    assert_eq!(&line[..11], "        lda");
    assert_eq!(line.chars().nth(15), Some(' '));
    assert_eq!(line.chars().nth(16), Some('z'));
    assert_eq!(&line[16..31], "z:dampf_frame+2");
    assert_eq!(&line[36..42], "; u8 x");
    assert!(line.ends_with("   28"), "line was {line:?}");
}

#[test]
fn bne_prints_not_taken_slash_taken() {
    // bne (2 cycles not-taken, 3 taken): program 2 * 6 = 12 / program 2 * 6 + io 1 * 6 = 18.
    let line = instr_line(&ins("bne", Some("L1"), None, true));
    assert!(line.ends_with("12/18"), "line was {line:?}");
}

#[test]
fn nop_prints_its_cycles_not_question_mark() {
    // nop is a known opcode: 2 cycles. 1 program byte + 1 io -> 6 + 6 = 12.
    let line = instr_line(&ins("nop", None, None, true));
    assert!(line.ends_with("   12"), "line was {line:?}");
}

#[test]
fn unknown_mnemonic_renders_as_question_mark() {
    // 'zzz' is not in the cycle table; Java prints '?'.
    let line = instr_line(&ins("zzz", None, None, true));
    assert!(line.ends_with("    ?"), "line was {line:?}");
}

#[test]
fn slow_rom_shifts_rts_cycles() {
    // rts in SlowROM: program 1 * 8 + stack 2 * 8 + io 3 * 6 = 8 + 16 + 18 = 42.
    let line = instr_line_with(&ins("rts", None, None, true), &Code::slow());
    assert!(line.ends_with("   42"), "line was {line:?}");
}

#[test]
fn directive_line_is_verbatim_text() {
    let d = LDirective {
        kind: DirectiveKind::Segment,
        label: None,
        args: vec!["\"STARTUP\"".into()],
        comment: None,
        text: "        .segment \"STARTUP\"".into(),
    };
    assert_eq!(directive_line(&d), "        .segment \"STARTUP\"");
}
