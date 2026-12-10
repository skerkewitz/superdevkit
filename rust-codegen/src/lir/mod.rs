//! Rust port of `dampf.lir`: the LIR data model, its text parser (`parser`) and its text
//! printer (`printer`). Matches `dampf.lir.LPrinter`'s output byte-for-byte: slice-3a plugs the
//! `target::cycles65816` + `target::master_cycles` tables into the printer so the cycle column is
//! computed from the opcode (as Java does, not passed through as opaque text).
//!
//! `LMark` and `LCopy` are not modelled: the Java pipeline removes both before any text is
//! printed, so no printed LIR line maps to them.

pub mod parser;
pub mod printer;

use crate::target::{cycles65816, master_cycles};

/// One line of printed LIR: an instruction, a label, a directive/comment/blank line, or the
/// header of a C source line; at the top level of a unit also a whole function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LItem {
    Instr(LInstr),
    Label(LLabel),
    Directive(LDirective),
    SourceLine(LSourceLine),
    Function(LFunction),
}

/// A 65816 instruction line. `m16` and `x16` carry the processor state that holds at the
/// instruction (set by the parser or the code generator); `master()` computes the cycles from
/// the opcode, matching `dampf.lir.LInstr.master`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LInstr {
    pub mnemonic: String,
    pub operand: Option<String>,
    pub comment: Option<String>,
    pub m16: bool,
    pub x16: bool,
}

impl LInstr {
    /// Opcode of this instruction, or `None` if the cycle table does not know it (name or mode
    /// mismatch — matches Java's `LInstr.known() == false`).
    pub fn opcode(&self) -> Option<u8> {
        cycles65816::opcode(&self.mnemonic, &self.mode())
    }

    /// Addressing mode as the cycle table names it (`"abs"`, `"dp"`, `"#imm"`, `"[dp],y"`, `""`).
    pub fn mode(&self) -> String {
        cycles65816::mode(&self.mnemonic, self.operand.as_deref())
    }

    /// Whether the cycle table knows this instruction.
    pub fn known(&self) -> bool {
        self.opcode().is_some()
    }

    /// Whether this is a conditional branch (bpl, bne, …).
    pub fn is_conditional_branch(&self) -> bool {
        match self.opcode() {
            Some(op) => cycles65816::is_conditional_branch(op),
            None => false,
        }
    }

    /// `JMP (.loword(table+k),X)`: a jump through a table of the function, the dispatch of a
    /// `switch` (its targets: [`LFunction::table_targets`]).
    pub fn is_table_jump(&self) -> bool {
        self.mnemonic == "jmp"
            && self.operand.as_deref().map_or(false, |o| o.starts_with('(') && o.ends_with(",x)"))
    }

    /// The label of the table a [`is_table_jump`](Self::is_table_jump) table jump reads, or `None`.
    pub fn table_label(&self) -> Option<String> {
        if !self.is_table_jump() {
            return None;
        }
        let o = self.operand.as_deref()?;
        let mut e = o[1..o.len() - 3].trim();
        if e.starts_with(".loword(") && e.ends_with(')') {
            e = &e[".loword(".len()..e.len() - 1];
        }
        let mut end = 0;
        for (i, ch) in e.char_indices() {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '@' {
                end = i + ch.len_utf8();
            } else {
                break;
            }
        }
        Some(e[..end].to_string())
    }

    /// Whether this is a call (`jsl` or `jsr`).
    pub fn is_call(&self) -> bool {
        self.mnemonic == "jsl" || self.mnemonic == "jsr"
    }

    /// Master cycles (for a conditional branch: when it is not taken). Zero range if unknown.
    pub fn master(&self, code: &master_cycles::Code) -> master_cycles::Range {
        self.master_internal(code, false)
    }

    /// Master cycles of a conditional branch that is taken (same as [`master`](Self::master) for
    /// any other instruction).
    pub fn master_taken(&self, code: &master_cycles::Code) -> master_cycles::Range {
        self.master_internal(code, self.is_conditional_branch())
    }

