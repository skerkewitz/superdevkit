//! Rust port of `dampf.backend.AsmWriter` — the per-function LIR builder used by the MIR→LIR
//! selector. Collects what the code generator writes as [`LItem`]s (instructions, directives,
//! source-line headers, block labels) into an [`LUnit`]; follows the accumulator width through
//! the code (`SEP #$20` / `REP #$20`) so every instruction carries the `m16` state that holds
//! at it, which [`crate::lir::printer`] turns into aligned ca65 source.
//!
//! Slice-3c lands the minimum surface the floor-option tiny MirCodeGen needs: `ins`, `note`,
//! `source_header`, `label`, `raw`, `blank`, `function` + `unit`. The richer parts of Java's
//! AsmWriter — `insOp`, `copy`, `loopBound`, `unknownInstructions`, `append` — land in
//! slice-3d when ArithSelection + BranchSelection + the LIR peephole passes they feed need them.

use dampf_rs::collections::HashMap;

use crate::lir::{DirectiveKind, LDirective, LFunction, LInstr, LItem, LLabel, LMark, LSourceLine, LUnit, MarkCopy};

/// Builds an [`LUnit`] as the code generator emits instructions. Tracks the M (A width) bit
/// through `SEP #$20` / `REP #$20`, and stamps every emitted instruction with it.
pub struct AsmWriter {
    pub(crate) unit: LUnit,
    m16: bool,
    /// Bounds the selector recorded for small loops it writes. Java: `AsmWriter.loopBounds`.
    /// Consumed by Widths to pick the narrow branch form; populated by `MemorySelection.copy`
    /// (and later by SwitchSelection + ByteStretches).
    pub loop_bounds: HashMap<String, u32>,
}

impl AsmWriter {
    /// A fresh writer with A in 16-bit mode (dampf's function entry convention).
    pub fn new() -> Self {
        Self { unit: LUnit::default(), m16: true, loop_bounds: HashMap::default() }
    }

    /// Record the maximum rounds of the short loop that starts at `label`. Java:
    /// `AsmWriter.loopBound`.
    pub fn loop_bound(&mut self, label: &str, rounds: u32) {
        self.loop_bounds.insert(label.to_string(), rounds);
    }

    /// One instruction with optional operand and comment. Updates the M bit if the instruction
    /// is `SEP #$20` / `REP #$20`. Matches Java's `AsmWriter.ins(mnemonic, operand, comment)`.
    pub fn ins(&mut self, mnemonic: &str, operand: Option<&str>, comment: Option<&str>) {
        self.ins_with_owner(mnemonic, operand, comment, None, false);
    }

    /// Like [`Self::ins`] but also carries the frame-place owner of the operand (for
    /// `PlaceColouring.analyse`). The selector calls this when it emits a `Mem`/`Imm` built via
    /// `Selection::place_of` / `Selection::incoming_of`. `relaxable`: a jump or branch whose
    /// form [`crate::lir::passes::branch_relax`] may shorten.
    pub fn ins_with_owner(&mut self, mnemonic: &str, operand: Option<&str>, comment: Option<&str>, owner: Option<crate::lir::Owner>, relaxable: bool) {
        self.ins_full(mnemonic, operand, comment, owner, relaxable, false);
    }

    /// Like [`Self::ins_with_owner`] plus the `from_copy` flag that marks the two halves of a
    /// [`crate::backend::selection::Selection::copy`] pair for
    /// [`crate::backend::place_colouring::assign_places`] to elide where colouring collapsed
    /// them to the same address.
    pub fn ins_full(&mut self, mnemonic: &str, operand: Option<&str>, comment: Option<&str>, owner: Option<crate::lir::Owner>, relaxable: bool, from_copy: bool) {
        let instr = LInstr {
            mnemonic: mnemonic.to_string(),
            operand: operand.map(str::to_string),
            comment: comment.map(str::to_string),
            m16: self.m16,
            x16: true,
            relaxable,
            owner,
            from_copy,
        };
        self.unit.items.push(LItem::Instr(instr));
        if (mnemonic == "sep" || mnemonic == "rep") && operand == Some("#$20") {
            self.m16 = mnemonic == "rep";
        }
    }

    /// A C source line header (`"; file.c:14   text"`); its `[ n mc ]` cycles come from
    /// [`crate::backend::line_costs`] after the whole function is written.
    pub fn source_header(&mut self, text: &str) {
        self.unit.items.push(LItem::SourceLine(LSourceLine {
            text: text.to_string(),
            cycles: None,
        }));
    }

