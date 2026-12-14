//! Assembles ca65 source (the subset dampf writes and its runtime uses) into an
//! [`ObjectFile`]. Ported from `dampf.asm.Assembler` (~584 Java LOC).
//!
//! Like ca65 it works in one pass. An operand's size is chosen when the line is read:
//! by its prefix (`z:` direct page, `a:` absolute, `f:` long), else by what is known of
//! its symbols at that line. Every value that needs a symbol is filled in by the linker.

use crate::asm::expr::{self, Expr};
use crate::asm::obj::{AsmLine, CLine, DbgFile, Fixup, FixupKind, ObjectFile, Proc, Section, Symbol};
use crate::asm::opcodes;
use crate::lir::{self, DirectiveKind, LDirective, LInstr, LItem};
use dampfr_frontend::collections::HashSet;

const INDEX_IMMEDIATE: &[&str] = &["ldx", "ldy", "cpx", "cpy"];
const BYTE_IMMEDIATE: &[&str] = &["rep", "sep", "brk", "cop", "wdm"];

/// Assemble `source` (name used only in error messages and symbol-definition locations).
/// `defines` are the `-D` symbols for `.if`/`.else`/`.endif`.
pub fn assemble(name: &str, source: &str, defines: &[(&str, i64)]) -> Result<ObjectFile, String> {
    let mut a = Assembler::new(name, defines);
    a.run(source)?;
    Ok(a.obj)
}

struct Assembler<'a> {
    obj: ObjectFile,
    defines: &'a [(&'a str, i64)],
    current_section: Option<String>,
    scopes: Vec<String>,
    cheap_scope: String,
    unnamed: usize,
    a16: bool,
    i16: bool,
    zeropage: HashSet<String>,
    defined: HashSet<String>,
    globals: Vec<String>,
    proc_starts: Vec<Proc>,
    line_number: usize,
    /// The C file and line of the last `.dbg line`.
    c_line: Option<(String, usize)>,
}

