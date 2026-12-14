//! Remove needless CLC/SEC — Rust port of `dampf.lir.KnownCarry`.
//!
//! Removes `CLC` where the carry is clear on every way there, and `SEC` where it is set: a
//! data-flow analysis of the carry over the blocks. A branch on the carry tells it on both
//! ways (`BCC` taken: clear, not taken: set); `CLC` and `SEC` set it; arithmetic, compares,
//! shifts, calls and anything not known here make it unknown; everything else keeps it.
//! The typical case: `CMP #n / BCC body`, and in the body `CLC / ADC`.

use dampfr_frontend::collections::HashMap;
use std::collections::VecDeque;

use crate::lir::{LFunction, LInstr, LItem, LOperand, Name};

const UNKNOWN: i32 = -1;

/// Removes the needless CLC and SEC; returns how many.
pub fn run(f: &mut LFunction) -> usize {
    if f.blocks.is_empty() {
        return 0;
    }
    let succ = f.successors();
    let edges = block_edges(f);
    let mut in_c: HashMap<usize, i32> = HashMap::default();
    let mut work: VecDeque<usize> = VecDeque::new();
    in_c.insert(0, UNKNOWN);
    work.push_back(0);
    while let Some(bi) = work.pop_front() {
        let mut c = in_c[&bi];
        for item in &f.blocks[bi].items {
            if let LItem::Instr(i) = item {
                c = after(i, c);
            }
        }
        for &s in &succ[bi] {
            let edge = on_edge(&edges[bi], s, c);
            let was = in_c.get(&s).copied();
            let now = match was {
                None => edge,
                Some(w) if w == edge => w,
                Some(_) => UNKNOWN,
            };
            if was.is_none() || now != was.unwrap() {
                in_c.insert(s, now);
                if !work.contains(&s) {
                    work.push_back(s);
                }
            }
        }
    }
    let mut removed = 0usize;
    for bi in 0..f.blocks.len() {
        let Some(&start) = in_c.get(&bi) else { continue };
        let mut c = start;
        let items = &mut f.blocks[bi].items;
        let mut k = 0;
        while k < items.len() {
            let i = match &items[k] {
                LItem::Instr(ins) => ins,
                _ => {
                    k += 1;
                    continue;
                }
            };
            if (i.mnemonic == "clc" && c == 0) || (i.mnemonic == "sec" && c == 1) {
                items.remove(k);
                removed += 1;
                continue;
            }
            c = after(i, c);
            k += 1;
        }
    }
    if removed > 0 {
        let flat = f.items();
        f.rebuild(flat);
    }
    removed
}

struct BlockEdge {
    target: Option<usize>,
    fall: Option<usize>,
    mnemonic: Option<Name>,
}

fn block_edges(f: &LFunction) -> Vec<BlockEdge> {
    let mut named: HashMap<String, usize> = HashMap::default();
    for (k, b) in f.blocks.iter().enumerate() {
        if let Some(l) = b.label() {
            if !l.unnamed() {
                named.insert(l.name.clone(), k);
            }
        }
    }
    let mut out = Vec::with_capacity(f.blocks.len());
    for bi in 0..f.blocks.len() {
        let last = f.blocks[bi].last();
        let target = last.and_then(|l| l.target()).and_then(|t| named.get(t).copied());
        let falls = last.map(|l| l.falls_through()).unwrap_or(!f.blocks[bi].is_data());
        let fall = if falls && bi + 1 < f.blocks.len() { Some(bi + 1) } else { None };
        out.push(BlockEdge {
            target,
            fall,
            mnemonic: last.map(|l| l.mnemonic.clone()),
        });
    }
    out
}

fn on_edge(b: &BlockEdge, s: usize, c: i32) -> i32 {
    if b.target.is_none() || b.target == b.fall {
        return c;
    }
    let taken = Some(s) == b.target;
    match b.mnemonic.as_deref() {
        Some("bcc") => {
            if taken {
                0
            } else {
                1
            }
        }
        Some("bcs") => {
            if taken {
                1
            } else {
                0
            }
        }
        _ => c,
    }
}

