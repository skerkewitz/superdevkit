//! What A, X and Y hold for sure after each block, as a dataflow over an [`LFunction`]. Port
//! of `dampf.lir.RegContents` (ADR-6F8NBFAQ).
//!
//! Only places of the frame and immediates are followed; X and Y only at 16 bits. Where ways
//! meet, what all of them bring holds.

use dampfr_frontend::collections::HashMap;
use std::collections::VecDeque;

use crate::lir::{LFunction, LInstr, LOperand};

/// The operands a register is known to equal, each once. They are few: a list is quicker than a set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Held(Vec<LOperand>);

impl Held {
    pub fn contains(&self, op: &LOperand) -> bool { self.0.contains(op) }
    pub fn is_empty(&self) -> bool { self.0.is_empty() }
    pub fn len(&self) -> usize { self.0.len() }
    fn clear(&mut self) { self.0.clear() }

    fn add(&mut self, op: &LOperand) {
        if !self.contains(op) { self.0.push(op.clone()); }
    }

    /// Only `op`, if it is one a register can be said to hold.
    fn load(&mut self, op: Option<&LOperand>) {
        self.clear();
        self.0.extend(op.filter(|_| trackable(op)).cloned());
    }
}

/// What A, X and Y are known to equal: for each, the operands that match for sure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub a: Held,
    pub x: Held,
    pub y: Held,
}

impl State {
    pub fn none() -> Self { Self { a: Held::default(), x: Held::default(), y: Held::default() } }

    /// Keeps what is known in `other` too; returns whether something went.
    fn meet(&mut self, other: &Self) -> bool {
        let size = |s: &Self| s.a.0.len() + s.x.0.len() + s.y.0.len();
        let before = size(self);
        self.a.0.retain(|o| other.a.contains(o));
        self.x.0.retain(|o| other.x.contains(o));
        self.y.0.retain(|o| other.y.contains(o));
        size(self) != before
    }
}

/// Entry state (what A/X/Y hold at the start) of each reachable block — matches the
/// `entries(f)` map Java's `RegContents` builds.
///
/// The successor map from [`LFunction::successors`] is used to walk the CFG.
pub fn entries(f: &LFunction) -> HashMap<usize, State> {
    entries_without(f, |_| false)
}

/// The same for the code without the instructions `skip` says.
pub fn entries_without(f: &LFunction, skip: impl Fn(&LInstr) -> bool) -> HashMap<usize, State> {
    let mut in_: HashMap<usize, State> = HashMap::default();
    if f.blocks.is_empty() {
        return in_;
    }
    let succ = f.successors();
    let mut work: VecDeque<usize> = VecDeque::new();
    in_.insert(0, State::none());
    work.push_back(0);
    while let Some(k) = work.pop_front() {
        let mut s = in_[&k].clone();
        for i in f.blocks[k].code().filter(|i| !skip(i)) {
            step(i, &mut s);
        }
        for &t in &succ[k] {
            let changed = match in_.get_mut(&t) {
                Some(was) => was.meet(&s),
                None => { in_.insert(t, s.clone()); true }
            };
            if changed && !work.contains(&t) {
                work.push_back(t);
            }
        }
    }
    in_
}

/// What A, X and Y hold after instruction `i`, from what held before it.
///
/// The logic mirrors `dampf.lir.RegContents.after` line by line: a write to a frame place
/// forgets every operand that shares a byte with it; a call / move clears everything; a load or
/// a store of a trackable operand adds it; an index transfer (tax/tay/txy/tyx) copies A/X/Y's
/// set; a width switch to 8-bit index regs wipes X and Y; SEP #$20 wipes A (register width
/// change, see the Java comment).
pub fn after(i: &LInstr, s: &State) -> State {
    let mut s = s.clone();
    step(i, &mut s);
    s
}

