//! What the registers hold after an instruction. The cases are those of `dampf.lir.RegContentsTest`.

use dampfr_asm::lir::reg_contents::{after, Held, State};
use dampfr_asm::lir::{Index, LInstr, LOperand, Mem, Width};

fn run(s: &State, mnemonic: &str, operand: Option<&str>) -> State {
    after(&LInstr::new(mnemonic, operand.map(Into::into), None, true), s)
}

fn frame(offset: i32) -> LOperand { LOperand::Mem(Mem::new(Width::Dp, "dampf_frame", offset, Index::None, false)) }

/// Whether `held` is exactly the frame places at these offsets.
fn holds(held: &Held, offsets: &[i32]) -> bool {
    held.len() == offsets.len() && offsets.iter().all(|&n| held.contains(&frame(n)))
}

/// X loaded from frame place 0, Y from 2.
fn x_and_y() -> State {
    run(&run(&State::none(), "ldx", Some("z:dampf_frame+0")), "ldy", Some("z:dampf_frame+2"))
}

#[test]
fn transfers_between_x_and_y_copy_what_they_hold() {
    let s = x_and_y();
    assert!(holds(&s.x, &[0]), "{s:?}");
    assert!(holds(&s.y, &[2]), "{s:?}");
    let txy = run(&s, "txy", None);
    assert!(holds(&txy.x, &[0]), "{txy:?}");
    assert!(holds(&txy.y, &[0]), "{txy:?}"); // Y holds X's now, not what it was loaded with
    let tyx = run(&s, "tyx", None);
    assert!(holds(&tyx.x, &[2]), "{tyx:?}");
    assert!(holds(&tyx.y, &[2]), "{tyx:?}");
}

#[test]
fn a_transfer_from_a_leaves_a() {
    let s = run(&State::none(), "lda", Some("z:dampf_frame+0"));
    assert!(holds(&run(&s, "tax", None).a, &[0]));
    assert!(holds(&run(&s, "tay", None).a, &[0]));
}

#[test]
fn a_call_leaves_nothing_known() {
    let jsr = run(&x_and_y(), "jsr", Some("f"));
    assert!(jsr.x.is_empty());
    assert!(jsr.y.is_empty());
}

#[test]
fn transfers_and_stores_of_x_and_y_are_followed() {
    let s = run(&State::none(), "lda", Some("z:dampf_frame+0"));
    assert!(holds(&run(&s, "tax", None).x, &[0]));
    let stx = run(&run(&State::none(), "ldx", Some("z:dampf_frame+0")), "stx", Some("z:dampf_frame+2"));
    assert!(holds(&stx.x, &[0, 2]), "{stx:?}");
    assert!(holds(&run(&stx, "txa", None).a, &[0, 2]));
    // a byte written next to a place it holds: X no longer equals that place
    let inc = run(&stx, "inc", Some("z:dampf_frame+3"));
    assert!(holds(&inc.x, &[0]), "{inc:?}");
}
