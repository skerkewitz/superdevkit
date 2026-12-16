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
            mnemonic: last.map(|l| l.mnemonic),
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
mod tests;