impl<'a> Assembler<'a> {
    fn new(name: &str, defines: &'a [(&'a str, i64)]) -> Self {
        Self {
            obj: ObjectFile::new(name),
            defines,
            current_section: None,
            scopes: Vec::new(),
            cheap_scope: String::new(),
            unnamed: 0,
            a16: true,
            i16: true,
            zeropage: HashSet::default(),
            defined: HashSet::default(),
            globals: Vec::new(),
            proc_starts: Vec::new(),
            line_number: 0,
            c_line: None,
        }
    }

    fn run(&mut self, source: &str) -> Result<(), String> {
        // like ca65's -D: each one becomes a symbol of the file.
        for &(n, v) in self.defines {
            self.define(Symbol {
                name: n.to_string(), section: None, offset: 0,
                value: Some(Expr::Num(v)), zeropage: (0..0x100).contains(&v),
            })?;
        }
        // per .if: (taking-now, taken-already)
        let mut conditions: Vec<[bool; 2]> = Vec::new();
        for raw in source.split('\n') {
            self.line_number += 1;
            let before = self.current_section.clone();
            let start = self.current_size();
            self.source_line(raw, &mut conditions)
                .map_err(|e| format!("{}:{}: {e} ({})", self.obj.name, self.line_number, raw.trim()))?;
            let size = self.current_size();
            if let Some(section) = before.filter(|s| Some(s) == self.current_section.as_ref() && size > start) {
                self.bytes_of_line(AsmLine { line: self.line_number, section, offset: start, size: size - start });
            }
        }
        if let Some(scope) = self.scopes.last() {
            return Err(format!("{}: .proc {scope} without .endproc", self.obj.name));
        }
        self.finish()
    }

    /// How many bytes the current segment has, 0 before the first one.
    fn current_size(&self) -> usize {
        self.current_section.as_ref().and_then(|s| self.obj.section(s)).map_or(0, Section::size)
    }

    fn bytes_of_line(&mut self, bytes: AsmLine) {
        if let Some((file, line)) = &self.c_line {
            // as with ca65: the C line holds for all bytes until the next .dbg line, data too
            self.obj.c_lines.push(CLine { file: file.clone(), line: *line, bytes: bytes.clone() });
        }
        self.obj.asm_lines.push(bytes);
    }

    /// One line of the source. An error says what is wrong, without the place.
    fn source_line(&mut self, raw: &str, conditions: &mut Vec<[bool; 2]>) -> Result<(), String> {
        let text = strip_trailing(&raw.replace('\t', "        "));
        let code_text = strip_comment(&text);
        let code = code_text.trim();
        // .if / .else / .endif
        if code.starts_with(".if ") || code.starts_with(".if\t") {
            let outer = conditions.iter().all(|c| c[0]);
            let v = outer && self.evaluate_if(code[3..].trim())?;
            conditions.push([v, v]);
            return Ok(());
        }
        if code == ".else" {
            let outer = conditions.iter().rev().skip(1).all(|c| c[0]);
            let c = conditions.last_mut().ok_or(".else without .if")?;
            c[0] = outer && !c[1];
            return Ok(());
        }
        if code == ".endif" {
            conditions.pop().ok_or(".endif without .if")?;
            return Ok(());
        }
        if !conditions.iter().all(|c| c[0]) {
            return Ok(());
        }
        // Split a `label: instr` line into two LItems via the LIR parser.
        if let Some((lbl, rest)) = split_label_and_code(code) {
            self.process_item(lir::parser::line(&format!("{lbl}:"), self.a16)?)?;
            self.process_item(lir::parser::line(&format!("        {rest}"), self.a16)?)
        } else {
            self.process_item(lir::parser::line(&text, self.a16)?)
        }
    }

    fn evaluate_if(&self, text: &str) -> Result<bool, String> {
        let e = expr::parse(text)?;
        let v = e.eval(&mut |n| self.defines.iter().find(|(d, _)| *d == n).map(|(_, v)| *v));
        match v {
            Some(v) => Ok(v != 0),
            None => Err(format!(".if needs a value known from -D: {text}")),
        }
    }

    fn process_item(&mut self, item: LItem) -> Result<(), String> {
        match item {
            LItem::Label(l) => self.label(&l.name),
            LItem::Instr(ins) => self.encode(&ins),
            LItem::Directive(d) => self.directive(&d),
            // LIR source-line markers / blank lines / comments are ignored for byte output.
            LItem::SourceLine(_) => Ok(()),
            LItem::Function(_) => Err("function item not allowed in assembler input".to_string()),
            LItem::Mark(_) => Err("a mark is taken out before the code is assembled".to_string()),
        }
    }

    fn scope_prefix(&self) -> String {
        if self.scopes.is_empty() { String::new() }
        else {
            // Vec::push is to the back, so natural iteration already goes outer-to-inner
            // (Java uses an ArrayDeque pushed at the front and reversed, same final order).
            let mut parts: Vec<&str> = self.scopes.iter().map(|s| s.as_str()).collect();
            parts.push("");
            parts.join("::")
        }
    }

    fn current(&mut self) -> &mut Section {
        if self.current_section.is_none() {
            self.current_section = Some("CODE".to_string());
        }
        let name = self.current_section.clone().unwrap();
        self.obj.section_mut(&name)
    }

    fn current_name(&self) -> String {
        self.current_section.clone().unwrap_or_else(|| "CODE".to_string())
    }

    fn label(&mut self, name: &str) -> Result<(), String> {
        let section_name = self.current_name();
        let s = self.current();
        let section = s.name.clone();
        let offset = s.size();
        let full;
        if name.is_empty() {
            full = format!(":{}", self.unnamed);
            self.unnamed += 1;
        } else if name.starts_with('@') {
            full = format!("{}::{}", self.cheap_scope, name);
        } else {
            full = format!("{}{}", self.scope_prefix(), name);
            self.cheap_scope = full.clone();
        }
        let zp = section_name == "ZEROPAGE";
        self.define(Symbol { name: full, section: Some(section), offset, value: None, zeropage: zp })
    }

    fn define(&mut self, sym: Symbol) -> Result<(), String> {
        if self.obj.has_symbol(&sym.name) {
            return Err(format!("'{}' is defined twice", sym.name));
        }
        let name = sym.name.clone();
        let zp = sym.zeropage;
        self.obj.add_symbol(sym)?;
        self.obj.def_line.insert(name.clone(), self.line_number);
        self.defined.insert(name.clone());
        if zp {
            self.zeropage.insert(name);
        }
        Ok(())
    }

    fn directive(&mut self, d: &LDirective) -> Result<(), String> {
        if let Some(lbl) = &d.label {
            if d.kind != DirectiveKind::Equate {
                self.label(lbl)?;
            }
        }
        match d.kind {
            DirectiveKind::Blank | DirectiveKind::Comment | DirectiveKind::Note | DirectiveKind::P816 => {}
            DirectiveKind::Smart => {
                if d.args != ["off"] {
                    return Err("only .smart off is supported".to_string());
                }
            }
            DirectiveKind::A8 => self.a16 = false,
            DirectiveKind::A16 => self.a16 = true,
            DirectiveKind::I8 => self.i16 = false,
            DirectiveKind::I16 => self.i16 = true,
            DirectiveKind::Segment => {
                let name = unquote(d.args.first().ok_or(".segment needs a name")?)?;
                self.current_section = Some(name);
            }
            DirectiveKind::Proc => {
                let name = d.args.first().ok_or(".proc needs a name")?.clone();
                self.label(&name)?;
                let full = format!("{}{}", self.scope_prefix(), name);
                let section = self.current_name();
                let offset = {
                    let s = self.current();
                    s.size()
                };
                self.proc_starts.push(Proc { name: full, section, offset, size: 0 });
                self.scopes.push(name);
            }
            DirectiveKind::EndProc => {
                if self.scopes.is_empty() {
                    return Err(".endproc without .proc".to_string());
                }
                self.scopes.pop();
                let p = self.proc_starts.pop().unwrap();
                let end_size = {
                    let s = self.current();
                    s.size()
                };
                let size = end_size.saturating_sub(p.offset);
                let name = p.name.clone();
                self.obj.procs.push(Proc { name: name.clone(), section: p.section, offset: p.offset, size });
                self.cheap_scope = name;
            }
            DirectiveKind::Equate => {
                let arg = d.args.first().ok_or("equate needs a value")?;
                let parsed = expr::parse(arg)?;
                let resolved = self.resolve_later(parsed);
                let addr_size = self.address_size(&expr::parse(arg)?);
                let full = format!("{}{}", self.scope_prefix(), d.label.as_deref().unwrap_or(""));
                self.define(Symbol { name: full, section: None, offset: 0, value: Some(resolved), zeropage: addr_size == 1 })?;
            }
            DirectiveKind::Import | DirectiveKind::ImportZp => {
                for n in &d.args {
                    self.obj.imports.insert(n.clone());
                    if d.kind == DirectiveKind::ImportZp {
                        self.zeropage.insert(n.clone());
                    }
                }
            }
            DirectiveKind::Export | DirectiveKind::ExportZp => {
                for n in &d.args {
                    self.obj.exports.insert(n.clone());
                }
            }
            DirectiveKind::Global => {
                for n in &d.args {
                    self.globals.push(n.clone());
                }
            }
            DirectiveKind::Byte => {
                let args = d.args.clone();
                for a in &args {
                    if a.starts_with('"') {
                        let s = unquote(a)?;
                        for c in s.encode_utf16() {   // a character's low byte, as in Java
                            self.current().emit(c as i64)?;
                        }
                    } else {
                        self.value(expr::parse(a)?, 1, "byte")?;
                    }
                }
            }
            DirectiveKind::Word => {
                let args = d.args.clone();
                for a in &args {
                    self.value(expr::parse(a)?, 2, "word")?;
                }
            }
            DirectiveKind::Res => {
                let n = expr::parse(d.args.first().ok_or(".res needs a number")?)?
                    .eval(&mut |_| None)
                    .ok_or(".res needs a number")?;
                let fill = if d.args.len() > 1 {
                    expr::parse(&d.args[1])?.eval(&mut |_| None)
                } else { None };
                let n = usize::try_from(n).map_err(|_| ".res needs a number")?;
                let section_name = self.current_name();
                let writes_nothing = writes_nothing(&section_name);
                let s = self.current();
                if fill.is_none() && writes_nothing {
                    s.reserved += n;
                } else {
                    let v = fill.unwrap_or(0);
                    for _ in 0..n {
                        s.emit(v)?;
                    }
                }
            }
            DirectiveKind::Dbg => {
                // `.dbg func` and `.dbg sym` come only from dampf's naive code generator, which is not
                // ported: the debug file has no C functions and static variables.
                let arg = |i: usize| d.args.get(i).map_or("", String::as_str);
                let number = |i: usize| arg(i).parse::<u64>().map_err(|_| format!(".dbg {} needs a number", arg(0)));
                match arg(0) {
                    "file" => {
                        let file = DbgFile { name: unquote(arg(1))?, size: number(2)?, mtime: number(3)? };
                        match self.obj.dbg_files.iter_mut().find(|f| f.name == file.name) {
                            Some(known) => *known = file,
                            None => self.obj.dbg_files.push(file),
                        }
                    }
                    "line" => self.c_line = Some((unquote(arg(1))?, number(2)? as usize)),
                    "func" | "sym" => {}
                    what => return Err(format!("the debug information .dbg {what} is not supported")),
                }
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------ instructions
    fn encode(&mut self, in_: &LInstr) -> Result<(), String> {
        let m = in_.mnemonic.as_str();
        let op_opt = in_.operand.as_deref();
        if m == "mvn" || m == "mvp" {
            let op = op_opt.ok_or_else(|| format!("{m} needs two banks"))?;
            let parts: Vec<&str> = op.split(',').collect();
            if parts.len() != 2 {
                return Err(format!("{m} needs src,dst"));
            }
            self.emit_opcode(m, "")?;
            self.value(expr::parse(strip_hash(parts[1].trim()))?, 1, "bank")?;
            self.value(expr::parse(strip_hash(parts[0].trim()))?, 1, "bank")?;
            return Ok(());
        }
        let op = match op_opt {
            None => {
                self.emit_opcode(m, implied(m))?;
                return Ok(());
            }
            Some(s) => s.to_string(),
        };
        if op == "a" {
            self.emit_opcode(m, "a")?;
            return Ok(());
        }
        if let Some(rest) = op.strip_prefix('#') {
            let size = if BYTE_IMMEDIATE.contains(&m) { 1 }
            else if INDEX_IMMEDIATE.contains(&m) { if self.i16 { 2 } else { 1 } }
            else if self.a16 { 2 } else { 1 };
            self.emit_opcode(m, "#imm")?;
            self.value(expr::parse(rest)?, size, "immediate")?;
            return Ok(());
        }
        if is_conditional_branch(m) || m == "bra" {
            self.emit_opcode(m, "")?;
            self.relative(expr::parse(&op)?, 1)?;
            return Ok(());
        }
        if m == "brl" || m == "per" {
            self.emit_opcode(m, "")?;
            self.relative(expr::parse(&op)?, 2)?;
            return Ok(());
        }
        if m == "pea" {
            self.emit_opcode(m, "")?;
            self.value(expr::parse(&op)?, 2, "pea")?;
            return Ok(());
        }
        // memory operands
        let (prefix, mut body) = if op.len() > 2 {
            let bytes = op.as_bytes();
            if bytes[1] == b':' && (bytes[0] == b'z' || bytes[0] == b'a' || bytes[0] == b'f') {
                (Some(bytes[0] as char), op[2..].to_string())
            } else {
                (None, op.clone())
            }
        } else {
            (None, op.clone())
        };
        let mut index = String::new();
        if body.ends_with(",x") || body.ends_with(",y") || body.ends_with(",s") {
            index = body[body.len() - 2..].to_string();
            body = body[..body.len() - 2].trim_end().to_string();
        }
        if body.starts_with('[') && body.ends_with(']') {
            let inner = &body[1..body.len() - 1];
            let e = expr::parse(inner)?;
            let mode = if m == "jml" || m == "jmp" { "[abs]" }
            else if index == ",y" { "[dp],y" } else { "[dp]" };
            self.emit_opcode(m, mode)?;
            let sz = if mode == "[abs]" { 2 } else { 1 };
            self.value(e, sz, mode)?;
            return Ok(());
        }
        if body.starts_with('(') && body.ends_with(')') && balanced(&body) {
            let inner = body[1..body.len() - 1].trim().to_string();
            let jump = m == "jmp" || m == "jsr";
            let (inner, mode) = if let Some(stripped) = inner.strip_suffix(",x") {
                (stripped.to_string(), if jump { "(abs,x)" } else { "(dp,x)" })
            } else if let Some(stripped) = inner.strip_suffix(",s") {
                (stripped.to_string(), "(sr,s),y")
            } else {
                (inner.clone(), if jump { "(abs)" } else if index == ",y" { "(dp),y" } else { "(dp)" })
            };
            self.emit_opcode(m, mode)?;
            let sz = if mode.contains("abs") { 2 } else { 1 };
            self.value(expr::parse(&inner)?, sz, mode)?;
            return Ok(());
        }
        let e = expr::parse(&body)?;
        if index == ",s" {
            self.emit_opcode(m, "sr,s")?;
            self.value(e, 1, "sr,s")?;
            return Ok(());
        }
        let mut size = match prefix {
            None => self.address_size(&e),
            Some('z') => 1,
            Some('a') => 2,
            Some('f') => 3,
            Some(_) => unreachable!(),
        };
        if m == "jsl" || m == "jml" {
            size = 3;
        } else if m == "jmp" || m == "jsr" {
            // jmp/jsr absolute is always 2 bytes (long forms use `jml` / `jsl` instead).
            size = 2;
        }
        let names: [Option<&str>; 3] = if index.is_empty() {
            [Some("dp"), Some("abs"), Some("long")]
        } else if index == ",x" {
            [Some("dp,x"), Some("abs,x"), Some("long,x")]
        } else {
            // ",y"
            [Some("dp,y"), Some("abs,y"), None]
        };
        // Try increasing sizes starting at the computed address size.
        for k in (size - 1)..3 {
            if let Some(mode) = names[k as usize] {
                if opcodes::opcode(m, mode).is_some() {
                    if prefix.is_some() && (k != size - 1) {
                        return Err(format!("{m} has no {} form",
                            names[(size - 1) as usize].unwrap_or("?")));
                    }
                    self.emit_opcode(m, mode)?;
                    self.value(e, (k + 1) as usize, mode)?;
                    return Ok(());
                }
            }
        }
        Err(format!("no form of {m} for {op}"))
    }

    fn emit_opcode(&mut self, m: &str, mode: &str) -> Result<(), String> {
        match opcodes::opcode(m, mode) {
            Some(op) => {
                self.current().emit(op as i64)?;
                Ok(())
            }
            None => Err(format!("no instruction {m}{}",
                if mode.is_empty() { String::new() } else { format!(" {mode}") })),
        }
    }

    /// Emit `size` bytes of `e`'s value: now if it is a number, else at link time via a fixup.
    fn value(&mut self, e: Expr, size: usize, what: &str) -> Result<(), String> {
        let v = e.eval(&mut |_| None);
        let s = self.current();
        if let Some(v) = v {
            let truncates = e.truncates();
            if !truncates {
                let upper = 1i64 << (8 * size);
                let lower = -(1i64 << (8 * size - 1));
                if v >= upper || v < lower {
                    return Err(format!("the value {v} does not fit into {size} byte(s) ({what})"));
                }
            }
            for k in 0..size {
                s.emit(v >> (8 * k))?;
            }
            return Ok(());
        }
        let where_ = format!("{}:{}", self.obj.name, self.line_number);
        let resolved = self.resolve_later(e);
        let s = self.current();
        let offset = s.bytes.len();
        s.fixups.push(Fixup { offset, size, kind: FixupKind::Value, expr: resolved, where_ });
        for _ in 0..size {
            s.emit(0)?;
        }
        Ok(())
    }

    fn relative(&mut self, e: Expr, size: usize) -> Result<(), String> {
        let where_ = format!("{}:{}", self.obj.name, self.line_number);
        let resolved = self.resolve_later(e);
        let s = self.current();
        let offset = s.bytes.len();
        s.fixups.push(Fixup { offset, size, kind: FixupKind::Relative, expr: resolved, where_ });
        for _ in 0..size {
            s.emit(0)?;
        }
        Ok(())
    }

    // ------------------------------------------------------------------ symbols
    /// The address size (1/2/3) of an operand without prefix, given what's known at this line.
    fn address_size(&self, e: &Expr) -> i32 {
        match e {
            Expr::Num(n) => if *n >= 0 && *n < 0x100 { 1 } else if *n >= 0 && *n < 0x10000 { 2 } else { 3 },
            Expr::Sym(s) => if self.is_zeropage(s) { 1 } else { 2 },
            Expr::Unary(op, inner) => match op.as_str() {
                "<" | ">" | "^" | ".lobyte" | ".hibyte" | ".bankbyte" => 1,
                ".loword" | ".hiword" => 2,
                _ => self.address_size(inner),
            },
            Expr::Binary(_, a, b) => self.address_size(a).max(self.address_size(b)),
        }
    }

    fn is_zeropage(&self, name: &str) -> bool {
        if name.starts_with('@') || name.starts_with(':') {
            return false;
        }
        let mut prefix = self.scope_prefix();
        loop {
            let full = format!("{prefix}{name}");
            if self.defined.contains(&full) {
                return self.zeropage.contains(&full);
            }
            if prefix.is_empty() {
                return self.zeropage.contains(name);
            }
            // pop the innermost scope (strip the trailing "x::")
            let len = prefix.len();
            if len < 3 { prefix = String::new(); continue; }
            let search_end = len - 2;
            match prefix[..search_end].rfind("::") {
                Some(k) => prefix = prefix[..k + 2].to_string(),
                None => prefix = String::new(),
            }
        }
    }

    /// Rewrites cheap-local `@x` → `scope::@x`, unnamed `:+`/`:-` → `:n`, global `::name` →
    /// `name`; and tags every other name with the scope it was used in. The `?scope|name`
    /// tag is resolved in `finish()` after every local symbol of the file is known.
    fn resolve_later(&self, e: Expr) -> Expr {
        let scope = self.scope_prefix();
        let cheap = self.cheap_scope.clone();
        let unnamed = self.unnamed;
        e.map_symbols(&mut |name| {
            if name.starts_with('@') {
                return Expr::Sym(format!("{cheap}::{name}"));
            }
            if name.starts_with(':') && !name.starts_with("::") {
                let n = name.len() - 1;
                let target: i32 = if name.as_bytes()[1] == b'+' {
                    (unnamed + n - 1) as i32
                } else {
                    unnamed as i32 - n as i32
                };
                return Expr::Sym(format!(":{target}"));
            }
            if let Some(stripped) = name.strip_prefix("::") {
                return Expr::Sym(stripped.to_string());
            }
            Expr::Sym(format!("?{scope}|{name}"))
        })
    }

    fn lookup(&self, marked: &str) -> String {
        let bar = marked.find('|').unwrap();
        let prefix = &marked[1..bar];
        let name = &marked[bar + 1..];
        let mut prefix = prefix.to_string();
        loop {
            let full = format!("{prefix}{name}");
            if self.obj.has_symbol(&full) {
                return full;
            }
            if prefix.is_empty() {
                return name.to_string(); // global: either defined here or imported
            }
            let len = prefix.len();
            if len < 3 { prefix = String::new(); continue; }
            let search_end = len - 2;
            match prefix[..search_end].rfind("::") {
                Some(k) => prefix = prefix[..k + 2].to_string(),
                None => prefix = String::new(),
            }
        }
    }

    fn finish_expr(&self, e: Expr) -> Expr {
        e.map_symbols(&mut |n| {
            if n.starts_with('?') {
                Expr::Sym(self.lookup(n))
            } else {
                Expr::Sym(n.to_string())
            }
        })
    }

    fn finish(&mut self) -> Result<(), String> {
        // Resolve fixups.
        let section_names: Vec<String> = self.obj.sections.iter().map(|s| s.name.clone()).collect();
        for sname in section_names {
            let fixups = {
                let s = self.obj.section(&sname).unwrap();
                s.fixups.clone()
            };
            let resolved: Vec<Fixup> = fixups.into_iter().map(|f| Fixup {
                offset: f.offset, size: f.size, kind: f.kind,
                expr: self.finish_expr(f.expr),
                where_: f.where_,
            }).collect();
            let s = self.obj.section_mut(&sname);
            s.fixups = resolved;
        }
        // Resolve equate values.
        let names: Vec<String> = self.obj.symbols.iter().filter(|s| s.value.is_some()).map(|s| s.name.clone()).collect();
        for n in names {
            let v = self.obj.symbol(&n).and_then(|s| s.value.clone()).unwrap();
            let r = self.finish_expr(v);
            self.obj.update_symbol_value(&n, Some(r));
        }
        // .global → export (if defined) or import (if not).
        let globals = std::mem::take(&mut self.globals);
        for g in globals {
            if self.obj.has_symbol(&g) {
                self.obj.exports.insert(g);
            } else {
                self.obj.imports.insert(g);
            }
        }
        // Every export must be defined.
        let missing: Vec<String> = self.obj.exports.iter()
            .filter(|e| !self.obj.has_symbol(e))
            .cloned()
            .collect();
        if let Some(m) = missing.first() {
            return Err(format!("{}: '{}' is exported but not defined", self.obj.name, m));
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ helpers

fn strip_trailing(s: &str) -> String {
    s.trim_end_matches(|c: char| c == ' ' || c == '\t' || c == '\r').to_string()
}

fn strip_comment(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut quoted = false;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'"' { quoted = !quoted; }
        else if b == b';' && !quoted { return s[..i].to_string(); }
    }
    s.to_string()
}

fn unquote(s: &str) -> Result<String, String> {
    if s.len() < 2 || !s.starts_with('"') || !s.ends_with('"') {
        return Err(format!("expected a string: {s}"));
    }
    Ok(s[1..s.len() - 1].to_string())
}

fn strip_hash(s: &str) -> &str {
    s.strip_prefix('#').unwrap_or(s)
}

/// Splits `"label: code..."` into `("label", "code...")` iff that's the whole line.
/// Java regex: `^((?:@?[A-Za-z_][A-Za-z0-9_]*)?):\s+([a-zA-Z].*)$`
fn split_label_and_code(s: &str) -> Option<(String, String)> {
    let bytes = s.as_bytes();
    if bytes.is_empty() { return None; }
    // optional label: @?[A-Za-z_][A-Za-z0-9_]*
    let mut end = 0;
    if bytes[0] == b'@' { end = 1; }
    if end < bytes.len() && (bytes[end].is_ascii_alphabetic() || bytes[end] == b'_') {
        end += 1;
        while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
            end += 1;
        }
    } else if end == 1 {
        return None; // starts with '@' but no identifier after
    }
    if end >= bytes.len() || bytes[end] != b':' { return None; }
    let after_colon = end + 1;
    if after_colon >= bytes.len() || !bytes[after_colon].is_ascii_whitespace() { return None; }
    // skip whitespace(s)
    let mut code_start = after_colon;
    while code_start < bytes.len() && bytes[code_start].is_ascii_whitespace() {
        code_start += 1;
    }
    if code_start >= bytes.len() || !bytes[code_start].is_ascii_alphabetic() { return None; }
    let label = s[..end].to_string();
    let code = s[code_start..].to_string();
    Some((label, code))
}

fn implied(m: &str) -> &'static str {
    match m {
        "asl" | "lsr" | "rol" | "ror" | "inc" | "dec" => "a",
        _ => "",
    }
}

fn is_conditional_branch(m: &str) -> bool {
    matches!(m, "beq" | "bne" | "bcc" | "bcs" | "bmi" | "bpl" | "bvc" | "bvs")
}

fn balanced(s: &str) -> bool {
    let mut depth = 0i32;
    let bytes = s.as_bytes();
    for (k, &b) in bytes.iter().enumerate() {
        if b == b'(' { depth += 1; }
        else if b == b')' {
            depth -= 1;
            if depth == 0 && k < bytes.len() - 1 { return false; }
        }
    }
    true
}

fn writes_nothing(segment: &str) -> bool {
    segment == "BSS" || segment == "BSS7F" || segment == "ZEROPAGE"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiny_section() {
        let src = "        .segment \"CODE\"\nfoo:\n        rtl\n";
        let obj = assemble("t.s", src, &[]).unwrap();
        assert_eq!(obj.section("CODE").unwrap().bytes, vec![0x6B]);
        assert!(obj.has_symbol("foo"));
    }

    #[test]
    fn immediate_8_and_16() {
        let src = "        .segment \"CODE\"\n        sep #$20\n        .a8\n        lda #$2A\n        .a16\n        lda #$1234\n";
        let obj = assemble("t.s", src, &[]).unwrap();
        // sep #$20 → E2 20; lda #$2A → A9 2A; lda #$1234 → A9 34 12
        assert_eq!(obj.section("CODE").unwrap().bytes, vec![0xE2, 0x20, 0xA9, 0x2A, 0xA9, 0x34, 0x12]);
    }

    #[test]
    fn store_abs() {
        let src = "        .segment \"CODE\"\nfoo:\n        sta $7E0000\n";
        let obj = assemble("t.s", src, &[]).unwrap();
        // long store
        assert_eq!(obj.section("CODE").unwrap().bytes, vec![0x8F, 0x00, 0x00, 0x7E]);
    }

    #[test]
    fn errors_name_the_line() {
        let fails = |line: &str| assemble("t.s", &format!("        .segment \"C_f\"\n{line}\n"), &[]).unwrap_err();
        assert_eq!(fails("        sep #$123"), "t.s:2: the value 291 does not fit into 1 byte(s) (immediate) (sep #$123)");
        assert_eq!(fails("        lda (1"), "t.s:2: missing ')': (1 (lda (1)");
        assert_eq!(fails("        .segment C_g"), "t.s:2: expected a string: C_g (.segment C_g)");
        assert_eq!(fails("        .include \"x.s\""), "t.s:2: unknown directive .include (.include \"x.s\")");
        assert_eq!(fails("        .segment \"BSS\"\n        .res 2\n        .byte 1"),
            "t.s:4: data after .res without contents in BSS (.byte 1)");
    }

    #[test]
    fn the_bytes_of_each_line() {
        let obj = assemble("t.s", "        .segment \"C_f\"\nf:\n@a:     lda #1\n        rtl\n", &[]).unwrap();
        let line = |line, offset, size| AsmLine { line, section: "C_f".to_string(), offset, size };
        assert_eq!(obj.asm_lines, vec![line(3, 0, 3), line(4, 3, 1)]);
    }

    #[test]
    fn label_and_code_same_line() {
        assert_eq!(split_label_and_code("@bss:   sep     #$20"),
            Some(("@bss".to_string(), "sep     #$20".to_string())));
        assert_eq!(split_label_and_code("reset:"), None);
        assert_eq!(split_label_and_code("foo:   bar"), Some(("foo".to_string(), "bar".to_string())));
    }
}
