use super::*;
use crate::lir::{Imm, Index, Mem, Width};

fn frame(n: i32) -> LOperand {
    LOperand::Mem(Mem::new(Width::Dp, "dampf_frame", n, Index::None, false))
}
fn imm(expr: &str) -> LOperand { LOperand::Imm(Imm::new(expr)) }

fn ins(m: &str, op: Option<&str>) -> LInstr {
    LInstr::new(m.to_string(), op.map(Into::into), None, true)
}

#[test]
fn lda_sta_tracks_frame_place() {
    let f = frame(0);
    let s = after(&ins("lda", Some("z:dampf_frame+0")), &State::none());
    assert!(s.a.contains(&f));
    let s2 = after(&ins("sta", Some("z:dampf_frame+2")), &s);
    // A still holds +0 (we stored +2, which is not adjacent by one byte to +0 only if we look
    // at direct frame place: frame_offset returns 0 for +0 and 2 for +2, |2-0|=2 > 1 → keep)
    assert!(s2.a.contains(&f));
}

#[test]
fn sta_to_adjacent_place_forgets_a() {
    let f = frame(0);
    let s = after(&ins("lda", Some("z:dampf_frame+0")), &State::none());
    assert!(s.a.contains(&f));
    let s2 = after(&ins("sta", Some("z:dampf_frame+1")), &s);
    assert!(!s2.a.contains(&f));  // adjacent byte: shares high byte of the 16-bit word
}

#[test]
fn lda_imm_tracks() {
    let s = after(&ins("lda", Some("#$0010")), &State::none());
    assert!(s.a.contains(&imm("$0010")));
}

#[test]
fn tax_copies_a_to_x_at_16_bit() {
    let s = after(&ins("lda", Some("z:dampf_frame+0")), &State::none());
    let s2 = after(&ins("tax", None), &s);
    assert!(s2.x.contains(&frame(0)));
}

#[test]
fn jsl_clears_all() {
    let s = after(&ins("lda", Some("z:dampf_frame+0")), &State::none());
    let s2 = after(&ins("jsl", Some("dampf_mul16")), &s);
    assert!(s2.a.is_empty() && s2.x.is_empty() && s2.y.is_empty());
}

#[test]
fn sep_width_switch_wipes_a() {
    let s = after(&ins("lda", Some("z:dampf_frame+0")), &State::none());
    let s2 = after(&ins("sep", Some("#$20")), &s);
    assert!(s2.a.is_empty());
}
