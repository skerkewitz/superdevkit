//! Rust port of `dampf.lir.LPrinter`: the LIR text, as ca65 source with aligned operands,
//! comments, and the master cycles of every instruction in a column on the right.
//!
//! Slice-1 cycles are opaque text: the printer emits the `cycles_text` an instruction carries
//! (set by the parser) verbatim. A freshly-constructed instruction without `cycles_text` is a
//! slice-2+ concern (needs the Cycles65816 cost tables); if the printer meets one, it prints
//! `"?"` in the cycle column, matching Java's behaviour for an instruction its cost tables do
//! not know.

use crate::lir::{LBlock, LDirective, LFunction, LInstr, LItem, LLabel, LSourceLine, LUnit};

const OPERAND_COLUMN: usize = 16;
const COMMENT_COLUMN: usize = 36;
const CYCLE_COLUMN: usize = 92;

/// Print a whole unit as text (one line per item plus trailing newline on each).
pub fn print(unit: &LUnit) -> String {
    let mut out = String::new();
    for item in &unit.items {
        print_item(item, &mut out);
    }
    out
}

fn print_item(item: &LItem, out: &mut String) {
    match item {
        LItem::Function(f) => print_function(f, out),
        LItem::Instr(ins) => {
            append_line(&instr_line(ins), out);
        }
        _ => {
            append_line(&item_line(item), out);
        }
    }
}

fn print_function(f: &LFunction, out: &mut String) {
    append_line(&f.proc.text, out);
    for b in &f.blocks {
        print_block(b, out);
    }
    if let Some(ep) = &f.endproc {
        append_line(&ep.text, out);
    }
}

fn print_block(b: &LBlock, out: &mut String) {
    for item in &b.items {
        print_item(item, out);
    }
}

fn append_line(text: &str, out: &mut String) {
    out.push_str(text);
    out.push('\n');
}

/// Format one item as a single line of text (not a function, mark or copy — those are not a
/// single line).
pub fn item_line(item: &LItem) -> String {
    match item {
        LItem::Instr(ins) => instr_line(ins),
        LItem::Label(l) => label_line(l),
        LItem::Directive(d) => directive_line(d),
        LItem::SourceLine(s) => source_line(s),
        LItem::Function(_) => panic!("a function is not one line"),
    }
}

fn label_line(l: &LLabel) -> String {
    l.text.clone()
}

fn directive_line(d: &LDirective) -> String {
    d.text.clone()
}

/// Format an instruction line. `cycles_text` is emitted verbatim; `"?"` if unset.
pub fn instr_line(ins: &LInstr) -> String {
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
    let cycles = ins.cycles_text.as_deref().unwrap_or("?");
    pad(&mut line, CYCLE_COLUMN);
    let pad_cycles = 5usize.saturating_sub(cycles.chars().count());
    for _ in 0..pad_cycles {
        line.push(' ');
    }
    line.push_str(cycles);
    line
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

    #[test]
    fn instr_without_operand_or_comment_prints_bare_cycles() {
        let ins = LInstr {
            mnemonic: "rts".into(),
            operand: None,
            comment: None,
            cycles_text: Some("22".into()),
            m16: true,
        };
        let line = instr_line(&ins);
        // "        rts" (11) + pad(36) = 36 chars; ';' at 36; pad(92) adds 55 spaces; cycles padded to 5 ("   22").
        assert_eq!(&line[..11], "        rts");
        assert_eq!(line.chars().nth(35), Some(' '));
        assert_eq!(line.chars().nth(36), Some(';'));
        assert!(line.ends_with("   22"));
        assert_eq!(line.chars().count(), 97);
    }

    #[test]
    fn instr_with_operand_and_comment_aligns_columns() {
        let ins = LInstr {
            mnemonic: "lda".into(),
            operand: Some("z:dampf_frame+2".into()),
            comment: Some("u8 x".into()),
            cycles_text: Some("16".into()),
            m16: true,
        };
        let line = instr_line(&ins);
        assert_eq!(&line[..11], "        lda");
        assert_eq!(line.chars().nth(15), Some(' '));
        assert_eq!(line.chars().nth(16), Some('z'));
        assert_eq!(&line[16..31], "z:dampf_frame+2");
        assert_eq!(line.chars().nth(35), Some(' '));
        assert_eq!(line.chars().nth(36), Some(';'));
        assert_eq!(&line[36..42], "; u8 x");
        assert!(line.ends_with("   16"));
    }

    #[test]
    fn unknown_cycles_render_as_question_mark() {
        let ins = LInstr {
            mnemonic: "nop".into(),
            operand: None,
            comment: None,
            cycles_text: None,
            m16: true,
        };
        let line = instr_line(&ins);
        assert!(line.ends_with("    ?"));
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