/// The carry after `i`.
fn after(i: &LInstr, c: i32) -> i32 {
    match i.mnemonic.as_str() {
        "clc" => 0,
        "sec" => 1,
        // keep the carry
        "lda" | "ldx" | "ldy" | "sta" | "stx" | "sty" | "stz" | "and" | "ora" | "eor" | "bit"
        | "inc" | "dec" | "inx" | "iny" | "dex" | "dey" | "tax" | "tay" | "txa" | "tya"
        | "txy" | "tyx" | "tsx" | "txs" | "tcd" | "tdc" | "xba" | "pha" | "phx" | "phy"
        | "pla" | "plx" | "ply" | "trb" | "tsb" | "nop" | "bcc" | "bcs" | "beq" | "bne"
        | "bmi" | "bpl" | "bvc" | "bvs" | "bra" | "brl" | "jmp" | "jml" | "clv" => c,
        // REP/SEP change the carry only with bit 0
        "rep" | "sep" => {
            if let Some(LOperand::Imm(k)) = i.op() {
                if let Some(v) = k.value() {
                    if v & 1 == 0 {
                        return c;
                    }
                }
            }
            UNKNOWN
        }
        // adc, sbc, cmp, cpx, cpy, shifts, calls, anything else
        _ => UNKNOWN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lir::{LBlock, LDirective, LLabel};

    fn mk_fn(blocks: Vec<Vec<LItem>>) -> LFunction {
        LFunction {
            proc: LDirective::blank_line().into(),
            endproc: None,
            blocks: blocks.into_iter().map(|items| LBlock { items }).collect(),
        }
    }

    fn label(name: &str) -> LItem {
        LItem::label(LLabel { name: name.into(), text: format!("{name}:") })
    }

    fn instr(mn: &str, op: Option<&str>, m16: bool) -> LItem {
        LItem::Instr(LInstr::new(mn, op.map(Into::into), None, m16))
    }

    #[test]
    fn after_clc_sec() {
        assert_eq!(after(&LInstr::new("clc", None, None, true), -1), 0);
        assert_eq!(after(&LInstr::new("sec", None, None, true), -1), 1);
    }

    #[test]
    fn after_rep_sep_bit0() {
        let rep_20 = LInstr::new("rep", Some("#$20".into()), None, true);
        assert_eq!(after(&rep_20, 1), 1);
        let rep_21 = LInstr::new("rep", Some("#$21".into()), None, true);
        assert_eq!(after(&rep_21, 1), UNKNOWN);
    }

    #[test]
    fn after_arithmetic_clobbers() {
        let adc = LInstr::new("adc", Some("#$10".into()), None, true);
        assert_eq!(after(&adc, 1), UNKNOWN);
    }

    #[test]
    fn removes_sec_after_sec() {
        let mut f = mk_fn(vec![vec![
            label("a"),
            instr("sec", None, true),
            instr("sec", None, true),
            instr("rtl", None, true),
        ]]);
        assert_eq!(run(&mut f), 1);
    }

    #[test]
    fn keeps_clc_before_adc_when_carry_unknown() {
        let mut f = mk_fn(vec![vec![
            label("a"),
            instr("adc", Some("#$1".into()), true),
            instr("clc", None, true),
            instr("adc", Some("#$1".into()), true),
            instr("rtl", None, true),
        ]]);
        assert_eq!(run(&mut f), 0);
    }

    #[test]
    fn removes_clc_after_clc() {
        let mut f = mk_fn(vec![vec![
            label("a"),
            instr("clc", None, true),
            instr("clc", None, true),
            instr("rtl", None, true),
        ]]);
        assert_eq!(run(&mut f), 1);
    }

    #[test]
    fn empty_function_returns_zero() {
        let mut f = mk_fn(vec![]);
        assert_eq!(run(&mut f), 0);
    }

    #[test]
    fn carry_after_bcc_known_on_both_edges() {
        // body: cmp #$10 / bcc then / clc / adc #$1 / rtl (fall-through = clc path)
        // then: clc / adc #$1 / rtl
        // On the bcc-taken edge carry = 0 (BCC taken => C clear), so `clc` in `then` is redundant.
        // On the fall-through edge carry = 1 (BCC not taken => C set), so `clc` on fall-through
        // is NOT redundant (we clear carry before ADC).
        let mut f = mk_fn(vec![
            vec![
                label("b0"),
                instr("cmp", Some("#$10".into()), true),
                instr("bcc", Some("then".into()), true),
            ],
            vec![
                // fall-through: carry is set, so clc is NOT redundant
                instr("clc", None, true),
                instr("adc", Some("#$1".into()), true),
                instr("rtl", None, true),
            ],
            vec![
                label("then"),
                instr("clc", None, true),  // carry is clear here (BCC taken); redundant
                instr("adc", Some("#$1".into()), true),
                instr("rtl", None, true),
            ],
        ]);
        assert_eq!(run(&mut f), 1);
    }

    #[test]
    fn carry_merge_is_unknown() {
        // Two reachable predecessors with different carry states merge to UNKNOWN; CLC stays.
        // b0: cmp #$1 / beq other (taken→other, fall-through→first bra)
        // fall-through block: clc / bra join (carry = 0 at end)
        // other: sec / bra join (carry = 1 at end)
        // join: clc / rtl — carry merge is unknown, clc stays.
        let mut f = mk_fn(vec![
            vec![
                label("b0"),
                instr("cmp", Some("#$1".into()), true),
                instr("beq", Some("other".into()), true),
            ],
            vec![
                instr("clc", None, true),
                instr("bra", Some("join".into()), true),
            ],
            vec![
                label("other"),
                instr("sec", None, true),
                instr("bra", Some("join".into()), true),
            ],
            vec![
                label("join"),
                instr("clc", None, true),  // merge of 0 and 1 → unknown; NOT redundant
                instr("rtl", None, true),
            ],
        ]);
        assert_eq!(run(&mut f), 0);
    }
}