/// [`after`] in place.
pub fn step(i: &LInstr, s: &mut State) {
    let m = i.mnemonic.as_str();
    let op = i.op();
    let m8 = !i.m16;
    let x8 = !i.x16;
    let State { a, x, y } = s;

    let writes_memory = matches!(m, "sta" | "stx" | "sty" | "stz" | "inc" | "dec" | "asl" | "lsr" | "rol" | "ror" | "tsb" | "trb")
        && op.is_some_and(|o| !matches!(o, LOperand::Acc(_)));
    if writes_memory {
        if let Some(o) = op {
            forget_place(a, o);
            forget_place(x, o);
            forget_place(y, o);
        }
    }

    match m {
        "ldx" => x.load(op), // (with 8 bits: cleared below)
        "ldy" => y.load(op),
        "stx" => if !x8 && !writes_any_place(op) && trackable(op) {
            if let Some(o) = op { x.add(o); }
        },
        "sty" => if !x8 && !writes_any_place(op) && trackable(op) {
            if let Some(o) = op { y.add(o); }
        },
        "tax" => if m8 { x.clear() } else { x.clone_from(a) },
        "tay" => if m8 { y.clear() } else { y.clone_from(a) },
        "txy" => y.clone_from(x),
        "tyx" => x.clone_from(y),
        "inx" | "dex" | "tsx" | "plx" => x.clear(),
        "iny" | "dey" | "ply" => y.clear(),
        "mvn" | "mvp" | "jsl" | "jsr" => { a.clear(); x.clear(); y.clear(); }
        _ => {}
    }

    if x8 {
        x.clear();
        y.clear();
    }

    match m {
        "sep" => if is_register_bits(op) { a.clear(); },
        "rep" => {}
        "lda" => {
            a.load(op.filter(|_| !m8));
        }
        "sta" => {
            if writes_any_place(op) {
                a.clear();
            } else if !m8 && trackable(op) {
                if let Some(o) = op { a.add(o); }
            }
        }
        "txa" => if m8 { a.clear() } else { a.clone_from(x) },
        "tya" => if m8 { a.clear() } else { a.clone_from(y) },
        "stx" | "sty" | "stz" | "cmp" | "cpx" | "cpy" | "ldx" | "ldy" | "inx" | "dex" | "iny" | "dey"
        | "tax" | "tay" | "txy" | "tyx" | "phx" | "phy" | "pha" | "php"
        | "bcc" | "bcs" | "beq" | "bne" | "bmi" | "bpl" | "bvc" | "bvs" | "bra" | "jmp" | "clc" | "sec" => {}
        "asl" | "lsr" | "rol" | "ror" | "inc" | "dec" => {
            if op.is_none() || matches!(op, Some(LOperand::Acc(_))) {
                a.clear();
            }
        }
        _ => { a.clear(); }
    }
}

/// `#$20` — the accumulator's width bit of SEP/REP.
fn is_register_bits(op: Option<&LOperand>) -> bool {
    matches!(op, Some(LOperand::Imm(k)) if k.expr == "$20")
}

/// An operand a register can be said to hold: an immediate, or a direct (non-indexed, non-indirect)
/// frame place.
fn trackable(op: Option<&LOperand>) -> bool {
    match op {
        Some(LOperand::Imm(_)) => true,
        Some(LOperand::Mem(m)) => m.frame() && m.index == crate::lir::Index::None && !m.indirect,
        _ => false,
    }
}

/// A store through an index or a pointer: it may write any frame place.
fn writes_any_place(op: Option<&LOperand>) -> bool {
    matches!(op,
        Some(LOperand::Mem(m)) if m.indirect || (m.frame() && m.index != crate::lir::Index::None))
}

/// A write to a place: forget every operand that shares a byte with it.
fn forget_place(set: &mut Held, op: &LOperand) {
    if writes_any_place(Some(op)) {
        set.0.retain(|h| matches!(h, LOperand::Imm(_)));
        return;
    }
    let at = frame_offset(Some(op));
    set.0.retain(|h| {
        if h == op { return false; }
        if at < 0 { return true; }
        let ho = frame_offset(Some(h));
        if ho < 0 { return true; }
        (ho - at).abs() > 1
    });
}

/// Offset of a direct frame place, or -1.
pub fn frame_offset(op: Option<&LOperand>) -> i32 {
    match op {
        Some(LOperand::Mem(m)) => m.frame_offset(),
        _ => -1,
    }
}

#[cfg(test)]
mod tests {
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
}