    fn master_internal(&self, code: &master_cycles::Code, taken: bool) -> master_cycles::Range {
        match self.opcode() {
            Some(op) => master_cycles::of(op, &self.mode(), self.operand.as_deref(), self.m16, self.x16, taken, code),
            None => master_cycles::Range::of(0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LLabel {
    /// Label name; empty string for an unnamed label (`:`).
    pub name: String,
    /// The line as written (defaults to `name + ":"` if constructed from the name).
    pub text: String,
}

impl LLabel {
    pub fn unnamed(&self) -> bool {
        self.name.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectiveKind {
    Blank,
    Comment,
    Note,
    Equate,
    Segment,
    Proc,
    EndProc,
    Dbg,
    P816,
    Smart,
    A8,
    A16,
    I8,
    I16,
    Import,
    ImportZp,
    Export,
    ExportZp,
    Global,
    Byte,
    Word,
    Res,
}

impl DirectiveKind {
    /// Which kind matches a ca65 directive name (case-insensitive), mirroring
    /// `dampf.lir.LDirective.Kind.of`: only kinds that correspond to a ca65 `.name` directive
    /// (i.e. above `Equate` in the Java enum order).
    pub fn from_ca65_name(name: &str) -> Option<Self> {
        let all = [
            Self::Segment,
            Self::Proc,
            Self::EndProc,
            Self::Dbg,
            Self::P816,
            Self::Smart,
            Self::A8,
            Self::A16,
            Self::I8,
            Self::I16,
            Self::Import,
            Self::ImportZp,
            Self::Export,
            Self::ExportZp,
            Self::Global,
            Self::Byte,
            Self::Word,
            Self::Res,
        ];
        all.into_iter().find(|k| k.java_name_lower().eq_ignore_ascii_case(name))
    }

    fn java_name_lower(self) -> &'static str {
        // Matches `Java Enum.name()` (ASCII), case-folded to lower, for `equalsIgnoreCase`.
        match self {
            Self::Blank => "blank",
            Self::Comment => "comment",
            Self::Note => "note",
            Self::Equate => "equate",
            Self::Segment => "segment",
            Self::Proc => "proc",
            Self::EndProc => "endproc",
            Self::Dbg => "dbg",
            Self::P816 => "p816",
            Self::Smart => "smart",
            Self::A8 => "a8",
            Self::A16 => "a16",
            Self::I8 => "i8",
            Self::I16 => "i16",
            Self::Import => "import",
            Self::ImportZp => "importzp",
            Self::Export => "export",
            Self::ExportZp => "exportzp",
            Self::Global => "global",
            Self::Byte => "byte",
            Self::Word => "word",
            Self::Res => "res",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LDirective {
    pub kind: DirectiveKind,
    pub label: Option<String>,
    pub args: Vec<String>,
    pub comment: Option<String>,
    /// The line as written; the printer emits this verbatim.
    pub text: String,
}

impl LDirective {
    /// The sentinel blank line (`""` text, `Blank` kind).
    pub fn blank_line() -> Self {
        Self { kind: DirectiveKind::Blank, label: None, args: Vec::new(), comment: None, text: String::new() }
    }

    /// The labels the entries of a jump table go to: a `.word` of `.loword(label)` entries.
    pub fn table_entries(&self) -> Vec<String> {
        if self.kind != DirectiveKind::Word {
            return Vec::new();
        }
        self.args.iter().filter_map(|a| {
            if a.starts_with(".loword(") && a.ends_with(')') {
                Some(a[".loword(".len()..a.len() - 1].trim().to_string())
            } else {
                None
            }
        }).collect()
    }
}

/// A C source line header: `"; file.c:12   text"` optionally followed by a cost bracket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LSourceLine {
    pub text: String,
    pub cycles: Option<Cycles>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cycles {
    pub best: u32,
    pub worst: u32,
    pub calls: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LFunction {
    pub proc: LDirective,
    pub endproc: Option<LDirective>,
    pub blocks: Vec<LBlock>,
}

impl LFunction {
    pub fn name(&self) -> &str {
        self.proc.args.first().map(String::as_str).unwrap_or("")
    }

    /// The block whose leading label is `label`, or `None`.
    pub fn block(&self, label: &str) -> Option<&LBlock> {
        self.blocks.iter().find(|b| b.label().map(|l| l.name == label).unwrap_or(false))
    }

    /// The labels the entries of a jump table of this function go to, in the order of the table
    /// (one per entry, so a label may come more than once); empty if there is no such table.
    pub fn table_targets(&self, table: &str) -> Vec<String> {
        let Some(b) = self.block(table) else { return Vec::new(); };
        let mut out = Vec::new();
        for i in &b.items {
            if let LItem::Directive(d) = i {
                out.extend(d.table_entries());
            }
        }
        out
    }
}


#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LBlock {
    pub items: Vec<LItem>,
}

impl LBlock {
    /// The last instruction in the block, or `None`.
    pub fn last_instr(&self) -> Option<&LInstr> {
        self.items.iter().rev().find_map(|i| if let LItem::Instr(ins) = i { Some(ins) } else { None })
    }

    /// Whether the block has at least one instruction.
    pub fn has_code(&self) -> bool {
        self.items.iter().any(|i| matches!(i, LItem::Instr(_)))
    }

    /// The label the block starts with (through leading comments/directives), or `None`.
    pub fn label(&self) -> Option<&LLabel> {
        for i in &self.items {
            match i {
                LItem::Label(l) => return Some(l),
                LItem::Instr(_) => return None,
                _ => continue,
            }
        }
        None
    }
}

/// Builds an `LUnit` line by line. `.proc` opens a function, `.endproc` closes it, and in
/// between the lines are cut into basic blocks the same way `dampf.lir.LFunction.append` does.
#[derive(Debug, Default)]
pub struct Builder {
    items: Vec<LItem>,
    /// Index into `items` while a function is open (between `.proc` and `.endproc`).
    open_function: Option<usize>,
    /// Inside a function: whether the last block is still open for more items (false after a
    /// branch, jump, or return; the next line starts a new block).
    open_block: bool,
}

impl Builder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a `.proc` has been added that is not yet closed by `.endproc`.
    pub fn in_function(&self) -> bool {
        self.open_function.is_some()
    }

    pub fn add(&mut self, item: LItem) -> Result<(), String> {
        if let Some(idx) = self.open_function {
            match item {
                LItem::Directive(d) if d.kind == DirectiveKind::EndProc => {
                    let LItem::Function(f) = &mut self.items[idx] else { unreachable!() };
                    f.endproc = Some(d);
                    self.open_function = None;
                    self.open_block = false;
                    Ok(())
                }
                LItem::Directive(d) if d.kind == DirectiveKind::Proc => {
                    let LItem::Function(f) = &self.items[idx] else { unreachable!() };
                    Err(format!(".proc inside .proc {}", f.name()))
                }
                LItem::Function(_) => {
                    let LItem::Function(f) = &self.items[idx] else { unreachable!() };
                    Err(format!("a function inside .proc {}", f.name()))
                }
                other => {
                    let LItem::Function(f) = &mut self.items[idx] else { unreachable!() };
                    append_into_function(f, &mut self.open_block, other);
                    Ok(())
                }
            }
        } else {
            match item {
                LItem::Directive(d) if d.kind == DirectiveKind::Proc => {
                    let f = LFunction { proc: d, endproc: None, blocks: Vec::new() };
                    self.open_function = Some(self.items.len());
                    self.open_block = false;
                    self.items.push(LItem::Function(f));
                    Ok(())
                }
                LItem::Instr(ref ins) => Err(format!("an instruction outside .proc: {}", ins.mnemonic)),
                other => {
                    self.items.push(other);
                    Ok(())
                }
            }
        }
    }

    pub fn finish(self) -> Result<LUnit, String> {
        if let Some(idx) = self.open_function {
            let LItem::Function(f) = &self.items[idx] else { unreachable!() };
            return Err(format!("unclosed .proc {}", f.name()));
        }
        Ok(LUnit { items: self.items })
    }
}

fn append_into_function(f: &mut LFunction, open_block: &mut bool, item: LItem) {
    match &item {
        LItem::Label(_) => {
            let fresh = match f.blocks.last() {
                None => true,
                Some(b) => b.has_code() || b.label().is_some(),
            };
            if fresh {
                f.blocks.push(LBlock::default());
            }
            *open_block = true;
            f.blocks.last_mut().unwrap().items.push(item);
        }
        LItem::Instr(ins) => {
            if !*open_block {
                f.blocks.push(LBlock::default());
            }
            let ends = instr_ends_block(ins);
            f.blocks.last_mut().unwrap().items.push(item);
            *open_block = !ends;
        }
        _ => {
            if !*open_block {
                f.blocks.push(LBlock::default());
                *open_block = true;
            }
            f.blocks.last_mut().unwrap().items.push(item);
        }
    }
}

/// A parsed LIR unit: the top-level items, with `.proc`/`.endproc` folded into [`LFunction`]s.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LUnit {
    pub items: Vec<LItem>,
}

impl LUnit {
    /// All functions in the unit, in order.
    pub fn functions(&self) -> impl Iterator<Item = &LFunction> {
        self.items.iter().filter_map(|i| if let LItem::Function(f) = i { Some(f) } else { None })
    }
}

/// Whether an instruction ends its basic block (conditional branch, unconditional jump, or return).
pub fn instr_ends_block(in_: &LInstr) -> bool {
    is_conditional_branch(&in_.mnemonic) || is_jump(&in_.mnemonic) || is_return(&in_.mnemonic)
}

fn is_conditional_branch(mn: &str) -> bool {
    matches!(mn, "beq" | "bne" | "bcc" | "bcs" | "bmi" | "bpl" | "bvc" | "bvs")
}

fn is_jump(mn: &str) -> bool {
    matches!(mn, "bra" | "brl" | "jmp" | "jml")
}

fn is_return(mn: &str) -> bool {
    matches!(mn, "rtl" | "rts" | "rti")
}
