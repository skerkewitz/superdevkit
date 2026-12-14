//! Rust port of `dampf.lir.BlockMoves`: how many bytes the block moves of a function copy. MVN and
//! MVP move A + 1 bytes (A as 16 bits, whatever its width) and cost their cycles once per byte, so
//! the timing needs A there. A data flow analysis over the blocks follows the constants in A, X and
//! Y, A as two bytes: the passes may load only its low byte where its high byte is zero already, or
//! take a constant from X or Y. Where ways meet, what all of them bring holds.

use dampfr_frontend::collections::HashMap;
use std::collections::VecDeque;

use super::{LFunction, LInstr, LItem, LOperand};

/// The low and the high byte of A, and X and Y: a constant, or `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct State {
    lo: Option<u8>,
    hi: Option<u8>,
    x: Option<u16>,
    y: Option<u16>,
}

impl State {
    fn meet(self, o: State) -> State {
        fn both<T: PartialEq>(p: Option<T>, q: Option<T>) -> Option<T> {
            if p == q { p } else { None }
        }
        State { lo: both(self.lo, o.lo), hi: both(self.hi, o.hi), x: both(self.x, o.x), y: both(self.y, o.y) }
    }

    fn a(&self) -> Option<u16> {
        Some(u16::from_le_bytes([self.lo?, self.hi?]))
    }

    /// A of 16 bits, or only its low byte.
    fn with_a(self, value: Option<u16>, m16: bool) -> State {
        let lo = value.map(|v| v.to_le_bytes()[0]);
        let hi = value.map(|v| v.to_le_bytes()[1]);
        State { lo, hi: if m16 { hi } else { self.hi }, ..self }
    }
}

pub fn is_move(i: &LInstr) -> bool {
    matches!(i.mnemonic.as_str(), "mvn" | "mvp")
}

/// The bytes every block move of `f` copies, by the block's and the item's index in it; a move
/// whose length is not known is missing.
pub fn bytes(f: &LFunction) -> HashMap<(usize, usize), i64> {
    let mut out = HashMap::default();
    let has_move = f.blocks.iter().flat_map(|b| &b.items).any(|it| matches!(it, LItem::Instr(i) if is_move(i)));
    if !has_move {
        return out;
    }
    let successors = f.successors();
    let mut entry: Vec<Option<State>> = vec![None; f.blocks.len()];
    entry[0] = Some(State::default());
    let mut work = VecDeque::from([0usize]);
    while let Some(b) = work.pop_front() {
        let mut s = entry[b].expect("a block in the work list was reached");
        for it in &f.blocks[b].items {
            if let LItem::Instr(i) = it {
                s = after(i, s);
            }
        }
        for &t in &successors[b] {
            let now = entry[t].map_or(s, |was| was.meet(s));
            if entry[t] != Some(now) {
                entry[t] = Some(now);
                if !work.contains(&t) {
                    work.push_back(t);
                }
            }
        }
    }
    for (b, start) in entry.iter().enumerate() {
        let Some(mut s) = *start else { continue };
        for (k, it) in f.blocks[b].items.iter().enumerate() {
            let LItem::Instr(i) = it else { continue };
            if is_move(i) {
                if let Some(a) = s.a() {
                    out.insert((b, k), i64::from(a) + 1);
                }
            }
            s = after(i, s);
        }
    }
    out
}

fn after(i: &LInstr, s: State) -> State {
    if !i.x16 {
        return State::default(); // (never in dampf's code)
    }
    let m16 = i.m16;
    match i.mnemonic.as_str() {
        "lda" => s.with_a(immediate(i), m16),
        // AND #$00FF: the high byte is zero, the low one as it was
        "and" if m16 && immediate(i) == Some(0xFF) => State { hi: Some(0), ..s },
        "txa" => s.with_a(s.x, m16),
        "tya" => s.with_a(s.y, m16),
        "and" | "adc" | "sbc" | "ora" | "eor" | "pla" => s.with_a(None, m16),
        "asl" | "lsr" | "rol" | "ror" | "inc" | "dec" => match i.op() {
            None | Some(LOperand::Acc(_)) => s.with_a(None, m16),
            _ => s,
        },
        "xba" => State { lo: s.hi, hi: s.lo, ..s },
        "ldx" => State { x: immediate(i), ..s },
        "ldy" => State { y: immediate(i), ..s },
        "tax" => State { x: s.a(), ..s }, // (all of A, in either width)
        "tay" => State { y: s.a(), ..s },
        "txy" => State { y: s.x, ..s },
        "tyx" => State { x: s.y, ..s },
        "inx" | "dex" | "plx" | "tsx" => State { x: None, ..s },
        "iny" | "dey" | "ply" => State { y: None, ..s },
        "mvn" | "mvp" => State { lo: Some(0xFF), hi: Some(0xFF), x: None, y: None },
        "sta" | "stx" | "sty" | "stz" | "tsb" | "trb" | "cmp" | "cpx" | "cpy" | "bit" | "pha" | "phx" | "phy" | "php"
        | "sep" | "rep" | "clc" | "sec" | "clv" | "nop" | "bcc" | "bcs" | "beq" | "bne" | "bmi" | "bpl" | "bvc" | "bvs"
        | "bra" | "brl" | "jmp" | "jml" => s,
        _ => State::default(), // a call, or anything else
    }
}

/// The operand if it is a number (`#$0027`).
fn immediate(i: &LInstr) -> Option<u16> {
    match i.op() {
        Some(LOperand::Imm(k)) => k.value().map(|v| v as u16),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lir::{parser, LUnit};

    fn moves(text: &str) -> Vec<i64> {
        let unit: LUnit = parser::parse(&format!(".proc f\n{text}\n.endproc\n")).expect("parses");
        let f = unit.items.iter().find_map(|i| if let LItem::Function(f) = i { Some(f) } else { None }).expect("a function");
        let mut m: Vec<_> = bytes(f).into_iter().collect();
        m.sort();
        m.into_iter().map(|(_, n)| n).collect()
    }

    #[test]
    fn a_constant_in_a_is_the_length() {
        assert_eq!(moves("        lda #$0027\n        mvn #$7E,#$7E"), [40]);
    }

    #[test]
    fn a_low_byte_keeps_the_high_byte_and_a_move_leaves_ffff() {
        assert_eq!(moves("        lda #$0107\n        sep #$20\n        .a8\n        lda #$09\n        .a16\n        mvn #$7E,#$7E"), [0x10A]);
        assert_eq!(moves("        lda #$0007\n        mvn #$7E,#$7E\n        mvn #$7E,#$7E"), [8, 0x10000]);
    }

    #[test]
    fn what_a_variable_or_two_ways_bring_is_not_known() {
        assert!(moves("        lda _n\n        mvn #$7E,#$7E").is_empty());
        assert!(moves("        lda #$0007\n        bcc x\n        lda #$0009\nx:\n        mvn #$7E,#$7E").is_empty());
    }
}
