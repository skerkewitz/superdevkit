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
            let live = *flags_out.get(&bi).unwrap_or(&ALL_FLAGS);
            if !after_is_safe(&out, end, live) {
                k += 1;
                continue;
            }
            // rewrite the block locally
            let mut body: Vec<LItem> = Vec::new();
            body.push(LItem::Directive(directive(DirectiveKind::A8, ".a8")));
            for j in (k + 1)..end {
                let it = out[j].clone();
                body.push(match it {
                    LItem::Instr(i) => LItem::Instr(narrow(&i)),
                    other => other,
                });
            }
            body.push(LItem::Directive(directive(DirectiveKind::A16, ".a16")));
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
        ins.mnemonic.clone(),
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
mod tests {
    use super::*;
    use crate::lir::{Builder, LDirective, LLabel};

    fn ins(mn: &str, op: Option<&str>, m16: bool) -> LInstr {
        LInstr::new_full(mn, op.map(Into::into), None, m16, true, false)
    }

    fn label(name: &str) -> LLabel {
        LLabel { name: name.to_string(), text: format!("{name}:") }
    }

    fn function_from(items: Vec<LItem>) -> LFunction {
        let mut builder = Builder::new();
        builder
            .add(LItem::Directive(LDirective {
                kind: DirectiveKind::Proc,
                label: None,
                args: vec!["f".to_string()],
                comment: None,
                text: ".proc f".to_string(),
            }))
            .unwrap();
        for i in items {
            builder.add(i).unwrap();
        }
        builder
            .add(LItem::Directive(LDirective {
                kind: DirectiveKind::EndProc,
                label: None,
                args: vec![],
                comment: None,
                text: ".endproc".to_string(),
            }))
            .unwrap();
        let unit = builder.finish().unwrap();
        unit.functions().next().cloned().unwrap()
    }

    /// A minimal convertible stretch: sep ; sta p8 ; rep ; lda ; sec ; sbc #1 ; sep ; sta q8 ;
    /// and an m16 reload of A before the RTL (otherwise Java's conservative return-might-read-A
    /// check rejects). The REP and the SEP go; the stretch runs in 8 bits.
    #[test]
    fn simple_stretch_narrows() {
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("sep", Some("#$20"), true)), // enter 8-bit
            LItem::Instr(ins("sta", Some("a:_q"), false)),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("lda", Some("a:_x"), true)),
            LItem::Instr(ins("sec", None, true)),
            LItem::Instr(ins("sbc", Some("#$0001"), true)),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("sta", Some("a:_r"), false)),
            LItem::Instr(ins("rep", Some("#$20"), false)), // back to 16-bit
            LItem::Instr(ins("lda", Some("a:_z"), true)),  // reloads whole A
            LItem::Instr(ins("rtl", None, true)),
        ]);
        let n = run(&mut f);
        assert_eq!(n, 1, "one stretch should narrow");
        let items = f.items();
        let mnems: Vec<&str> = items
            .iter()
            .filter_map(|i| {
                if let LItem::Instr(in_) = i {
                    Some(in_.mnemonic.as_str())
                } else {
                    None
                }
            })
            .collect();
        // REP/SEP of the stretch gone; trailing rep/lda/rtl kept
        assert_eq!(
            mnems,
            vec!["sep", "sta", "lda", "sec", "sbc", "sta", "rep", "lda", "rtl"]
        );
        let sbc = items
            .iter()
            .filter_map(|i| if let LItem::Instr(in_) = i { Some(in_) } else { None })
            .find(|i| i.mnemonic == "sbc")
            .unwrap();
        assert_eq!(sbc.operand.as_deref(), Some("#$01"));
        assert!(!sbc.m16, "sbc should be 8 bits after narrowing");
        let kinds: Vec<DirectiveKind> = items
            .iter()
            .filter_map(|i| if let LItem::Directive(d) = i { Some(d.kind) } else { None })
            .collect();
        assert!(kinds.contains(&DirectiveKind::A8));
        assert!(kinds.contains(&DirectiveKind::A16));
    }

    /// A stretch whose after-SEP reads flags set inside the stretch is rejected.
    #[test]
    fn stretch_rejected_when_flags_read_after() {
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("lda", Some("a:_x"), true)),
            LItem::Instr(ins("sec", None, true)),
            LItem::Instr(ins("sbc", Some("#$0001"), true)),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("bcc", Some("L"), false)), // C live after the SEP
            LItem::Instr(ins("rtl", None, false)),
            LItem::Label(label("L")),
            LItem::Instr(ins("rtl", None, false)),
        ]);
        let n = run(&mut f);
        assert_eq!(n, 0);
    }

    /// A stretch containing a store (STA/STZ) is rejected: a 16-bit store writes two bytes.
    #[test]
    fn stretch_rejected_when_contains_sta() {
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("lda", Some("a:_x"), true)),
            LItem::Instr(ins("sta", Some("a:_y"), true)), // store rejects
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("rtl", None, false)),
        ]);
        let n = run(&mut f);
        assert_eq!(n, 0);
    }

    /// Carry from inside the stretch forbids a later ADC/SBC that reads it.
    #[test]
    fn stretch_rejected_when_carry_from_stretch_used() {
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("lda", Some("a:_x"), true)),
            LItem::Instr(ins("asl", Some("a"), true)), // sets carry inside the stretch
            LItem::Instr(ins("adc", Some("#$0001"), true)), // reads that carry
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("rtl", None, false)),
        ]);
        let n = run(&mut f);
        assert_eq!(n, 0);
    }

    /// Immediate of A whose value is an expression (not $XX) is rejected.
    #[test]
    fn stretch_rejected_when_immediate_is_expression() {
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("lda", Some("#.loword(_sym)"), true)),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("rtl", None, false)),
        ]);
        let n = run(&mut f);
        assert_eq!(n, 0);
    }

    /// Hardware register in a long operand is rejected (reading two IO regs changes behaviour).
    #[test]
    fn stretch_rejected_when_reads_hw_register() {
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("lda", Some("f:$002137"), true)), // hw register (RDVRAMH etc.)
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("rtl", None, false)),
        ]);
        let n = run(&mut f);
        assert_eq!(n, 0);
    }
}
