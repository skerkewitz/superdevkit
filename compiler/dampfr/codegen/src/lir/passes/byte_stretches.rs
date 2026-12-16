//! Short 16-bit stretches between 8-bit code run in 8 bits — Rust port of
//! `dampf.lir.ByteStretches`.
//!
//! In `SEP #$20 / STA o,Y / REP #$20 / LDA x / SEC / SBC #1 / SEP #$20 / STA o+1,Y` the REP and
//! the SEP go, and the stretch computes in 8 bits (SBC #$01). Only its low byte is stored, and
//! that is the same: every instruction of the stretch gives the same low byte in 8 bits.

use crate::lir::passes::redundant_loads::{self, RedundantLoads};
use crate::lir::{DirectiveKind, LDirective, LFunction, LInstr, LItem, LOperand};

const SAME_LOW_BYTE: &[&str] = &[
    "lda", "and", "ora", "eor", "adc", "sbc", "asl", "inc", "dec", "txa", "tya", "clc", "sec",
];
const NO_A: &[&str] = &[
    "ldx", "ldy", "stx", "sty", "inx", "iny", "dex", "dey", "cpx", "cpy", "clc", "sec", "nop",
];
const ALL_FLAGS: u32 =
    redundant_loads::N | redundant_loads::Z | redundant_loads::C | redundant_loads::V;

/// Runs the pass over `f`; returns how many stretches became 8 bit.
pub fn run(f: &mut LFunction) -> usize {
    let flags_out = RedundantLoads::default().flags_live_out(f);
    let mut changed = 0usize;
    for bi in 0..f.blocks.len() {
        let items = f.blocks[bi].items.clone();
        let mut k = 0usize;
        let mut out = items.clone();
        while k < out.len() {
            let Some(rep) = instr(&out, k) else {
                k += 1;
                continue;
            };
            if !is_width(&rep, "rep") || rep.m16 {
                k += 1;
                continue;
            }
            let Some(end) = stretch(&out, k) else {
                k += 1;
                continue;
            };
            let live = flags_out[bi];
            if !after_is_safe(&out, end, live) {
                k += 1;
                continue;
            }
            // rewrite the block locally
            let mut body: Vec<LItem> = Vec::new();
            body.push(LItem::directive(directive(DirectiveKind::A8, ".a8")));
            for j in (k + 1)..end {
                let it = out[j].clone();
                body.push(match it {
                    LItem::Instr(i) => LItem::Instr(narrow(&i)),
                    other => other,
                });
            }
            body.push(LItem::directive(directive(DirectiveKind::A16, ".a16")));
            let body_len = body.len();
            let rest: Vec<LItem> = out[end + 1..].to_vec();
            out.truncate(k);
            out.extend(body);
            out.extend(rest);
            k += body_len;
            changed += 1;
        }
        if out != items {
            f.blocks[bi].items = out;
        }
    }
    if changed > 0 {
        let flat = f.items();
        f.rebuild(flat);
    }
    changed
}

/// The item at `k` as an instruction, or `None`.
fn instr(items: &[LItem], k: usize) -> Option<LInstr> {
    match items.get(k)? {
        LItem::Instr(i) => Some(i.clone()),
        _ => None,
    }
}

