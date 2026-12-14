//! Rust port of `dampf.lir`: the LIR data model, its text parser (`parser`) and its text
//! printer (`printer`). Matches `dampf.lir.LPrinter`'s output byte-for-byte: slice-3a plugs the
//! `target::cycles65816` + `target::master_cycles` tables into the printer so the cycle column is
//! computed from the opcode (as Java does, not passed through as opaque text).
//!
//! [`LMark`] (a copy without code) exists from selection until the places have their addresses;
//! [`LFunction::drop_marks`] takes it out before the LIR passes, so no printed line maps to it.
//! Java's `LCopy` is not modelled: a φ copy is a pair of instructions, see [`LInstr::from_copy`].

pub mod block_moves;
mod instr;
pub mod layout;
pub mod liveness;
mod name;
pub mod operand;
pub mod parser;
pub mod passes;
pub mod place_check;
pub mod printer;
pub mod reg_contents;

use std::rc::Rc;

use dampfr_frontend::collections::HashMap;

pub use instr::{LInstr, Text};
pub use name::Name;
pub use operand::{Acc, Imm, Index, Label, LOperand, Mem, Owner, Raw, Width, FRAME};

/// One line of printed LIR: an instruction, a label, a directive/comment/blank line, or the
/// header of a C source line; at the top level of a unit also a whole function. A [`LMark`] is
/// the one item that is never printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LItem {
    Instr(LInstr),
    Label(Rc<LLabel>),
    Directive(Rc<LDirective>),
    SourceLine(Rc<LSourceLine>),
    Function(Box<LFunction>),
    Mark(Rc<LMark>),
}

// The passes copy blocks and functions all the time: a line is two words, and a copy of it shares what it says.
const _: () = assert!(size_of::<LItem>() == 16);

impl LItem {
    pub fn label(l: LLabel) -> Self {
        LItem::Label(Rc::new(l))
    }

    pub fn directive(d: LDirective) -> Self {
        LItem::Directive(Rc::new(d))
    }

    pub fn source_line(l: LSourceLine) -> Self {
        LItem::SourceLine(Rc::new(l))
    }

    pub fn mark(m: LMark) -> Self {
        LItem::Mark(Rc::new(m))
    }

    pub fn function(f: LFunction) -> Self {
        LItem::Function(Box::new(f))
    }
}

/// A copy between two frame places that share their address, so it has no code: a value stepped in
/// the place of the one it steps (`inc p`), the bank word of a pointer sum kept in its base's
/// place. [`crate::backend::place_colouring::analyse`] puts the places of each copy into one
/// group; without the mark the two are coloured apart and the step works on a place nobody wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LMark {
    pub copies: Vec<MarkCopy>,
}

