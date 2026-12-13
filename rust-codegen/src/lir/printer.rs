//! Rust port of `dampf.lir.LPrinter`: the LIR text, as ca65 source with aligned operands,
//! comments, and the master cycles of every instruction in a column on the right.
//!
//! Slice-3a: the cycle column is computed from the opcode via `target::cycles65816` +
//! `target::master_cycles`, matching Java's `LPrinter`. A conditional branch prints
//! `not-taken/taken`; an instruction the cycle table does not know prints `?`. The code is in
//! FastROM by default (same as Java's one-arg `print(unit)`); the longer entry point
//! [`print_with`] takes a [`Code`](crate::target::master_cycles::Code) for SlowROM or bank-$7F
//! variables.

use crate::lir::{LBlock, LDirective, LFunction, LInstr, LItem, LLabel, LSourceLine, LUnit};
use crate::target::master_cycles::Code;

const OPERAND_COLUMN: usize = 16;
const COMMENT_COLUMN: usize = 36;
const CYCLE_COLUMN: usize = 92;

/// Print a whole unit as text, with the code in FastROM (matches Java's `LPrinter.print(unit)`).
pub fn print(unit: &LUnit) -> String {
    print_with(unit, &Code::fast())
}

/// Print a whole unit as text with a specific [`Code`] (FastROM/SlowROM + bank-$7F variables).
pub fn print_with(unit: &LUnit, code: &Code) -> String {
    let mut out = String::new();
    for item in &unit.items {
        print_item(item, code, &mut out);
    }
    out
}

fn print_item(item: &LItem, code: &Code, out: &mut String) {
    match item {
        LItem::Function(f) => print_function(f, code, out),
        LItem::Instr(ins) => {
            append_line(&instr_line_with(ins, code), out);
        }
        _ => {
            append_line(&item_line(item), out);
        }
    }
}

fn print_function(f: &LFunction, code: &Code, out: &mut String) {
    append_line(&f.proc.text, out);
    for b in &f.blocks {
        print_block(b, code, out);
    }
    if let Some(ep) = &f.endproc {
        append_line(&ep.text, out);
    }
}

fn print_block(b: &LBlock, code: &Code, out: &mut String) {
    for item in &b.items {
        print_item(item, code, out);
    }
}

fn append_line(text: &str, out: &mut String) {
    out.push_str(text);
    out.push('\n');
}

/// Format one item as a single line of text (not a function). Uses FastROM for the cycle column.
pub fn item_line(item: &LItem) -> String {
    match item {
        LItem::Instr(ins) => instr_line(ins),
        LItem::Label(l) => label_line(l),
        LItem::Directive(d) => directive_line(d),
        LItem::SourceLine(s) => source_line(s),
        LItem::Function(_) => panic!("a function is not one line"),
        LItem::Mark(_) => panic!("a mark is taken out before the text is written"),
    }
}

fn label_line(l: &LLabel) -> String {
    l.text.clone()
}

fn directive_line(d: &LDirective) -> String {
    d.text.clone()
}

/// Format an instruction line, with the code in FastROM.
pub fn instr_line(ins: &LInstr) -> String {
    instr_line_with(ins, &Code::fast())
}

/// Format an instruction line with a specific [`Code`].
pub fn instr_line_with(ins: &LInstr, code: &Code) -> String {
    let mut line = String::from("        ");
    line.push_str(&ins.mnemonic);
    if let Some(op) = &ins.operand {
        pad(&mut line, OPERAND_COLUMN);
        line.push_str(op);
    }
    pad(&mut line, COMMENT_COLUMN);
    if let Some(c) = &ins.comment {
        line.push_str("; ");
        line.push_str(c);
    } else {
        line.push(';');
    }
    let cycles = cycles_text(ins, code);
    pad(&mut line, CYCLE_COLUMN);
    let pad_cycles = 5usize.saturating_sub(cycles.chars().count());
    for _ in 0..pad_cycles {
        line.push(' ');
    }
    line.push_str(&cycles);
    line
}

/// Build the cycle-column text for an instruction (Java's `LPrinter.instr` cycle-column branch):
/// `"?"` for unknown, `"not-taken/taken"` for a conditional branch, `"n"` or `"best-worst"`
/// otherwise.
fn cycles_text(ins: &LInstr, code: &Code) -> String {
    if !ins.known() {
        return "?".into();
    }
    if ins.is_conditional_branch() {
        return format!("{}/{}", ins.master(code), ins.master_taken(code));
    }
    ins.master(code).to_string()
}

fn source_line(s: &LSourceLine) -> String {
    let mut h = s.text.clone();
    if let Some(c) = &s.cycles {
        pad(&mut h, CYCLE_COLUMN - 12);
        h.push_str("[ ");
        if c.best == c.worst {
            h.push_str(&c.best.to_string());
        } else {
            h.push_str(&format!("{}-{}", c.best, c.worst));
        }
        h.push_str(" mc");
        if c.calls {
            h.push_str(" + calls");
        }
        h.push_str(" ]");
    }
    h
}

/// Pad to at least `column` columns (characters); always appends at least one space,
/// matching Java's `pad(line, column)`.
fn pad(line: &mut String, column: usize) {
    let len = line.chars().count();
    let n = if column > len { column - len } else { 1 };
    for _ in 0..n {
        line.push(' ');
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lir::{DirectiveKind, LDirective};

    fn ins(mnemonic: &str, operand: Option<&str>, comment: Option<&str>, m16: bool) -> LInstr {
        LInstr {
            mnemonic: mnemonic.into(),
            operand: operand.map(str::to_string),
            comment: comment.map(str::to_string),
            m16,
            x16: true,
            relaxable: false,
            owner: None,
            from_copy: false,
        }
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
}
