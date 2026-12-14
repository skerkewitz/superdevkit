//! The `ObjectFile` produced by the assembler and consumed by the linker. Ported from
//! `dampf.asm.ObjectFile` (~100 Java LOC). Keeps only what the slice-2 pipeline needs for a
//! byte-identical `.sfc`: sections with bytes and fixups, symbols, imports/exports, and the
//! `.proc` list. The lines, files and procedures are for the debug file ([`crate::asm::dbg_writer`]);
//! the ROM's bytes do not need them.
//!
//! Collections preserve insertion order (as Java's `LinkedHashMap` does) via `Vec` + a
//! `HashMap<String, usize>` for name-based lookup.

use crate::asm::expr::Expr;
use dampfr_frontend::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixupKind {
    /// The value's low bytes; must fit unless the expression truncates.
    Value,
    /// A relative branch: the distance from the end of the instruction (size 1 or 2).
    Relative,
}

#[derive(Debug, Clone)]
pub struct Fixup {
    pub offset: usize,
    pub size: usize,
    pub kind: FixupKind,
    pub expr: Expr,
    pub where_: String,
}

#[derive(Debug, Default)]
pub struct Section {
    pub name: String,
    pub bytes: Vec<u8>,
    pub fixups: Vec<Fixup>,
    /// Bytes reserved without contents (`.res` in BSS-like segments).
    pub reserved: usize,
}

impl Section {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), bytes: Vec::new(), fixups: Vec::new(), reserved: 0 }
    }

    pub fn size(&self) -> usize { self.bytes.len() + self.reserved }

    pub fn emit(&mut self, b: i64) -> Result<(), String> {
        if self.reserved > 0 {
            return Err(format!("data after .res without contents in {}", self.name));
        }
        self.bytes.push((b & 0xFF) as u8);
        Ok(())
    }
}

/// A symbol: a label (`section` is Some, `offset` the byte within it) or an equate
/// (`section` is None, `value` is Some).
#[derive(Debug, Clone)]
pub struct Symbol {
    pub name: String,
    pub section: Option<String>,
    pub offset: usize,
    pub value: Option<Expr>,
    pub zeropage: bool,
}

impl Symbol {
    pub fn is_label(&self) -> bool { self.section.is_some() }
}

/// A `.proc` entry (name, section, start offset, byte count — filled at `.endproc`).
#[derive(Debug, Clone)]
pub struct Proc {
    pub name: String,
    pub section: String,
    pub offset: usize,
    pub size: usize,
}

/// The bytes one line of the file made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsmLine {
    pub line: usize,
    pub section: String,
    pub offset: usize,
    pub size: usize,
}

/// The bytes a line of the C source made (from `.dbg line`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CLine {
    pub file: String,
    pub line: usize,
    pub bytes: AsmLine,
}

/// A file from `.dbg file`, with its size and the time of its last change (seconds).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbgFile {
    pub name: String,
    pub size: u64,
    pub mtime: u64,
}

/// Insertion-order preserving set of strings with O(1) membership test.
#[derive(Debug, Default, Clone)]
pub struct OrderedSet {
    pub items: Vec<String>,
    index: HashMap<String, usize>,
}

impl OrderedSet {
    pub fn insert(&mut self, s: impl Into<String>) -> bool {
        let s = s.into();
        if self.index.contains_key(&s) { return false; }
        self.index.insert(s.clone(), self.items.len());
        self.items.push(s);
        true
    }

    pub fn contains(&self, s: &str) -> bool { self.index.contains_key(s) }
    pub fn iter(&self) -> std::slice::Iter<'_, String> { self.items.iter() }
    pub fn len(&self) -> usize { self.items.len() }
    pub fn is_empty(&self) -> bool { self.items.is_empty() }
}

#[derive(Debug, Default)]
pub struct ObjectFile {
    pub name: String,
    pub sections: Vec<Section>,
    section_index: HashMap<String, usize>,
    pub symbols: Vec<Symbol>,
    symbol_index: HashMap<String, usize>,
    pub exports: OrderedSet,
    pub imports: OrderedSet,
    pub procs: Vec<Proc>,
    pub asm_lines: Vec<AsmLine>,
    pub c_lines: Vec<CLine>,
    pub dbg_files: Vec<DbgFile>,
    /// Line number where each symbol is defined.
    pub def_line: HashMap<String, usize>,
}

impl ObjectFile {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), ..Self::default() }
    }

    pub fn section_mut(&mut self, name: &str) -> &mut Section {
        if let Some(&i) = self.section_index.get(name) {
            return &mut self.sections[i];
        }
        let i = self.sections.len();
        self.sections.push(Section::new(name));
        self.section_index.insert(name.to_string(), i);
        &mut self.sections[i]
    }

    pub fn section(&self, name: &str) -> Option<&Section> {
        self.section_index.get(name).map(|&i| &self.sections[i])
    }

    pub fn has_section(&self, name: &str) -> bool { self.section_index.contains_key(name) }

    pub fn add_symbol(&mut self, sym: Symbol) -> Result<(), String> {
        if self.symbol_index.contains_key(&sym.name) {
            return Err(format!("'{}' is defined twice", sym.name));
        }
        self.symbol_index.insert(sym.name.clone(), self.symbols.len());
        self.symbols.push(sym);
        Ok(())
    }

    pub fn symbol(&self, name: &str) -> Option<&Symbol> {
        self.symbol_index.get(name).map(|&i| &self.symbols[i])
    }

    pub fn has_symbol(&self, name: &str) -> bool { self.symbol_index.contains_key(name) }

    /// Replaces an existing symbol's value (used when `finish()` canonicalises expressions).
    pub fn update_symbol_value(&mut self, name: &str, value: Option<Expr>) {
        if let Some(&i) = self.symbol_index.get(name) {
            self.symbols[i].value = value;
        }
    }
}