/// `bytes` bytes of `from`'s place are now `to`'s, each from the byte its owner names on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkCopy {
    pub to: Owner,
    pub from: Owner,
    pub bytes: i32,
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

    /// Whether the directive only explains (blank lines or comments) and means nothing to the assembler.
    pub fn trivia(&self) -> bool {
        matches!(self.kind, DirectiveKind::Blank | DirectiveKind::Comment | DirectiveKind::Note)
    }

    /// Whether the directive puts data into the segment (`.byte`, `.word`, `.res`).
    pub fn data(&self) -> bool {
        matches!(self.kind, DirectiveKind::Byte | DirectiveKind::Word | DirectiveKind::Res)
    }

    /// The bytes of data this directive puts into the segment (as dampf writes them: numbers and
    /// expressions; no strings).
    pub fn data_bytes(&self) -> u32 {
        match self.kind {
            DirectiveKind::Byte => self.args.len() as u32,
            DirectiveKind::Word => 2 * self.args.len() as u32,
            DirectiveKind::Res => self.args.first().map(|a| {
                let s = a.trim().trim_start_matches('$');
                if let Some(h) = a.strip_prefix('$') {
                    u32::from_str_radix(h, 16).unwrap_or(0)
                } else {
                    s.parse::<u32>().unwrap_or(0)
                }
            }).unwrap_or(0),
            _ => 0,
        }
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
    pub proc: Rc<LDirective>,
    pub endproc: Option<Rc<LDirective>>,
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

    /// Index (into `blocks`) of the block whose leading label is `label`, or `None`.
    pub fn block_index(&self, label: &str) -> Option<usize> {
        self.blocks.iter().position(|b| b.label().map(|l| l.name == label).unwrap_or(false))
    }

    /// All lines in layout order (flat view of every block's items).
    pub fn items(&self) -> Vec<LItem> {
        let mut out = Vec::new();
        for b in &self.blocks {
            out.extend(b.items.iter().cloned());
        }
        out
    }

    /// All instructions in layout order.
    pub fn instrs(&self) -> Vec<LInstr> {
        let mut out = Vec::new();
        for b in &self.blocks {
            for i in &b.items {
                if let LItem::Instr(in_) = i {
                    out.push(in_.clone());
                }
            }
        }
        out
    }

    /// Takes the marks out (Java's `rebuild` without the `LMark`s): once the places have their
    /// addresses they have said what they are for, and the LIR passes see only code.
    pub fn drop_marks(&mut self) {
        let items = self.items().into_iter().filter(|it| !matches!(it, LItem::Mark(_))).collect();
        self.rebuild(items);
    }

    /// Replaces the code with these lines, cut into blocks again (like `dampf.lir.LFunction.rebuild`).
    pub fn rebuild(&mut self, items: Vec<LItem>) {
        self.blocks.clear();
        let mut open: Option<usize> = None;
        for item in items {
            append_into(self, &mut open, item);
        }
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

    /// Successor block indices for every block, matching `dampf.lir.LFunction.link()`.
    ///
    /// Returns, for each block in `blocks`, the vec of successor block indices. A block falls
    /// through to the next one if its last instruction does (or it has no code and is not a
    /// data block). A branch/jump target maps to the index of the named block, if present.
    ///
    /// It is computed at every call: who asks more than once for the same code keeps it.
    pub fn successors(&self) -> Vec<Vec<usize>> {
        let mut named: HashMap<&str, usize> = HashMap::default();
        for (k, b) in self.blocks.iter().enumerate() {
            if let Some(l) = b.label().filter(|l| !l.unnamed()) {
                named.insert(&l.name, k);
            }
        }
        self.blocks.iter().enumerate().map(|(k, b)| {
            let last = b.last();
            let mut s = Vec::with_capacity(2);
            let mut add = |t: usize| if !s.contains(&t) { s.push(t) };
            if let Some(l) = last {
                if let Some(t) = l.target().and_then(|t| resolve_target(self, k, t, &named)) {
                    add(t);
                }
                if let Some(table) = l.table_label() {
                    self.table_targets(&table).iter().filter_map(|t| named.get(t.as_str())).for_each(|&t| add(t));
                }
            }
            if k + 1 < self.blocks.len() && last.is_none_or(LInstr::falls_through) && !b.is_data() {
                add(k + 1);
            }
            s
        }).collect()
    }

    /// Predecessor block indices for every block, the reverse of `successors`.
    pub fn predecessors(successors: &[Vec<usize>]) -> Vec<Vec<usize>> {
        let mut out = vec![Vec::new(); successors.len()];
        for (b, to) in successors.iter().enumerate() {
            to.iter().for_each(|&t| out[t].push(b));
        }
        out
    }
}

/// Resolve the block a branch target names. `target` is the operand text of the branch
/// instruction at block `from`. Unnamed-label references (`:+`, `:-`) are not currently produced
/// by the Rust codegen, but we handle them to match Java's `target(k, target, named)`.
fn resolve_target(f: &LFunction, from: usize, target: &str, named: &HashMap<&str, usize>) -> Option<usize> {
    if target.len() > 1 && target.starts_with(':') && target[1..].chars().all(|c| c == '+' || c == '-') {
        let n = target.len() - 1;
        let step: i32 = if target.chars().nth(1) == Some('+') { 1 } else { -1 };
        let mut j: i32 = if step > 0 { from as i32 + 1 } else { from as i32 };
        let mut count = 0;
        while j >= 0 && (j as usize) < f.blocks.len() {
            let b = &f.blocks[j as usize];
            if let Some(l) = b.label() {
                if l.unnamed() {
                    count += 1;
                    if count == n {
                        return Some(j as usize);
                    }
                }
            }
            j += step;
        }
        return None;
    }
    named.get(target).copied()
}

/// Append one item into `f`'s last block, matching `dampf.lir.LFunction.append`. Used by `rebuild`.
fn append_into(f: &mut LFunction, _open: &mut Option<usize>, item: LItem) {
    match &item {
        LItem::Label(_) => {
            let fresh = match f.blocks.last() {
                None => true,
                Some(b) => b.ends_at_label(),
            };
            if fresh {
                f.blocks.push(LBlock::default());
            }
            f.blocks.last_mut().unwrap().items.push(item);
        }
        LItem::Instr(in_) => {
            let ends = in_.ends_block();
            if f.blocks.is_empty() {
                f.blocks.push(LBlock::default());
            } else {
                let last_block = f.blocks.last().unwrap();
                let open_already = match last_block.items.last() {
                    None => true,
                    Some(LItem::Instr(prev)) => !prev.ends_block(),
                    _ => true,
                };
                if !open_already {
                    f.blocks.push(LBlock::default());
                }
            }
            f.blocks.last_mut().unwrap().items.push(item);
            let _ = ends;
        }
        _ => {
            if f.blocks.is_empty() {
                f.blocks.push(LBlock::default());
            } else {
                let last_block = f.blocks.last().unwrap();
                let open_already = match last_block.items.last() {
                    None => true,
                    Some(LItem::Instr(prev)) => !prev.ends_block(),
                    _ => true,
                };
                if !open_already {
                    f.blocks.push(LBlock::default());
                }
            }
            f.blocks.last_mut().unwrap().items.push(item);
        }
    }
}


#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LBlock {
    pub items: Vec<LItem>,
}