/// The index of the SEP that ends a convertible stretch starting with the REP at k, or `None`.
fn stretch(items: &[LItem], k: usize) -> Option<usize> {
    let mut carry_from_stretch = false;
    for j in (k + 1)..items.len() {
        match &items[j] {
            LItem::Label(_) => return None,
            LItem::Directive(d) if d.kind == DirectiveKind::A8 || d.kind == DirectiveKind::A16 => {
                return None;
            }
            LItem::Instr(ins) => {
                if is_width(ins, "sep") {
                    return Some(j);
                }
                let m = ins.mnemonic.as_str();
                let op = ins.op();
                let mut ok = if (NO_A.contains(&m) && !m.starts_with("st")) || m == "stx" || m == "sty" {
                    true
                } else if SAME_LOW_BYTE.contains(&m) {
                    match m {
                        "asl" | "inc" | "dec" => matches!(op, Some(LOperand::Acc(_))),
                        "adc" | "sbc" => !carry_from_stretch,
                        _ => true,
                    }
                } else {
                    false
                };
                if ok {
                    if let Some(LOperand::Mem(mem)) = op.as_ref() {
                        if mem.width == crate::lir::Width::Long && mem.base.starts_with('$') {
                            ok = false; // hardware register in a long operand
                        }
                    }
                }
                if !ok {
                    return None;
                }
                // immediate as an expression (no known value), for anything that touches A
                if let Some(LOperand::Imm(imm)) = op.as_ref() {
                    if imm.value().is_none() && !NO_A.contains(&m) {
                        return None;
                    }
                }
                match m {
                    "adc" | "sbc" | "asl" => carry_from_stretch = true,
                    "clc" | "sec" => carry_from_stretch = false,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    None
}

/// After the SEP at `end`: no flag of the stretch and no high byte of A is read before they are
/// set again. `flags_live_at_block_end`: the flag bits live out of the block.
fn after_is_safe(items: &[LItem], end: usize, flags_live_at_block_end: u32) -> bool {
    let mut flags = ALL_FLAGS;
    let mut high_byte = true; // still to be overwritten
    for j in (end + 1)..items.len() {
        let LItem::Instr(ins) = &items[j] else { continue };
        if (redundant_loads::reads(ins, true) & flags) != 0 {
            return false;
        }
        flags &= !redundant_loads::writes(ins);
        if high_byte {
            let m = ins.mnemonic.as_str();
            if ins.m16 && matches!(m, "lda" | "txa" | "tya" | "pla" | "tdc") {
                high_byte = false;
            } else if reads_whole_a(ins) {
                return false;
            }
        }
        if !high_byte && flags == 0 {
            return true;
        }
        if ins.ends_block() {
            break;
        }
    }
    !high_byte && (flags & flags_live_at_block_end) == 0
}

/// Whether i reads the high byte of A (16-bit use of A, XBA, the transfers that copy all of C).
fn reads_whole_a(ins: &LInstr) -> bool {
    let m = ins.mnemonic.as_str();
    match m {
        "xba" | "tax" | "tay" | "tcd" | "tcs" | "pha" => true,
        "jsl" | "jsr" | "rtl" | "rts" => true,
        _ => ins.m16 && touches_a(m),
    }
}

fn touches_a(m: &str) -> bool {
    matches!(
        m,
        "sta" | "adc"
            | "sbc"
            | "and"
            | "ora"
            | "eor"
            | "cmp"
            | "bit"
            | "asl"
            | "lsr"
            | "rol"
            | "ror"
            | "inc"
            | "dec"
    )
}

/// The instruction as it runs in 8 bits: an immediate of A gets its low byte. (It loses its
/// operand's owner, as in Java, which makes it from the text.)
fn narrow(ins: &LInstr) -> LInstr {
    let mut operand_text = ins.operand.clone();
    if let Some(LOperand::Imm(k)) = ins.op() {
        if k.value().is_some() && !NO_A.contains(&ins.mnemonic.as_str()) {
            let lo = k.value().unwrap() & 0xFF;
            operand_text = Some(format!("#${:02X}", lo).into());
        }
    }
    LInstr::new_full(
        ins.mnemonic,
        operand_text,
        ins.comment.clone(),
        false,
        ins.x16,
        ins.relaxable,
    )
}

/// Whether `ins` is the given width directive with the `$20` immediate (an A width change).
fn is_width(ins: &LInstr, m: &str) -> bool {
    if ins.mnemonic != m {
        return false;
    }
    match ins.op() {
        Some(LOperand::Imm(k)) => k.expr == "$20",
        _ => false,
    }
}

fn directive(kind: DirectiveKind, name: &str) -> LDirective {
    LDirective {
        kind,
        label: None,
        args: Vec::new(),
        comment: None,
        text: format!("        {}", name),
    }
}

#[cfg(test)]
mod tests;