    /// A block-leading label.
    pub fn label(&mut self, name: &str) {
        self.unit.items.push(LItem::Label(LLabel {
            name: name.to_string(),
            text: format!("{name}:"),
        }));
    }

    /// A `.proc <name>` directive. Call once at the start of a function.
    pub fn open_proc(&mut self, name: &str) {
        self.unit.items.push(LItem::Directive(LDirective {
            kind: DirectiveKind::Proc,
            label: None,
            args: vec![name.to_string()],
            comment: None,
            text: format!(".proc {name}"),
        }));
    }

    /// A `.endproc` directive. Call once at the end of a function.
    pub fn close_proc(&mut self) {
        self.unit.items.push(LItem::Directive(LDirective {
            kind: DirectiveKind::EndProc,
            label: None,
            args: Vec::new(),
            comment: None,
            text: ".endproc".to_string(),
        }));
    }

    /// A `.a8` / `.a16` directive — tells the ca65 assembler the current A width. Does NOT
    /// change this writer's `m16` (which tracks what the CPU runs with, driven by SEP/REP only);
    /// Java's `Widths` pass sets a later instruction's `m16` back to the assembler's belief.
    pub fn a8(&mut self) {
        self.unit.items.push(LItem::Directive(LDirective {
            kind: DirectiveKind::A8,
            label: None,
            args: Vec::new(),
            comment: None,
            text: "        .a8".to_string(),
        }));
    }

    pub fn a16(&mut self) {
        self.unit.items.push(LItem::Directive(LDirective {
            kind: DirectiveKind::A16,
            label: None,
            args: Vec::new(),
            comment: None,
            text: "        .a16".to_string(),
        }));
    }

    /// A `.dbg line, "<file>", <line>` directive.
    pub fn dbg_line(&mut self, file: &str, line: u32) {
        let text = format!("        .dbg    line, \"{file}\", {line}");
        self.unit.items.push(LItem::Directive(LDirective {
            kind: DirectiveKind::Dbg,
            label: None,
            args: vec!["line".to_string(), format!("\"{file}\""), line.to_string()],
            comment: None,
            text,
        }));
    }

    /// Copies without code between places that share their address (see [`LMark`]).
    pub fn mark(&mut self, copies: Vec<MarkCopy>) {
        if !copies.is_empty() {
            self.unit.items.push(LItem::Mark(LMark { copies }));
        }
    }

    /// A comment indented like an instruction (for MIR source attribution and parameter notes).
    /// Produces the text `"<36 spaces>; <text without leading '; '>"`.
    pub fn note(&mut self, text: &str) {
        let clean = text.strip_prefix("; ").unwrap_or(text);
        let line = format!("{:36}; {}", "", clean);
        self.unit.items.push(LItem::Directive(LDirective {
            kind: DirectiveKind::Note,
            label: None,
            args: Vec::new(),
            comment: Some(clean.to_string()),
            text: line,
        }));
    }

    /// A blank line.
    pub fn blank(&mut self) {
        self.unit.items.push(LItem::Directive(LDirective::blank_line()));
    }

    /// Emit a raw line of ca65 source (parsed into an [`LItem`] by [`crate::lir::parser::line`]).
    pub fn raw(&mut self, text: &str) {
        let parsed = crate::lir::parser::line(text, self.m16)
            .unwrap_or_else(|_| LItem::Directive(LDirective {
                kind: DirectiveKind::Comment,
                label: None,
                args: Vec::new(),
                comment: None,
                text: text.to_string(),
            }));
        self.unit.items.push(parsed);
    }

    /// Consumes the writer, returning the collected unit. The items are flat; the caller folds
    /// them into an [`LFunction`] through the [`crate::lir::Builder`] when it needs one.
    pub fn into_unit(self) -> LUnit {
        self.unit
    }

    /// Fold the writer's items into a single [`LFunction`], using [`crate::lir::Builder`]'s
    /// basic-block splitting. Panics if the writer does not hold exactly one closed `.proc`.
    pub fn into_function(self) -> LFunction {
        let mut builder = crate::lir::Builder::new();
        for item in self.unit.items {
            builder.add(item).expect("asm writer produced inconsistent items");
        }
        let unit = builder.finish().expect("asm writer function did not close");
        unit.functions().next().cloned().expect("asm writer produced no function")
    }
}

impl Default for AsmWriter {
    fn default() -> Self {
        Self::new()
    }
}