impl LBlock {
    /// The last instruction in the block, or `None`. Alias [`last`](Self::last) matches Java.
    pub fn last_instr(&self) -> Option<&LInstr> {
        self.items.iter().rev().find_map(|i| if let LItem::Instr(ins) = i { Some(ins) } else { None })
    }

    /// The last instruction in the block, or `None` (same as [`last_instr`](Self::last_instr)).
    pub fn last(&self) -> Option<&LInstr> { self.last_instr() }

    /// Whether the block has at least one instruction.
    pub fn has_code(&self) -> bool {
        self.items.iter().any(|i| matches!(i, LItem::Instr(_)))
    }

    /// Whether a label after its items starts a new block: they have code, or a copy without code,
    /// which only this way in makes.
    pub fn ends_at_label(&self) -> bool {
        self.label().is_some() || self.has_code() || self.items.iter().any(|i| matches!(i, LItem::Mark(_)))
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

    /// The instructions of the block, in order.
    pub fn code(&self) -> impl DoubleEndedIterator<Item = &LInstr> {
        self.items.iter().filter_map(|i| if let LItem::Instr(in_) = i { Some(in_) } else { None })
    }

    /// All instructions in the block, in order.
    pub fn instrs(&self) -> Vec<&LInstr> {
        self.code().collect()
    }

    /// A block of data without code (a jump table of a `switch`): control never enters it.
    pub fn is_data(&self) -> bool {
        if self.has_code() { return false; }
        self.items.iter().any(|i| matches!(i, LItem::Directive(d) if d.data()))
    }

    /// Bytes this block takes in the ROM (its instructions and its data).
    pub fn bytes(&self) -> u32 {
        let mut n = 0;
        for i in &self.items {
            match i {
                LItem::Instr(in_) => n += in_.length(),
                LItem::Directive(d) => n += d.data_bytes(),
                _ => {}
            }
        }
        n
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
                    self.items.push(LItem::function(f));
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
                Some(b) => b.ends_at_label(),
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
        self.items.iter().filter_map(|i| if let LItem::Function(f) = i { Some(&**f) } else { None })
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
