//! Hand-written recursive-descent C parser. It builds the typed AST in one go, as Java's
//! `AstBuilder` does: an expression ([`expr`]) gets its type, its conversions ([`value`]) and its
//! value, if it is constant, as soon as it is read. What dampf refuses, and what it warns about, has
//! Java's text and place, and comes in Java's order. Where that copies a fault of Java a comment says
//! `Java fault a` (b, c, e, f, i): compiler/dampfr/frontend/journal/rust-refusals.md has them, to be removed with Java's.

mod expr;
mod value;

use crate::ast::*;
use crate::check::{fold, promote_int};
use crate::lex::{IntSuffix, Keyword, Text, Tok, TokKind};
use crate::source::SourcePos;
use crate::collections::{HashMap, HashSet};
use std::sync::Arc;
use value::{is_number, number, SizeDiffers, Value};

#[derive(Debug)]
pub struct ParseError {
    pub pos: SourcePos,
    pub msg: String,
    /// The program uses something that dampf's subset of C leaves out, after which dampf points to
    /// docs/subset.md.
    pub subset: bool,
    /// The text is no C. Java's parser reads a whole file before anything else, so such an error
    /// hides all others of its file.
    pub syntax: bool,
}

/// A warning: its place and its text.
pub type Warning = (SourcePos, String);

/// The program of one file, with the first error. Less strict than [`crate::front_end::program`]: the
/// types of `<stdint.h>` and C's own integer types are there without it, and nothing has to be used.
pub fn parse(toks: Vec<Tok>) -> Result<Program, ParseError> {
    let mut files = Files::new(HashMap::default(), None);
    files.add(toks).map_err(|mut errors| errors.remove(0))?;
    files.finish()
}

/// The files of one program, parsed one after the other as Java's `AstBuilder` takes them: each
/// with its own types, enumerators and `static` names, and one program out of all of them.
pub(crate) struct Files {
    parser: Parser,
    program: Program,
}

impl Files {
    /// `struct_names`: what an earlier attempt returned in [`Files::struct_clash`]. `system_headers`:
    /// the folder of dampf's own headers, the only ones that may use C's own integer types; without
    /// it the rules are those of [`parse`].
    pub(crate) fn new(struct_names: HashMap<(usize, String), String>, system_headers: Option<String>) -> Files {
        Files { parser: Parser { struct_names, system_headers, ..Parser::default() }, program: Program::default() }
    }

    /// Parses the next file. The errors are the first one of every top-level declaration. After an
    /// error only the errors of further files can be had from this object.
    pub(crate) fn add(&mut self, toks: Vec<Tok>) -> Result<(), Vec<ParseError>> {
        self.parser.start_file(toks);
        let errors = self.parser.file(&mut self.program);
        if errors.is_empty() { Ok(()) } else { Err(errors) }
    }

    /// Set when [`Files::add`] failed because a file has another struct under the tag of an earlier
    /// file's: the file and the tag, and the name that tells the two apart. The types the file has
    /// used so far carry the wrong name, so the program is parsed again with this one.
    pub(crate) fn struct_clash(&mut self) -> Option<((usize, String), String)> {
        self.parser.struct_clash.take()
    }

    pub(crate) fn has_struct_clash(&self) -> bool { self.parser.struct_clash.is_some() }

    /// The warnings of the files so far, in the order they were found.
    pub(crate) fn warnings(&mut self) -> Vec<Warning> { std::mem::take(&mut self.parser.warnings) }

    /// The checks of the whole program, and the program.
    pub(crate) fn finish(mut self) -> Result<Program, ParseError> {
        self.parser.finish(&mut self.program)?;
        Ok(self.program)
    }
}

/// What a name stands for. Variables, enumerators and functions share one name space in C, and the
/// innermost declaration hides the others.
#[derive(Clone)]
enum Named {
    Var(Arc<Variable>),
    /// An enumerator: a constant of type int, and the display name of its enum; without it while the
    /// enum is being defined.
    Enumerator(i64, Option<String>),
    /// A function, by its label; its types are in `Parser::functions`.
    Function(String),
}

/// What a declaration says about a function.
struct Signature { name: String, return_type: Type, param_types: Vec<Type>, pos: SourcePos, nodiscard: bool }

/// The definition of an enum, to tell two with the same display name apart. `size` and `signed`: of
/// its objects; `fixed`: its definition names the type (C23 `enum X : T`).
#[derive(Clone, PartialEq)]
struct EnumDef { name: String, values: Vec<(String, i64)>, size: i64, signed: bool, fixed: bool }

impl EnumDef {
    fn storage(&self) -> IntType { IntType::new(self.size as u8 * 8, self.signed) }

    fn has(&self, value: i64) -> bool { self.values.iter().any(|(_, v)| *v == value) }

    /// Whether `t` can hold all enumerators.
    fn fits(&self, t: &IntType) -> bool { self.values.iter().all(|(_, v)| t.wrap(*v) == *v) }
}

#[derive(Clone, Copy, PartialEq)]
enum Storage { None, Static, Extern, Typedef, Constexpr }

/// Declaration specifiers: what stands in front of the first declarator.
struct Specs { storage: Storage, ty: Type, is_const: bool, is_volatile: bool }

/// What the attributes in one place say: the standard ones by name, and dampf's own.
#[derive(Default)]
struct Attributes {
    standard: Vec<String>,
    /// The master cycles of a `dampf::budget(n)` (DAMPF_BUDGET).
    budget: Option<i64>,
    /// The kind of a `dampf::interrupt(kind)` (DAMPF_INTERRUPT).
    interrupt: Option<Interrupt>,
    /// The file of a `dampf::asm("file.s")` (DAMPF_ASM).
    asm_file: Option<String>,
}

impl Attributes {
    fn has(&self, name: &str) -> bool { self.standard.iter().any(|n| n == name) }

    /// dampf's own decorate a function definition, budget and interrupt in front of it and asm after
    /// the parameter list, and are an error anywhere else.
    fn reject_dampf(&self, pos: &SourcePos) -> Result<(), ParseError> {
        let misplaced = if self.budget.is_some() {
            "DAMPF_BUDGET belongs in front of a function definition"
        } else if self.interrupt.is_some() {
            "DAMPF_INTERRUPT belongs in front of a function definition"
        } else if self.asm_file.is_some() {
            "DAMPF_ASM belongs on a function's definition after the parameter list"
        } else {
            return Ok(());
        };
        Err(error(pos, misplaced))
    }
}

/// A declarator applied to its specifiers. `object_const`: the object itself is const (an array's
/// innermost elements are), which puts a global into ROM. `params`: those of a function, whose return
/// type `ty` is then. `trailing`: the attributes behind it, each with its place.
struct Declared {
    name: String, ty: Type, object_const: bool, pos: SourcePos, params: Option<Vec<Param>>,
    trailing: Vec<(SourcePos, Attributes)>,
}

/// A parameter; a prototype may leave the name out.
struct Param { name: Option<String>, ty: Type, pos: SourcePos, maybe_unused: bool }

/// The tokens of a top-level declaration: where it ends, and whether it is a function definition, also
/// one with the old (K&R) parameter declarations.
struct Extent { end: usize, definition: bool, old_style: bool }

/// The fields down to `enum_tags` belong to the file being parsed, the others to the program.
#[derive(Default)]
struct Parser {
    toks: Vec<Tok>,
    i: usize,
    /// The file's number, from 1.
    unit: usize,
    /// The names in scope, innermost last; the first is the file scope.
    scopes: Vec<HashMap<String, Named>>,
    /// Typedefs: aliases introduced by `typedef <type> <name>;`, resolved in `type_specifier`.
    typedefs: HashMap<String, Type>,
    /// The complete structs: name → field list (name, type). Looked up by member access. A struct
    /// that is only named so far has no entry.
    struct_defs: HashMap<String, Vec<(String, Type)>>,
    /// Enum tags that have been seen, tag → (display name used in the dump, signed-values).
    enum_tags: HashMap<String, (String, bool)>,

    /// The functions declared so far, by label, recorded where the parameter list ends, for a
    /// prototype as for a definition. Parameter types let a direct Call convert its arguments to
    /// the function's declared parameter type, so Lower sees a tree shape (and thus MIR) that
    /// matches Java dampf byte-for-byte.
    functions: HashMap<String, Signature>,
    /// The labels of the functions every file sees (not `static`), by name.
    extern_functions: HashMap<String, String>,
    /// The variables every file sees, by name.
    extern_globals: HashMap<String, Arc<Variable>>,
    /// The complete structs of all files, by the name their type has.
    all_structs: HashMap<String, Vec<(String, Type)>>,
    /// The name a file's struct type has instead of its tag: (file, tag) → name.
    struct_names: HashMap<(usize, String), String>,
    struct_clash: Option<((usize, String), String)>,
    /// The enums of all files by display name, with the size from a C23 `enum X : T { … }`
    /// underlying type, or of the narrowest type that holds the enumerators.
    enums: HashMap<String, EnumDef>,
    /// The program's objects of static storage so far (globals, static locals, the templates of
    /// automatic arrays and structs, string literals), in the order Java's AstBuilder makes them,
    /// which is their order in ROM and RAM.
    globals: Vec<Arc<Variable>>,
    /// Their initial contents.
    initial_values: Vec<(Arc<Variable>, Init)>,
    /// Globals with a definition (not only `extern`), by label: the file and the place of the first.
    defined_globals: HashMap<String, (usize, SourcePos)>,
    /// Where each function, by its label, was called first.
    first_call: Vec<(String, SourcePos)>,
    /// Labels in use, as `mir_label` makes them: a second `static` of the same name in a function
    /// is an object of its own.
    labels: HashSet<String>,
    /// Number of the next nameless object (a string literal, a hidden local).
    anonymous: u32,
    /// Locals of the function currently being parsed (accumulated for Function.locals).
    current_locals: Vec<Arc<Variable>>,
    /// The function currently being parsed, as its label has it. Prefixes local-variable labels so
    /// MIR's slot names match Java's (`_funcname__localname`).
    current_function_name: Option<String>,
    /// Loops around the current statement, and loops and switches.
    loop_depth: u32,
    break_depth: u32,
    /// What the current function returns.
    current_return_type: Option<Type>,
    /// The interrupt the current function handles.
    current_interrupt: Option<Interrupt>,
    /// The HDMA it has declared so far (SDEVKIT_IRQ_HDMA).
    irq_hdma: LineHdma,
    /// `true` after the parser saw a `[[dampf::interrupt(...)]]` attribute on any decl.
    /// Exposed through `Program.has_interrupt_handler`.
    saw_interrupt: bool,
    /// The folder of dampf's own headers; see [`Files::new`].
    system_headers: Option<String>,
    warnings: Vec<Warning>,
    /// The file's `sizeof`s that are another number on the PC.
    size_differs: Vec<SizeDiffers>,
    /// Above 0 in an expression that is never evaluated: the operand of sizeof, the right side of
    /// `0 &&` and `1 ||`, the branch of `?:` a constant condition does not take. gcc gives no
    /// conversion warning there.
    unevaluated: u32,
    /// The parameters and local variables that have to be read, and the labels of those that were read
    /// or written.
    possibly_unused: Vec<Arc<Variable>>,
    /// Where a struct is copied that is not complete yet. Its definition may follow in the file.
    incomplete_copies: Vec<(Type, SourcePos)>,
    read: HashSet<String>,
    written: HashSet<String>,
    /// The tokens, from and to, of the last unary expression: only one of those can be assigned to.
    last_unary: (usize, usize),
    /// The token an expression statement starts with, and the statements that the expression became if
    /// it is none (`Parser::compound_statement`).
    statement_at: usize,
    expanded: Option<Stmt>,
}

impl Parser {
    fn peek(&self) -> &TokKind { &self.toks[self.i].kind }
    /// The token `off` after the next one; the last one, `Eof`, where there is none.
    fn peek_at(&self, off: usize) -> &TokKind { &self.toks[(self.i + off).min(self.toks.len() - 1)].kind }
    fn peek_pos(&self) -> &SourcePos { &self.toks[self.i].pos }
    /// The next token, which is taken; `Eof` stays.
    fn bump(&mut self) -> &Tok {
        let t = &self.toks[self.i];
        if self.i + 1 < self.toks.len() { self.i += 1; }
        t
    }

    /// The next token does not belong here.
    fn err<S: Into<String>>(&self, msg: S) -> ParseError {
        ParseError { syntax: true, ..error(self.peek_pos(), msg) }
    }

    fn expect(&mut self, want: &TokKind, what: &str) -> Result<SourcePos, ParseError> {
        if self.peek() == want {
            let pos = self.peek_pos().clone();
            self.bump();
            Ok(pos)
        } else {
            Err(self.err(format!("expected {what}, got {:?}", self.peek())))
        }
    }

    fn eat(&mut self, want: &TokKind) -> bool {
        if self.peek() == want { self.bump(); true } else { false }
    }

    fn lookup(&self, name: &str) -> Option<&Named> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }

    /// Declares `name` in the innermost scope.
    fn declare(&mut self, name: &str, what: Named) {
        self.scopes.last_mut().expect("the file scope").insert(name.to_string(), what);
    }

    /// The type a typedef name stands for, unless a variable hides it.
    fn typedef_named(&self, name: &str) -> Option<&Type> {
        self.typedefs.get(name).filter(|_| self.lookup(name).is_none())
    }

    /// A label nothing else has: `prefix` is the AST's (`_g_`, `_sl_`, …), the rest what
    /// `mir_label` leaves of it, with `_2`, `_3`, … where it is taken (Java's `uniqueLabel`).
    fn unique_label(&mut self, prefix: &str, base: &str) -> String {
        let mut label = base.to_string();
        let mut i = 2;
        while !self.labels.insert(label.clone()) {
            label = format!("{base}_{i}");
            i += 1;
        }
        format!("{prefix}{label}")
    }

    /// The label of a variable of the current function (`f__x`).
    fn local_label(&mut self, prefix: &str, name: &str) -> String {
        let base = format!("{}__{name}", self.current_function_name.as_deref().unwrap_or(""));
        self.unique_label(prefix, &base)
    }

    /// The token behind the one at `i`, or behind the group that it opens.
    fn behind(&self, i: usize) -> usize {
        let mut depth = 0;
        for (j, t) in self.toks.iter().enumerate().skip(i) {
            match t.kind {
                TokKind::LParen | TokKind::LBracket | TokKind::LBrace => depth += 1,
                TokKind::RParen | TokKind::RBracket | TokKind::RBrace => depth -= 1,
                TokKind::Eof => return j,
                _ => {}
            }
            if depth <= 0 { return (j + 1).min(self.toks.len() - 1); }
        }
        self.toks.len() - 1
    }

    /// Whether this place is in one of dampf's own headers, which may use C's own integer types.
    fn in_system_header(&self, pos: &SourcePos) -> bool {
        self.system_headers.as_ref().is_none_or(|folder| std::path::Path::new(&*pos.file).starts_with(folder))
    }

    // ---------- top ----------

    /// The state for the next file: nothing of the last one is in scope. (Java fault b: the block scopes
    /// of a function with an error stay until the next function.)
    fn start_file(&mut self, toks: Vec<Tok>) {
        self.toks = toks;
        self.i = 0;
        self.statement_at = usize::MAX;
        self.unit += 1;
        self.scopes.resize_with(self.scopes.len().max(1), HashMap::default);
        self.scopes[0].clear();
        self.typedefs.clear();
        self.struct_defs.clear();
        self.enum_tags.clear();
    }

    /// Every top-level declaration on its own, so that one error does not hide the next; within one
    /// declaration the first error ends it.
    fn file(&mut self, prog: &mut Program) -> Vec<ParseError> {
        let mut errors = Vec::new();
        while self.peek() != &TokKind::Eof {
            let extent = self.extent();
            match self.top_decl(prog, &extent) {
                Ok(()) => {}
                Err(e) if e.syntax || self.struct_clash.is_some() => return vec![e],
                Err(e) => {
                    errors.push(e);
                    self.i = extent.end;
                    self.unevaluated = 0;
                    // Java fault a: `possibly_unused`, `read` and `written` are not cleared here.
                    // Java fault b: `scopes` is not cut back to the file's here.
                    // Java fault c: the switches that were open still count, so a `break` is taken anywhere.
                    self.break_depth -= self.loop_depth;
                    self.loop_depth = 0;
                }
            }
        }
        errors.extend(self.size_errors());
        for (ty, pos) in std::mem::take(&mut self.incomplete_copies) {
            if !self.complete(&ty) {
                errors.push(error(&pos, format!("the size of {} is unknown", ty.name())));
            }
        }
        errors
    }

    /// Looks ahead over the declaration at the cursor.
    fn extent(&self) -> Extent {
        let is = |i: usize, k: &TokKind| self.toks[i].kind == *k;
        let word = |i: usize| match &self.toks[i].kind { TokKind::Ident(n) => n.as_str(), _ => "" };
        let mut i = self.i;
        // the last thing that is no attribute was a parameter list; an initializer follows `=`
        let (mut behind_parameters, mut assigned, mut old_style) = (false, false, false);
        loop {
            let next = self.behind(i);
            match &self.toks[i].kind {
                TokKind::Eof => return Extent { end: i, definition: false, old_style },
                TokKind::Semi if !old_style => return Extent { end: next, definition: false, old_style },
                TokKind::LBrace if (behind_parameters || old_style) && !assigned =>
                    return Extent { end: next, definition: true, old_style },
                TokKind::Assign => assigned = true,
                TokKind::LBracket if is(i + 1, &TokKind::LBracket) => {}
                TokKind::LParen => behind_parameters = i > self.i && !matches!(word(i - 1), "typeof" | "typeof_unqual" | "_Alignas"
                    | "alignas" | "_Atomic" | "__attribute__" | "__attribute" | "asm" | "static_assert" | "_Static_assert"),
                _ if behind_parameters && !assigned && self.starts_specifier(&self.toks[i].kind) => {
                    // void f(a) uint8_t a; { ... }
                    let mut k = i;
                    while !is(k, &TokKind::LBrace) && !is(k, &TokKind::Eof) { k += 1; }
                    old_style |= is(k, &TokKind::LBrace) && is(k - 1, &TokKind::Semi);
                    behind_parameters = false;
                }
                _ => behind_parameters = false,
            }
            i = next;
        }
    }

    /// What can be said when all files are there (Java's `AstBuilder.finish`).
    fn finish(&mut self, prog: &mut Program) -> Result<(), ParseError> {
        let defined: HashSet<&str> = prog.functions.iter().filter(|f| f.body.is_some()).map(|f| f.label.as_str()).collect();
        for (label, pos) in &self.first_call {
            if !defined.contains(label.as_str()) {
                return Err(error(pos, format!("function '{}' is called but never defined", self.functions[label].name)));
            }
        }
        for v in &self.globals {
            if v.kind == Kind::Global && !self.defined_globals.contains_key(&v.label) {
                return Err(error(&v.pos, format!("'{}' is declared extern but never defined", v.name)));
            }
            if matches!(v.ty, Type::Array { length, .. } if length < 0) {
                return Err(error(&v.pos, format!("the size of '{}' is unknown", v.name)));
            }
        }
        prog.globals = std::mem::take(&mut self.globals);
        prog.initial_values = std::mem::take(&mut self.initial_values);
        // Expose the structural tables the MIR lowering needs. Byte size = sum of field
        // sizes (no padding, matches Java `Type.StructDef.size()`); field layout = (name,
        // type, byte offset) in declaration order.
        self.struct_defs = std::mem::take(&mut self.all_structs);
        for (name, fields) in &self.struct_defs {
            let mut layout: Vec<(String, Type, i32)> = Vec::with_capacity(fields.len());
            let mut off: i32 = 0;
            for (fname, fty) in fields {
                layout.push((fname.clone(), fty.clone(), off));
                off += self.size_of(fty);
            }
            prog.struct_sizes.insert(name.clone(), off);
            prog.struct_fields.insert(name.clone(), layout);
        }
        for (display, def) in &self.enums {
            prog.enum_sizes.insert(display.clone(), def.size as i32);
        }
        prog.has_interrupt_handler = self.saw_interrupt;
        Ok(())
    }

    /// Declares an enum in the program's table and returns its display name there: `display`, or
    /// with a number behind it where another enum has that name already (in another file, or in
    /// another function). The same header gives the same enum in every file.
    fn enum_display(&mut self, display: &str, def: EnumDef) -> String {
        let mut name = display.to_string();
        let mut i = 2;
        while self.enums.get(&name).is_some_and(|d| *d != def) {
            name = format!("{display}{TWIN}{i}");
            i += 1;
        }
        self.enums.insert(name.clone(), def);
        name
    }

    /// Top-level declaration: types only, typedefs, a function or global variables.
    fn top_decl(&mut self, prog: &mut Program, extent: &Extent) -> Result<(), ParseError> {
        let start = self.peek_pos().clone();
        if self.eat(&TokKind::Semi) {
            return Ok(()); // a stray one
        }
        if self.at_static_assert() {
            return self.static_assert();
        }
        if extent.old_style {
            return Err(unsupported(&start, "old-style (K&R) parameter declarations"));
        }
        if self.at_asm() {
            return Err(unsupported(&start, "inline assembly"));
        }
        let behind_attributes = self.behind_attributes();
        if self.toks[behind_attributes].kind == TokKind::Semi {
            return Err(unsupported(&start, "this kind of declaration"));
        }
        if !self.starts_specifier(&self.toks[behind_attributes].kind) {
            return Err(if extent.definition { error(&start, "missing return type (C99 has no implicit int)") } else {
                self.err(format!("expected a declaration, got {:?}", self.peek()))
            });
        }
        let leading = self.attributes()?;
        if extent.definition {
            if leading.asm_file.is_some() {
                return Err(error(&start, "DAMPF_ASM belongs on a function's definition after the parameter list"));
            }
            return self.function_definition(prog, leading, start);
        }
        leading.reject_dampf(&start)?;
        // C requires `int main(void)` for the PC build, so it is the one place where int is allowed
        let main = self.at_int_main();
        let mut specs = self.specs(&start)?;
        if self.eat(&TokKind::Semi) {
            return Ok(()); // only a struct or enum definition
        }
        loop {
            let at = self.peek_pos().clone();
            let dec = self.declarator(&specs)?;
            self.reject_trailing(&dec, &at)?;
            if main && self.peek() == &TokKind::Comma {
                return Err(plain_integer("int", &I32, &start));
            }
            let initialized = self.peek() == &TokKind::Assign;
            if specs.storage == Storage::Typedef {
                if dec.params.is_some() || initialized {
                    return Err(unsupported(&at, "this kind of typedef"));
                }
                self.typedef(dec, &mut specs);
            } else if dec.params.is_some() {
                if initialized {
                    return Err(error(&at, "a function cannot have an initializer"));
                }
                let label = self.declare_function(&dec, specs.storage == Storage::Static)?;
                // Java's AstBuilder adds a function at its first declaration, so one that a header
                // only declares (`game_init` in `sdevkit/loop.h`) is in front of the later ones.
                if !prog.functions.iter().any(|f| f.label == label) {
                    prog.functions.push(self.declared_function(label, dec.pos));
                }
            } else {
                self.global_variable(dec, &specs)?;
            }
            if !self.eat(&TokKind::Comma) { break; }
        }
        self.expect(&TokKind::Semi, ";")?;
        Ok(())
    }

    /// `int main(`.
    fn at_int_main(&self) -> bool {
        matches!((self.peek(), self.peek_at(1), self.peek_at(2)),
            (TokKind::Kw(Keyword::Int), TokKind::Ident(n), TokKind::LParen) if n == "main")
    }

    fn at_asm(&self) -> bool {
        matches!(self.peek(), TokKind::Ident(n) if matches!(n.as_str(), "asm" | "__asm" | "__asm__"))
    }

    fn at_static_assert(&self) -> bool {
        matches!(self.peek(), TokKind::Ident(n) if n == "static_assert" || n == "_Static_assert")
    }

    /// C11 `_Static_assert` / C23 `static_assert(cond[, "msg"]);`: checked here, nothing is left
    /// of it in the program.
    fn static_assert(&mut self) -> Result<(), ParseError> {
        let pos = self.peek_pos().clone();
        self.bump();
        self.expect(&TokKind::LParen, "(")?;
        let cond = self.constant()?;
        let message = if self.eat(&TokKind::Comma) {
            if let TokKind::Refused { message, subset } = self.peek().clone() {
                return Err(refused(&pos, message, subset));
            }
            self.string_literal()?.shown
        } else {
            String::new()
        };
        self.expect(&TokKind::RParen, ")")?;
        self.expect(&TokKind::Semi, ";")?;
        match cond {
            None => Err(error(&pos, "static_assert needs a compile-time constant condition")),
            Some(0) if message.is_empty() => Err(error(&pos, "static assertion failed")),
            Some(0) => Err(error(&pos, format!("static assertion failed: {message}"))),
            Some(_) => Ok(()),
        }
    }

    /// The string literals at the cursor, joined.
    fn string_literal(&mut self) -> Result<Text, ParseError> {
        let mut content = match self.peek().clone() {
            TokKind::StringLit(s) => s,
            TokKind::Refused { message, subset } => return Err(refused(self.peek_pos(), message, subset)),
            _ => return Err(self.err("expected a string literal")),
        };
        self.bump();
        while let TokKind::StringLit(s) = self.peek().clone() {
            self.bump();
            content.push(&s);
        }
        Ok(content)
    }

    /// `struct TAG [{ fields }]` or `struct { fields }` (anonymous). Returns the `Type::Struct`
    /// identified by the tag — or by a generated `<anonymous ...>` name that matches Java's
    /// format. Fields are stored in `struct_defs` when the body is present.
    fn struct_specifier(&mut self) -> Result<Type, ParseError> {
        // Remember the `struct` keyword position for anonymous naming — matches Java's
        // `new StructDef("<anonymous at " + pos(ss) + ">")` using pos of the struct specifier.
        let kw_pos = self.peek_pos().clone();
        if self.bump().kind == TokKind::Kw(Keyword::Union) {
            return Err(subset(&kw_pos, "unions are not supported"));
        }
        self.skip_attributes()?;
        let tag = if let TokKind::Ident(name) = self.peek().clone() {
            self.bump();
            Some(name)
        } else { None };
        // No body → a reference to an existing struct, or to one that is defined later.
        if self.peek() != &TokKind::LBrace {
            let tag = tag.ok_or_else(|| self.err("struct without tag or body"))?;
            return Ok(Type::Struct { name: self.struct_name(tag) });
        }
        // With body: pick a name. Tagged keeps the tag; anonymous uses the position.
        let shown = tag.unwrap_or_else(|| format!("<anonymous at {kw_pos}>"));
        let name = self.struct_name(shown.clone());
        if self.struct_defs.contains_key(&name) {
            return Err(error(&kw_pos, format!("redefinition of struct {shown}")));
        }
        self.expect(&TokKind::LBrace, "{")?;
        let mut fields: Vec<(String, Type)> = Vec::new();
        while self.peek() != &TokKind::RBrace {
            let start = self.peek_pos().clone();
            self.skip_attributes()?;
            if self.at_static_assert() {
                return Err(unsupported(&start, "this kind of struct member"));
            }
            if !self.starts_type(self.peek()) {
                return Err(self.err(format!("expected a member, got {:?}", self.peek())));
            }
            let s = self.specs(&start)?;
            let mut members: Vec<(String, Type, SourcePos)> = Vec::new();
            if self.peek() == &TokKind::Semi {
                // Anonymous struct member (C11): `struct { ... };` with no field name — the
                // inner struct's fields flatten into the outer at the current offset.
                let inner = match &s.ty { Type::Struct { name } => self.struct_defs.get(name), _ => None };
                let inner = inner.ok_or_else(|| error(&start, "an anonymous member must be a complete struct"))?;
                if let Some((n, _)) = inner.iter().find(|(n, _)| fields.iter().any(|(f, _)| f == n)) {
                    return Err(error(&start, format!("duplicate field '{n}' (from anonymous struct)")));
                }
                members.extend(inner.iter().map(|(n, t)| (n.clone(), t.clone(), start.clone())));
            } else {
                loop {
                    let at = self.peek_pos().clone();
                    if self.peek() == &TokKind::Colon || self.peek_at(1) == &TokKind::Colon {
                        return Err(subset(&at, "bit fields are not supported"));
                    }
                    let d = self.declarator(&s)?;
                    self.reject_trailing(&d, &at)?;
                    if self.peek() == &TokKind::Colon {
                        return Err(subset(&at, "bit fields are not supported"));
                    }
                    if d.params.is_some() || !self.complete(&d.ty) {
                        return Err(error(&d.pos, format!("field '{}' has an incomplete type", d.name)));
                    }
                    members.push((d.name, d.ty, d.pos));
                    if !self.eat(&TokKind::Comma) { break; }
                }
            }
            for (n, t, pos) in members {
                if fields.iter().any(|(f, _)| *f == n) {
                    return Err(error(&pos, format!("duplicate field '{n}'")));
                }
                fields.push((n, t));
            }
            self.expect(&TokKind::Semi, ";")?;
        }
        self.expect(&TokKind::RBrace, "}")?;
        if self.all_structs.get(&name).is_some_and(|known| *known != fields) {
            self.struct_clash = Some(((self.unit, shown.clone()), format!("{shown}{TWIN}{}", self.unit)));
            return Err(error(&kw_pos, format!("struct {shown} is another one in an earlier file")));
        }
        self.all_structs.insert(name.clone(), fields.clone());
        self.struct_defs.insert(name.clone(), fields);
        Ok(Type::Struct { name })
    }

    /// The name of this file's struct type with this tag.
    fn struct_name(&self, tag: String) -> String {
        self.struct_names.get(&(self.unit, tag.clone())).cloned().unwrap_or(tag)
    }

    /// `enum TAG [: <under>] [{ ... }]` — tagged or anonymous C23-style enum. Declares each
    /// enumerator as a constant of type int (values start at 0 and increment; an
    /// explicit `= n` sets the next value's starting point too). Type displays as the tag or
    /// as a stand-in anonymous name, which `typedef` replaces.
    fn enum_specifier(&mut self) -> Result<Type, ParseError> {
        let kw_pos = self.peek_pos().clone();
        self.expect(&TokKind::Kw(Keyword::Enum), "enum")?;
        self.skip_attributes()?;
        let tag = if let TokKind::Ident(name) = self.peek().clone() {
            self.bump();
            Some(name)
        } else { None };
        // Optional C23 underlying type: `enum E : T { … }`, which fixes the size.
        let mut underlying: Option<IntType> = None;
        if self.eat(&TokKind::Colon) {
            let pos = self.peek_pos().clone();
            let ty = match (self.peek(), self.peek_at(1).clone()) {
                (TokKind::Kw(Keyword::Enum), TokKind::Ident(tag)) => self.enum_tagged(&tag, &pos)?,
                _ => self.specs(&pos)?.ty,
            };
            match ty {
                Type::Int(it) if !it.plain_char => underlying = Some(it),
                other => return Err(error(&pos,
                    format!("an enum's underlying type must be an integer type, not {}", other.name()))),
            }
        }
        if self.peek() != &TokKind::LBrace {
            // Reference to an existing enum.
            let tag = tag.ok_or_else(|| self.err("enum without tag or body"))?;
            return self.enum_tagged(&tag, &kw_pos);
        }
        self.bump(); // consume `{`
        if self.peek() == &TokKind::RBrace {
            return Err(self.err("expected an enumerator"));
        }
        let display = match &tag {
            Some(t) => format!("enum {t}"),
            None => format!("enum <anonymous at {kw_pos}>"),
        };
        // Parse enumerators, assigning values; track the min/max seen, so an auto-sized enum (no
        // C23 `: T`) can pick the narrowest integer that fits every value (matches Java's
        // `EnumDef` and ADR-6FKZFDJ3).
        let mut next: i64 = 0;
        let mut values: Vec<(String, i64)> = Vec::new();
        let mut min_value: i64 = i64::MAX;
        let mut max_value: i64 = i64::MIN;
        while self.peek() != &TokKind::RBrace {
            let pos = self.peek_pos().clone();
            let name = self.ident()?;
            self.skip_attributes()?;
            if self.eat(&TokKind::Assign) {
                next = self.constant()?
                    .ok_or_else(|| error(&pos, format!("the value of '{name}' must be an integer constant")))?;
            }
            if I32.wrap(next) != next {
                return Err(error(&pos, format!("the value of '{name}' does not fit in an int")));
            }
            if let Some(t) = underlying.as_ref().filter(|t| t.wrap(next) != next) {
                return Err(error(&pos, format!("the value of '{name}' does not fit in the enum's underlying type {}", t.name())));
            }
            if self.scopes.last().is_some_and(|s| s.contains_key(&name)) {
                return Err(error(&pos, format!("'{name}' is already declared")));
            }
            self.declare(&name, Named::Enumerator(next, None));
            values.push((name, next));
            min_value = min_value.min(next);
            max_value = max_value.max(next);
            next += 1;
            if !self.eat(&TokKind::Comma) { break; }
        }
        self.expect(&TokKind::RBrace, "}")?;
        let signed_values = min_value < 0;
        let size = match &underlying {
            Some(t) => t.byte_size(),
            None => auto_enum_size(min_value, max_value, signed_values),
        };
        let names: Vec<String> = values.iter().map(|(n, _)| n.clone()).collect();
        let signed = underlying.as_ref().map_or(signed_values, |t| t.signed);
        let def = EnumDef { name: display.clone(), values, size, signed, fixed: underlying.is_some() };
        let display = self.enum_display(&display, def);
        self.name_enumerators(|n| names.iter().any(|m| m == n), &display);
        if let Some(t) = tag {
            self.enum_tags.insert(t, (display.clone(), signed_values));
        }
        Ok(Type::Enum { display, signed_values })
    }

    fn enum_tagged(&self, tag: &str, pos: &SourcePos) -> Result<Type, ParseError> {
        let (display, signed_values) = self.enum_tags.get(tag).cloned()
            .ok_or_else(|| error(pos, format!("unknown enum '{tag}'")))?;
        Ok(Type::Enum { display, signed_values })
    }

    /// The enumerators in the innermost scope whose names `which` takes are those of this enum.
    fn name_enumerators(&mut self, which: impl Fn(&str) -> bool, display: &str) {
        for (name, what) in self.scopes.last_mut().into_iter().flatten() {
            if let Named::Enumerator(_, of) = what && which(name) {
                *of = Some(display.to_string());
            }
        }
    }

    // ---------- attributes ----------

    fn at_attribute(&self, i: usize) -> bool {
        self.toks[i].kind == TokKind::LBracket && self.toks[i + 1].kind == TokKind::LBracket
    }

    /// The token behind the attributes at the cursor.
    fn behind_attributes(&self) -> usize {
        let mut i = self.i;
        while self.at_attribute(i) { i = self.behind(i); }
        i
    }

    /// Goes on behind the attributes of a struct, an enum, a member or an enumerator, C's and GNU's,
    /// which dampf ignores.
    fn skip_attributes(&mut self) -> Result<(), ParseError> {
        loop {
            let end = self.behind_attributes();
            while self.i < end {
                if matches!(self.peek(), TokKind::LBracket | TokKind::Colon) && self.at_deprecated(self.i + 1) {
                    self.i += 1;
                    return Err(self.err("not the name of an attribute"));
                }
                self.i += 1;
            }
            if !matches!(self.peek(), TokKind::Ident(n) if n == "__attribute__" || n == "__attribute") { return Ok(()); }
            self.i = self.behind(self.i + 1);
        }
    }

    /// `deprecated` is a keyword in Java's grammar, so no attribute has that name.
    fn at_deprecated(&self, i: usize) -> bool {
        matches!(&self.toks[i].kind, TokKind::Ident(n) if n == "deprecated")
    }

    fn attribute_name(&mut self) -> Result<String, ParseError> {
        if self.at_deprecated(self.i) { Err(self.err("not the name of an attribute")) } else { self.ident() }
    }

    /// Reads a sequence of `[[ ... ]]` attributes (C23). Those of a vendor other than dampf are ignored.
    fn attributes(&mut self) -> Result<Attributes, ParseError> {
        let mut found = Attributes::default();
        while self.at_attribute(self.i) {
            self.bump();
            self.bump();
            loop {
                self.attribute(&mut found)?;
                if !self.eat(&TokKind::Comma) { break; }
            }
            self.expect(&TokKind::RBracket, "]]")?;
            self.expect(&TokKind::RBracket, "]]")?;
        }
        Ok(found)
    }

    fn attribute(&mut self, found: &mut Attributes) -> Result<(), ParseError> {
        let pos = self.peek_pos().clone();
        let name = self.attribute_name()?;
        let dampf = if self.peek() == &TokKind::Colon && self.peek_at(1) == &TokKind::Colon {
            self.bump();
            self.bump();
            let name_in_namespace = self.attribute_name()?;
            (name == "dampf").then_some(name_in_namespace)
        } else {
            if !matches!(name.as_str(), "nodiscard" | "fallthrough" | "maybe_unused") {
                return Err(unsupported(&pos, format!("attribute '{name}'")));
            }
            found.standard.push(name);
            None
        };
        // what stands in the parentheses, if it is one token
        let mut argument = None;
        if self.peek() == &TokKind::LParen {
            let end = self.behind(self.i);
            if end == self.i + 3 { argument = Some(self.toks[self.i + 1].clone()); }
            self.i = end;
        }
        let argument = argument.as_ref().map(|t| &t.kind);
        match dampf.as_deref() {
            None => {}
            Some("budget") => {
                // (a number alone, `U` behind it or not)
                let cycles = match argument {
                    Some(TokKind::IntLit(n, IntSuffix::None | IntSuffix::U)) => i64::try_from(*n).ok(),
                    _ => None,
                };
                found.budget = Some(cycles.ok_or_else(|| error(&pos, "DAMPF_BUDGET needs a number of master cycles"))?);
            }
            Some("interrupt") => {
                let kind = match argument { Some(TokKind::Ident(n)) => Interrupt::of(n), _ => None };
                found.interrupt = Some(kind.ok_or_else(|| error(&pos, "DAMPF_INTERRUPT needs 'nmi' or 'irq'"))?);
                self.saw_interrupt = true;
            }
            Some("asm") => {
                let file = match argument {
                    Some(TokKind::StringLit(file)) => &file.shown,
                    Some(TokKind::Refused { message, .. }) if is_about_a_string(message) && !message.starts_with("wide") =>
                        return Err(error(&pos, format!("DAMPF_ASM: {message}"))),
                    _ => return Err(error(&pos, "DAMPF_ASM needs one string, the assembly file: DAMPF_ASM(\"asm/f.s\")")),
                };
                if file.trim().is_empty() {
                    return Err(error(&pos, "DAMPF_ASM needs the name of the assembly file"));
                }
                if found.asm_file.replace(file.clone()).is_some() {
                    return Err(error(&pos, "a function has at most one DAMPF_ASM"));
                }
            }
            Some(name) => return Err(unsupported(&pos, format!("attribute 'dampf::{name}'"))),
        }
        Ok(())
    }

    /// dampf's attributes behind a declarator that is no function definition's.
    fn reject_trailing(&self, dec: &Declared, start: &SourcePos) -> Result<(), ParseError> {
        dec.trailing.iter().try_for_each(|(_, a)| a.reject_dampf(start))
    }

    // ---------- declarations ----------

    /// Whether a declaration can start with this token, also one that dampf does not have.
    fn starts_specifier(&self, t: &TokKind) -> bool {
        match t {
            TokKind::Kw(Keyword::Static | Keyword::Extern | Keyword::Typedef) => true,
            TokKind::Ident(n) => matches!(n.as_str(), "auto" | "constexpr" | "register" | "_Thread_local" | "thread_local"
                | "inline" | "__inline__" | "__inline" | "_Noreturn" | "__stdcall" | "__declspec" | "__attribute__" | "__attribute")
                || self.starts_type(t),
            _ => self.starts_type(t),
        }
    }

    /// True if a type name can start with this token.
    fn starts_type(&self, t: &TokKind) -> bool {
        match t {
            TokKind::Kw(k) => matches!(k, Keyword::Void | Keyword::Struct | Keyword::Union | Keyword::Enum
                | Keyword::Char | Keyword::Short | Keyword::Int | Keyword::Long | Keyword::Signed | Keyword::Unsigned
                | Keyword::Const | Keyword::Volatile),
            TokKind::Ident(n) => is_type_keyword(n) || is_typeof(n) || self.named_type(n).is_some() || matches!(n.as_str(),
                "restrict" | "__restrict__" | "__restrict" | "_Atomic" | "__volatile__" | "_Alignas" | "alignas"),
            _ => false,
        }
    }

    /// The type a name stands for that is no keyword: a typedef, unless a variable hides it.
    fn named_type(&self, name: &str) -> Option<Type> {
        self.typedef_named(name).cloned().or_else(|| builtin_type(name).filter(|_| self.system_headers.is_none()))
    }

    /// Storage class, qualifiers and the type, in any order; `start` is where the declaration starts.
    fn specs(&mut self, start: &SourcePos) -> Result<Specs, ParseError> {
        if self.at_int_main() {
            self.bump();
            return Ok(Specs { storage: Storage::None, ty: Type::Int(I32), is_const: false, is_volatile: false });
        }
        let mut s = Specs { storage: Storage::None, ty: Type::Void, is_const: false, is_volatile: false };
        let mut named = None;
        let mut keywords: Vec<String> = Vec::new();
        loop {
            let pos = self.peek_pos().clone();
            let storage = match self.peek().clone() {
                TokKind::Kw(Keyword::Static) => Storage::Static,
                TokKind::Kw(Keyword::Extern) => Storage::Extern,
                TokKind::Kw(Keyword::Typedef) => Storage::Typedef,
                TokKind::Ident(n) if n == "constexpr" => Storage::Constexpr,
                TokKind::Kw(Keyword::Const) => { self.bump(); s.is_const = true; continue; }
                TokKind::Kw(Keyword::Volatile) => { self.bump(); s.is_volatile = true; continue; }
                TokKind::Kw(Keyword::Struct | Keyword::Union) => { named = Some(self.struct_specifier()?); continue; }
                TokKind::Kw(Keyword::Enum) => { named = Some(self.enum_specifier()?); continue; }
                TokKind::Kw(k) if self.starts_type(self.peek()) => {
                    self.bump();
                    keywords.push(format!("{k:?}").to_lowercase());
                    continue;
                }
                TokKind::Ident(n) if n == "inline" => { self.bump(); continue; } // a hint; dampf decides inlining itself
                TokKind::Ident(n) if is_typeof(&n) => { named = Some(self.typeof_specifier()?); continue; }
                TokKind::Ident(n) if is_type_keyword(&n) => { self.bump(); keywords.push(n); continue; }
                TokKind::Ident(n) if named.is_none() && keywords.is_empty() && self.named_type(&n).is_some() => {
                    named = self.named_type(&n);
                    self.bump();
                    continue;
                }
                TokKind::Ident(n) if self.named_type(&n).is_none() && self.starts_specifier(self.peek()) => {
                    let args = self.peek_at(1) == &TokKind::LParen;
                    let text = if args { self.spelled(self.i, self.behind(self.i + 1)) } else { n.clone() };
                    if n == "_Atomic" && args { self.i = self.behind(self.i + 1); keywords.push(text); continue; }
                    return Err(unsupported(&pos, format!("'{text}'")));
                }
                _ => break,
            };
            if s.storage != Storage::None {
                return Err(error(&pos, "more than one storage class"));
            }
            self.bump();
            s.storage = storage;
        }
        s.ty = match (named, keywords.first()) {
            (Some(_), Some(k)) => return Err(error(start, format!("'{k}' cannot be combined with a type name"))),
            (Some(t), None) => t,
            (None, _) => self.type_of_keywords(&keywords, start)?,
        };
        Ok(s)
    }

    /// The type of C's own type names, of which dampf has only `void`, `char` and `bool`: the others
    /// differ between the PC and the SNES, so only its own headers use them.
    fn type_of_keywords(&self, keywords: &[String], start: &SourcePos) -> Result<Type, ParseError> {
        let words: Vec<&str> = keywords.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["void"] => return Ok(Type::Void),
            ["char"] => return Ok(Type::Int(CHAR)), // text; signed 8 bit as on x86-64
            ["bool" | "_Bool"] => return Ok(Type::Int(U8)), // C23 bool: the same storage as uint8_t
            [] => return Err(error(start, "missing type (C99 has no implicit int)")),
            _ => {}
        }
        for w in &words {
            return Err(match *w {
                "signed" | "unsigned" | "char" | "short" | "int" => continue,
                "long" => subset(start, "'long' is not supported: use int32_t or uint32_t (long is 64 bit on the PC)"),
                "float" | "double" => subset(start, format!("'{w}' is not supported: dampf has no floating point")),
                "bool" | "_Bool" => error(start, format!("'{w}' cannot be combined with another type: write plain '{w}'")),
                _ => unsupported(start, format!("type '{w}'")),
            });
        }
        let bits = if words.contains(&"char") { 8 } else if words.contains(&"short") { 16 } else { 32 };
        let t = IntType::new(bits, !words.contains(&"unsigned"));
        if !self.in_system_header(start) {
            return Err(plain_integer(&words.join(" "), &t, start));
        }
        Ok(Type::Int(t))
    }

    /// The tokens from `from` to before `to` as a message shows them.
    fn spelled(&self, from: usize, to: usize) -> String {
        self.toks[from..to].iter().map(|t| match &t.kind {
            TokKind::Ident(n) => n.clone(),
            TokKind::Kw(k) => format!("{k:?}").to_lowercase(),
            TokKind::IntLit(v, _) => v.to_string(),
            TokKind::LParen => "(".to_string(),
            TokKind::RParen => ")".to_string(),
            TokKind::Star => "*".to_string(),
            TokKind::Comma => ",".to_string(),
            TokKind::StringLit(s) => format!("\"{}\"", s.shown),
            other => format!("{other:?}"),
        }).collect()
    }

    /// C23 `typeof(expr)` and `typeof(type)`: the type, without evaluating anything. An array is a
    /// pointer there. `typeof_unqual` strips `volatile`, the only qualifier a type has here.
    fn typeof_specifier(&mut self) -> Result<Type, ParseError> {
        let unqualified = matches!(self.bump().kind, TokKind::Ident(ref n) if n.contains("unqual"));
        self.expect(&TokKind::LParen, "(")?;
        let ty = if self.starts_type(self.peek()) { self.type_name()? } else { self.value()?.ty() };
        self.expect(&TokKind::RParen, ")")?;
        Ok(match ty {
            Type::Pointer { target, .. } if unqualified => Type::Pointer { target, volatile_target: false },
            other => other,
        })
    }

    /// Reads a declarator and applies it to the specifiers' type.
    fn declarator(&mut self, s: &Specs) -> Result<Declared, ParseError> {
        self.declarator_of(s.ty.clone(), s.is_const, s.is_volatile)
    }

    /// C reads declarators inside out: `T *a[3]` is an array of pointers, `T (*p)[3]` a pointer to
    /// an array. Port of `AstBuilder.declare`, which has the place of most errors at the name or the
    /// parenthesis behind the `*`s.
    fn declarator_of(&mut self, base: Type, base_const: bool, base_volatile: bool) -> Result<Declared, ParseError> {
        let start = self.peek_pos().clone();
        let mut object_const = base_const;
        let (mut ty, pointers) = self.pointers(base, base_volatile, &mut object_const)?;
        if self.at_extension() {
            return Err(unsupported(&start, "attributes and extensions in declarators"));
        }
        if base_volatile && !pointers {
            return Err(unsupported(&start, "volatile variables (only pointers to volatile memory)"));
        }
        let pos = self.peek_pos().clone();
        if self.peek() == &TokKind::LParen {
            // The suffixes after the parentheses apply first, then the declarator inside them.
            let inner = self.i + 1;
            self.i = self.behind(self.i);
            let mut dims = Vec::new();
            while self.peek() == &TokKind::LBracket && !self.at_attribute(self.i) {
                dims.push(self.dimension(&pos)?.ok_or_else(|| unsupported(&pos, "this kind of array declarator"))?);
            }
            if self.peek() == &TokKind::LParen {
                return Err(unsupported(&pos, "this kind of declarator (function pointers, bit fields)"));
            }
            let after = self.i;
            ty = arrays_of(ty, &dims);
            if !dims.is_empty() {
                object_const = const_elements(&ty, base_const, object_const);
            }
            self.i = inner;
            let mut d = self.declarator_of(ty, object_const, false)?;
            self.expect(&TokKind::RParen, ")")?;
            self.i = after;
            self.trailing_attributes(&mut d.trailing)?;
            return Ok(d);
        }
        let name = self.ident()?;
        let mut dims: Vec<i32> = Vec::new();
        let mut params = None;
        let mut trailing = Vec::new();
        loop {
            self.trailing_attributes(&mut trailing)?;
            match self.peek() {
                TokKind::LBracket if params.is_some() => return Err(unsupported(&pos, "functions returning arrays")),
                TokKind::LBracket => dims.push(match self.dimension(&pos)? {
                    Some(n) => n,
                    None if dims.is_empty() => -1,
                    None => return Err(error(&pos, "only the first dimension of an array may be left out")),
                }),
                TokKind::LParen if params.is_some() || !dims.is_empty() =>
                    return Err(unsupported(&pos, "this kind of function declarator")),
                TokKind::LParen => params = Some(self.parameters()?),
                _ => break,
            }
        }
        if self.at_extension() {
            return Err(unsupported(&start, "attributes and extensions in declarators"));
        }
        ty = arrays_of(ty, &dims);
        if !dims.is_empty() {
            object_const = const_elements(&ty, base_const, object_const);
        }
        Ok(Declared { name, ty, object_const, pos, params, trailing })
    }

    /// GNU's attributes and the assembly name of a variable.
    fn at_extension(&self) -> bool {
        self.at_asm() || matches!(self.peek(), TokKind::Ident(n) if n == "__attribute__" || n == "__attribute")
    }

    fn trailing_attributes(&mut self, out: &mut Vec<(SourcePos, Attributes)>) -> Result<(), ParseError> {
        if self.at_attribute(self.i) {
            let pos = self.peek_pos().clone();
            out.push((pos, self.attributes()?));
        }
        Ok(())
    }

    /// The `*`s of a declarator. `object_const` says afterwards whether the last one is `* const`;
    /// without a `*` it stays. Returns whether there were any.
    fn pointers(&mut self, mut ty: Type, volatile: bool, object_const: &mut bool) -> Result<(Type, bool), ParseError> {
        let start = self.peek_pos().clone();
        let mut pointers = false;
        while self.eat(&TokKind::Star) {
            ty = Type::Pointer { target: Box::new(ty), volatile_target: volatile && !pointers };
            pointers = true;
            *object_const = false; // a pointer is const only if its own qualifier says so
            while let Some(q) = self.qualifier() {
                if q != "const" {
                    return Err(unsupported(self.peek_pos(), format!("'{q}' on a pointer itself")));
                }
                self.bump();
                *object_const = true;
            }
        }
        if self.peek() == &TokKind::Caret {
            return Err(unsupported(&start, "this kind of pointer"));
        }
        Ok((ty, pointers))
    }

    /// The type qualifier at the cursor.
    fn qualifier(&self) -> Option<String> {
        match self.peek() {
            TokKind::Kw(Keyword::Const) => Some("const".to_string()),
            TokKind::Kw(Keyword::Volatile) => Some("volatile".to_string()),
            TokKind::Ident(n) if matches!(n.as_str(), "restrict" | "__restrict__" | "__restrict" | "_Atomic" | "__volatile__") =>
                Some(n.clone()),
            _ => None,
        }
    }

    /// One `[N]` of a declarator whose place is `pos`; `None` for `[]`.
    fn dimension(&mut self, pos: &SourcePos) -> Result<Option<i32>, ParseError> {
        self.bump();
        if self.eat(&TokKind::RBracket) {
            return Ok(None);
        }
        if self.peek() == &TokKind::Kw(Keyword::Static) || self.qualifier().is_some()
            || self.peek() == &TokKind::Star && self.peek_at(1) == &TokKind::RBracket
        {
            return Err(unsupported(pos, "this kind of array declarator"));
        }
        let at = self.peek_pos().clone();
        let n = self.assign()?;
        let n = self.rvalue(n);
        let n = fold(&n.e).filter(|n| (1..=i32::MAX as i64).contains(n))
            .ok_or_else(|| error(&at, "an array size must be a positive integer constant"))?;
        self.expect(&TokKind::RBracket, "]")?;
        Ok(Some(n as i32))
    }

    /// A type name, as in a cast or `sizeof`: specifiers and `*`s.
    fn type_name(&mut self) -> Result<Type, ParseError> {
        let start = self.peek_pos().clone();
        let s = self.specs(&start)?;
        if s.storage != Storage::None {
            return Err(ParseError { syntax: true, ..error(&start, "a storage class in a type name") });
        }
        let at = self.peek_pos().clone();
        let mut ty = s.ty;
        let mut pointers = false;
        while self.eat(&TokKind::Star) {
            ty = Type::Pointer { target: Box::new(ty), volatile_target: s.is_volatile && !pointers };
            pointers = true;
            while self.qualifier().is_some() { self.bump(); }
        }
        if matches!(self.peek(), TokKind::LBracket | TokKind::LParen) {
            return Err(unsupported(&at, "this kind of type name"));
        }
        if s.is_volatile && !pointers {
            return Err(unsupported(&start, "volatile values (only pointers to volatile memory)"));
        }
        Ok(ty)
    }

    /// The parameter list of a function, from its `(` to behind its `)`.
    fn parameters(&mut self) -> Result<Vec<Param>, ParseError> {
        let end = self.behind(self.i) - 1;
        self.expect(&TokKind::LParen, "(")?;
        let mut params = Vec::new();
        if self.eat(&TokKind::RParen) {
            return Ok(params); // C23: f() means f(void)
        }
        if self.toks[end - 1].kind == TokKind::Ellipsis {
            return Err(subset(self.peek_pos(), "variadic functions are not supported"));
        }
        loop {
            let start = self.peek_pos().clone();
            if !self.starts_specifier(&self.toks[self.behind_attributes()].kind) {
                return Err(error(&start, "missing parameter type"));
            }
            let attributes = self.attributes()?;
            attributes.reject_dampf(&start)?;
            let s = self.specs(&start)?;
            if s.storage != Storage::None {
                return Err(error(&start, "storage class on a parameter"));
            }
            let unnamed = self.at_unnamed();
            let (name, ty, pos) = if unnamed && self.peek() == &TokKind::Star {
                // Java fault f: a `volatile` in front is lost here, and kept where the parameter has a name
                let mut ty = s.ty;
                while self.peek() == &TokKind::Star || self.qualifier().is_some() {
                    if self.bump().kind == TokKind::Star {
                        ty = Type::Pointer { target: Box::new(ty), volatile_target: false };
                    }
                }
                if !matches!(self.peek(), TokKind::Comma | TokKind::RParen) {
                    return Err(unsupported(&start, "this kind of parameter"));
                }
                (None, ty, start)
            } else if unnamed {
                if !matches!(self.peek(), TokKind::Comma | TokKind::RParen) {
                    return Err(unsupported(&start, "this kind of parameter"));
                }
                if s.ty == Type::Void {
                    if !params.is_empty() || self.peek() != &TokKind::RParen {
                        return Err(error(&start, "'void' must be the only parameter"));
                    }
                    self.bump();
                    return Ok(params);
                }
                (None, s.ty, start)
            } else {
                let at = self.peek_pos().clone();
                let d = self.declarator(&s)?;
                self.reject_trailing(&d, &at)?;
                if d.params.is_some() {
                    return Err(unsupported(&start, "function pointers"));
                }
                (Some(d.name), d.ty, d.pos)
            };
            let ty = match ty {
                // an array parameter is a pointer
                Type::Array { element, .. } => Type::Pointer { target: element, volatile_target: false },
                Type::Struct { .. } =>
                    return Err(subset(&pos, "structs passed by value are not supported: pass a pointer")),
                Type::Void => return Err(error(&pos, "a parameter cannot have type void")),
                other => other,
            };
            params.push(Param { name, ty, pos, maybe_unused: attributes.has("maybe_unused") });
            if !self.eat(&TokKind::Comma) { break; }
        }
        self.expect(&TokKind::RParen, ")")?;
        Ok(params)
    }

    /// Whether a parameter's declarator has no name: `uint8_t *`, `uint8_t[]`, `uint8_t (*)(void)`.
    fn at_unnamed(&self) -> bool {
        let mut i = self.i;
        while matches!(self.toks[i].kind, TokKind::Star | TokKind::LParen | TokKind::Caret | TokKind::Kw(Keyword::Const | Keyword::Volatile))
            || matches!(&self.toks[i].kind, TokKind::Ident(n) if matches!(n.as_str(), "restrict" | "__restrict__" | "__restrict"))
        {
            i += 1;
        }
        !matches!(self.toks[i].kind, TokKind::Ident(_))
    }

    fn typedef(&mut self, dec: Declared, specs: &mut Specs) {
        let mut ty = dec.ty;
        // An enum without a tag is shown by its first typedef name, also in its enumerators.
        if let Type::Enum { display, signed_values } = &ty && display.starts_with("enum <anonymous at ") {
            let def = self.enums[display].clone();
            let names: HashSet<String> = def.values.iter().map(|(n, _)| n.clone()).collect();
            let display = self.enum_display(&dec.name, def);
            self.name_enumerators(|n| names.contains(n), &display);
            ty = Type::Enum { display, signed_values: *signed_values };
            specs.ty = ty.clone();
        }
        self.typedefs.insert(dec.name, ty);
    }

    /// A global variable after its declarator, with its initializer.
    fn global_variable(&mut self, dec: Declared, s: &Specs) -> Result<(), ParseError> {
        let Declared { name, ty, object_const, pos, .. } = dec;
        if ty == Type::Void {
            return Err(error(&pos, format!("variable '{name}' has type void")));
        }
        let constexpr = s.storage == Storage::Constexpr;
        if constexpr { self.check_constexpr(&ty, &pos)?; }
        let shared = s.storage != Storage::Static && !constexpr;
        // what this file knows under the name, else what another file defines or declares
        let known = self.scopes[0].get(&name).cloned()
            .or_else(|| self.extern_globals.get(&name).filter(|_| shared).cloned().map(Named::Var));
        let var = match known {
            Some(Named::Var(old)) => {
                // One declaration may give the size of an array that the other leaves out. The
                // variable keeps its label, so earlier uses stay valid.
                let open = |t: &Type| matches!(t, Type::Array { length, .. } if *length < 0);
                let element = |t: &Type| match t { Type::Array { element, .. } => Some(element.clone()), _ => None };
                if old.ty == ty {
                    old
                } else if element(&ty).is_some() && element(&ty) == element(&old.ty) && (open(&ty) || open(&old.ty)) {
                    if open(&ty) { old } else { self.replace_global(&old, ty, None) }
                } else {
                    return Err(error(&pos, format!("conflicting types for '{name}' (first declared at {})", old.pos)));
                }
            }
            Some(_) => return Err(error(&pos, format!("'{name}' is already declared as a function"))),
            None => {
                let label = self.unique_label("_g_", &name);
                let v = Arc::new(Variable {
                    name: name.clone(), label, ty, kind: Kind::Global, pos: pos.clone(),
                    read_only: object_const || constexpr, const_value: None,
                });
                self.globals.push(v.clone());
                if shared {
                    self.extern_globals.insert(name.clone(), v.clone());
                }
                v
            }
        };
        self.scopes[0].insert(name.clone(), Named::Var(var.clone()));
        if s.storage != Storage::Extern {
            // Repeated (tentative) definitions are fine within one file; in two files they are a
            // link error with gcc (-fno-common, the default since gcc 10).
            let (unit, first) = self.defined_globals.entry(var.label.clone()).or_insert_with(|| (self.unit, pos.clone()));
            if *unit != self.unit {
                return Err(error(&pos, format!("redefinition of '{name}' (first defined at {first}); declare it extern in \
                    all files but one")));
            }
        }
        if self.eat(&TokKind::Assign) {
            if s.storage == Storage::Extern {
                return Err(error(self.peek_pos(), "an extern declaration cannot have an initializer"));
            }
            if self.initial_values.iter().any(|(v, _)| Arc::ptr_eq(v, &var)) {
                return Err(error(self.peek_pos(), format!("'{name}' is initialised twice")));
            }
            // Java fault i: nobody asks for the size behind an initializer, so `struct open x = { };` passes
            self.static_init(var, constexpr)?;
        } else if s.storage != Storage::Extern && !self.complete(&var.ty) {
            return Err(error(&pos, format!("the size of '{name}' is unknown")));
        }
        Ok(())
    }

    fn check_constexpr(&self, ty: &Type, pos: &SourcePos) -> Result<(), ParseError> {
        if self.peek() != &TokKind::Assign {
            return Err(error(pos, "a constexpr object needs an initializer"));
        }
        if !is_number(ty) {
            return Err(error(pos, "constexpr is only supported for scalar integer types"));
        }
        Ok(())
    }

    /// Replaces an object of static storage by the same one with a completed type or a constexpr
    /// value, wherever it is known.
    fn replace_global(&mut self, old: &Arc<Variable>, ty: Type, const_value: Option<i64>) -> Arc<Variable> {
        let new = Arc::new(Variable {
            name: old.name.clone(), label: old.label.clone(), ty, kind: old.kind, pos: old.pos.clone(),
            read_only: old.read_only, const_value,
        });
        for v in &mut self.globals {
            if Arc::ptr_eq(v, old) { *v = new.clone(); }
        }
        for (v, _) in &mut self.initial_values {
            if Arc::ptr_eq(v, old) { *v = new.clone(); }
        }
        for named in self.scopes.iter_mut().flat_map(|s| s.values_mut()) {
            if matches!(named, Named::Var(v) if Arc::ptr_eq(v, old)) { *named = Named::Var(new.clone()); }
        }
        if let Some(v) = self.extern_globals.get_mut(&new.name).filter(|v| Arc::ptr_eq(v, old)) { *v = new.clone(); }
        new
    }

    /// Reads the initializer of an object of static storage that is already in `globals`, and
    /// completes an array's size from it. Returns the variable as it is then.
    fn static_init(&mut self, var: Arc<Variable>, constexpr: bool) -> Result<Arc<Variable>, ParseError> {
        let pos = self.peek_pos().clone();
        let mut items = Vec::new();
        let length = self.initialize(&var.ty, 0, &mut items)?;
        let ty = match &var.ty {
            Type::Array { element, length: -1 } => Type::Array { element: element.clone(), length },
            other => other.clone(),
        };
        let const_value = match items.as_slice() {
            [item] if constexpr && item.address.is_none() => Some(item.value),
            _ if constexpr => return Err(error(&pos, "the initializer of a constexpr object must be a constant")),
            _ => None,
        };
        let var = if ty != var.ty || constexpr { self.replace_global(&var, ty, const_value) } else { var };
        self.initial_values.push((var.clone(), Init { items }));
        Ok(var)
    }

    // ---------- initializers ----------

    /// Records the initial contents of an object of type `ty` at `offset`. Returns the number of
    /// top-level elements given: the length of an array whose size was left out. Mirrors
    /// `AstBuilder.initialize`.
    fn initialize(&mut self, ty: &Type, offset: i32, items: &mut Vec<InitItem>) -> Result<i32, ParseError> {
        let pos = self.peek_pos().clone();
        if self.peek() == &TokKind::LBrace {
            let count = self.list_length(&pos)?;
            self.bump();
            let n = if is_scalar_type(ty) {
                if count != 1 {
                    return Err(error(&pos, "a scalar needs exactly one initializer"));
                }
                let n = self.initialize(ty, offset, items)?;
                self.eat(&TokKind::Comma);
                n
            } else {
                self.aggregate(ty, offset, items, true)?
            };
            if !self.eat(&TokKind::RBrace) {
                return Err(error(self.peek_pos(), "too many initializers"));
            }
            return Ok(n);
        }
        if let (Type::Array { element, length }, true) = (ty, self.at_string_initializer()) {
            let bytes = self.string_literal()?.bytes;
            let n = if *length < 0 { bytes.len() as i32 + 1 } else { *length };
            if self.storage(element).is_none_or(|t| t.bits != 8) || bytes.len() as i32 > n {
                return Err(error(&pos, "string literal does not fit"));
            }
            for (i, b) in bytes.iter().enumerate() {
                items.push(InitItem::number(offset + i as i32, 1, *b as i8 as i64));
            }
            return Ok(n);
        }
        if !is_scalar_type(ty) {
            if let (Type::Array { .. }, TokKind::Refused { message, subset: false }) = (ty, self.peek())
                && is_about_a_string(message) {
                return Err(error(&pos, message.clone()));
            }
            return Err(error(&pos, "an array or struct needs a brace initializer"));
        }
        let v = self.assign()?;
        let v = self.rvalue(v);
        items.push(self.scalar_init(ty, v, offset, &pos)?);
        Ok(1)
    }

    /// The number of initializers in the list whose `{` is at the cursor.
    fn list_length(&self, pos: &SourcePos) -> Result<usize, ParseError> {
        let mut i = self.i + 1;
        let mut count = 0;
        while !matches!(self.toks[i].kind, TokKind::RBrace | TokKind::Eof) {
            count += 1;
            if matches!(self.toks[i].kind, TokKind::Dot | TokKind::LBracket)
                || matches!((&self.toks[i].kind, &self.toks[i + 1].kind), (TokKind::Ident(_), TokKind::Colon))
            {
                return Err(unsupported(pos, "designated initializers"));
            }
            while !matches!(self.toks[i].kind, TokKind::Comma | TokKind::RBrace | TokKind::Eof) { i = self.behind(i); }
            if self.toks[i].kind == TokKind::Comma { i += 1; }
        }
        Ok(count)
    }

    /// A string literal that is a whole initializer (not the start of an expression).
    fn at_string_initializer(&self) -> bool {
        let n = (0..).take_while(|k| matches!(self.peek_at(*k), TokKind::StringLit(_))).count();
        n > 0 && matches!(self.peek_at(n), TokKind::Comma | TokKind::Semi | TokKind::RBrace)
    }

    /// Fills an array or struct from the initializers at the cursor, up to the `}` of the list at
    /// most, with C's brace elision: an aggregate member without its own braces takes as many
    /// values as it needs. Mirrors `AstBuilder.aggregate`.
    fn aggregate(
        &mut self, ty: &Type, offset: i32, items: &mut Vec<InitItem>, outermost: bool,
    ) -> Result<i32, ParseError> {
        match ty {
            Type::Array { element, length } => {
                let open = *length < 0;
                if open && !outermost {
                    return Err(error(self.peek_pos(), "only the outermost array may leave its size out"));
                }
                let size = self.size_of(element);
                let mut n = 0;
                while (open || n < *length) && self.peek() != &TokKind::RBrace {
                    let start = self.i;
                    self.member_init(element, offset + n * size, items)?;
                    if self.i == start {
                        return Err(error(self.peek_pos(), "too many initializers")); // an element without fields
                    }
                    n += 1;
                }
                Ok(n)
            }
            Type::Struct { name } => {
                // (an incomplete struct has no field, so each value is one too many, as dampf says it)
                let fields = self.struct_defs.get(name).cloned().unwrap_or_default();
                let mut at = offset;
                for (_, field) in &fields {
                    if self.peek() == &TokKind::RBrace { break; }
                    self.member_init(field, at, items)?;
                    at += self.size_of(field);
                }
                Ok(1)
            }
            _ => unreachable!("{} is no aggregate", ty.name()),
        }
    }

    /// The initializer of one element or field, and the comma behind it.
    fn member_init(&mut self, ty: &Type, offset: i32, items: &mut Vec<InitItem>) -> Result<(), ParseError> {
        let string = matches!(ty, Type::Array { .. }) && self.at_string_initializer();
        if self.peek() != &TokKind::LBrace && !string && !is_scalar_type(ty) {
            self.aggregate(ty, offset, items, false)?; // brace elision
            return Ok(());
        }
        self.initialize(ty, offset, items)?;
        if !self.eat(&TokKind::Comma) && self.peek() != &TokKind::RBrace {
            return Err(self.err(format!("expected , or }}, got {:?}", self.peek())));
        }
        Ok(())
    }

    /// One scalar of static data: a number or an address constant. Mirrors `AstBuilder.scalarInit`.
    fn scalar_init(&mut self, ty: &Type, v: Value, offset: i32, pos: &SourcePos) -> Result<InitItem, ParseError> {
        self.constant_fits(&v, ty, pos);
        let v = self.assign_convert(v, ty, pos)?.e;
        if let Type::Pointer { .. } = ty {
            return self.address_constant(&v, offset)
                .ok_or_else(|| error(pos, "the initializer of a static pointer must be a constant address"));
        }
        let k = fold(&v).ok_or_else(|| error(pos, "the initializer of a static object must be a constant"))?;
        Ok(InitItem::number(offset, self.size_of(ty), k))
    }

    /// `&global`, an array name, a string literal, plus a constant offset; or the null pointer.
    fn address_constant(&self, e: &Expr, offset: i32) -> Option<InitItem> {
        match e {
            Expr::Unsupported { name: "PointerCast", operands, const_value, .. } => match operands.first() {
                Some(op) if fold(op) == Some(0) => Some(InitItem::number(offset, 4, 0)),
                Some(op) => self.address_constant(op, offset),
                None => const_value.filter(|k| *k == 0).map(|_| InitItem::number(offset, 4, 0)),
            },
            Expr::Decay { array, .. } => self.lvalue_address(array, offset),
            Expr::AddressOf { lvalue, .. } => self.lvalue_address(lvalue, offset),
            Expr::PointerAdd { pointer, offset: by, subtract, ty: Type::Pointer { target, .. }, .. } => {
                let by = fold(by)? * self.size_of(target) as i64;
                let base = self.address_constant(pointer, offset)?;
                Some(InitItem::address(offset, base.address?, base.address_offset + if *subtract { -by } else { by }))
            }
            _ if matches!(e.ty(), Type::Array { .. }) => self.lvalue_address(e, offset),
            _ => None,
        }
    }

    fn lvalue_address(&self, e: &Expr, offset: i32) -> Option<InitItem> {
        match e {
            Expr::Var { var, .. } if matches!(var.kind, Kind::Global | Kind::StaticLocal) =>
                Some(InitItem::address(offset, var.clone(), 0)),
            Expr::Index { base, index, ty, .. } if matches!(base.ty(), Type::Array { .. }) => {
                let base = self.lvalue_address(base, offset)?;
                let by = fold(index)? * self.size_of(ty) as i64;
                Some(InitItem::address(offset, base.address?, base.address_offset + by))
            }
            Expr::Member { base, field, .. } => {
                let Type::Struct { name } = base.ty() else { return None };
                let before = self.struct_defs.get(&name)?.iter().take_while(|(n, _)| n != field);
                let by: i64 = before.map(|(_, t)| self.size_of(t) as i64).sum();
                let base = self.lvalue_address(base, offset)?;
                Some(InitItem::address(offset, base.address?, base.address_offset + by))
            }
            _ => None,
        }
    }

    // ---------- functions ----------

    /// Declares the function `dec` in this file, and returns its label.
    fn declare_function(&mut self, dec: &Declared, is_static: bool) -> Result<String, ParseError> {
        let Declared { name, ty, pos, params, .. } = dec;
        let param_types: Vec<Type> = params.iter().flatten().map(|p| p.ty.clone()).collect();
        let known = self.scopes[0].get(name).cloned()
            .or_else(|| self.extern_functions.get(name).filter(|_| !is_static).cloned().map(Named::Function));
        let label = match known {
            Some(Named::Function(label)) => {
                let first = &self.functions[&label];
                if first.return_type != *ty || first.param_types != param_types {
                    return Err(error(pos, format!("conflicting types for '{name}' (first declared at {})", first.pos)));
                }
                label
            }
            Some(_) => return Err(error(pos, format!("'{name}' is already declared as a variable"))),
            None => {
                // a `static` function has its name for itself: another file's gets another label
                let label = self.unique_label("_f_", name);
                if !is_static {
                    self.extern_functions.insert(name.clone(), label.clone());
                }
                let return_type = ty.clone();
                self.functions.insert(label.clone(), Signature {
                    name: name.clone(), return_type, param_types, pos: pos.clone(), nodiscard: false,
                });
                label
            }
        };
        self.scopes[0].insert(name.clone(), Named::Function(label.clone()));
        Ok(label)
    }

    /// The function with this label while it is only declared.
    fn declared_function(&self, label: String, pos: SourcePos) -> Function {
        let f = &self.functions[&label];
        Function {
            name: f.name.clone(), return_type: f.return_type.clone(), param_types: f.param_types.clone(), label,
            definition_pos: pos.clone(), pos, params: Vec::new(), locals: Vec::new(), body: None, interrupt: None, asm_file: None,
            budget: None, irq_hdma: LineHdma::default(),
        }
    }

    /// A function definition behind its attributes; `start` is where those start.
    fn function_definition(&mut self, prog: &mut Program, leading: Attributes, start: SourcePos) -> Result<(), ParseError> {
        let specs = self.specs(&start)?;
        if specs.storage == Storage::Typedef {
            return Err(error(&start, "a function definition cannot be a typedef"));
        }
        let mut dec = self.declarator(&specs)?;
        let mut asm_file = None;
        for (at, a) in std::mem::take(&mut dec.trailing) {
            if let Some(name) = a.standard.first() {
                return Err(error(&at, format!("attribute '{name}' belongs in front of the function, not after the parameter list")));
            }
            if a.budget.is_some() || a.interrupt.is_some() {
                a.reject_dampf(&at)?;
            }
            if a.asm_file.is_some() && asm_file.is_some() {
                return Err(error(&at, "a function has at most one DAMPF_ASM"));
            }
            asm_file = asm_file.or(a.asm_file);
        }
        let Some(parameters) = &dec.params else { return Err(error(&start, "expected a function")) };
        if matches!(dec.ty, Type::Struct { .. }) {
            return Err(subset(&dec.pos, "structs returned by value are not supported"));
        }
        let no_handler = dec.ty != Type::Void || !parameters.is_empty();
        let label = self.declare_function(&dec, specs.storage == Storage::Static)?;
        let Declared { name, pos, params, .. } = dec;
        let index = prog.functions.iter().position(|f| f.label == label).unwrap_or(prog.functions.len());
        match prog.functions.get(index) {
            Some(f) if f.body.is_some() =>
                return Err(error(&pos, format!("redefinition of '{name}' (first defined at {})", f.definition_pos))),
            Some(_) => {}
            None => prog.functions.push(self.declared_function(label.clone(), pos.clone())),
        }
        if leading.interrupt.is_some() && no_handler {
            return Err(error(&pos, format!("an interrupt handler must be 'void {name}(void)' (DAMPF_INTERRUPT)")));
        }
        self.functions.get_mut(&label).expect("just declared").nodiscard |= leading.has("nodiscard");
        // The label's stem goes into the labels of the locals.
        self.current_function_name = Some(label["_f_".len()..].to_string());
        self.current_return_type = Some(prog.functions[index].return_type.clone());
        self.current_interrupt = leading.interrupt;
        self.irq_hdma = LineHdma::default();
        self.current_locals.clear();
        self.scopes.truncate(1);
        self.scopes.push(HashMap::default());
        let mut variables = Vec::new();
        for p in params.into_iter().flatten() {
            let Some(name) = p.name else {
                return Err(error(&p.pos, "parameter name missing in a function definition"));
            };
            let label = self.local_label("_l_", &name);
            if self.scopes[1].contains_key(&name) {
                return Err(error(&p.pos, format!("duplicate parameter '{name}'")));
            }
            let var = Arc::new(Variable {
                name: name.clone(), label, ty: p.ty, kind: Kind::Param, pos: p.pos, read_only: false, const_value: None,
            });
            self.declare(&name, Named::Var(var.clone()));
            if !p.maybe_unused { self.possibly_unused.push(var.clone()); }
            variables.push(var);
        }
        let body = self.block()?;
        self.scopes.pop();
        let f = &mut prog.functions[index];
        f.definition_pos = pos;
        f.params = variables;
        f.locals = std::mem::take(&mut self.current_locals);
        f.body = Some(body);
        f.interrupt = leading.interrupt;
        f.asm_file = asm_file;
        f.budget = leading.budget;
        f.irq_hdma = self.irq_hdma;
        self.report_unused()
    }

    fn ident(&mut self) -> Result<String, ParseError> {
        if let TokKind::Ident(_) = self.peek() {
            let tok = self.bump();
            if let TokKind::Ident(name) = &tok.kind { Ok(name.clone()) } else { unreachable!() }
        } else {
            Err(self.err("expected identifier"))
        }
    }

    // ---------- statements ----------

    fn block(&mut self) -> Result<Stmt, ParseError> {
        let open = self.expect(&TokKind::LBrace, "{")?;
        self.scopes.push(HashMap::default());
        let mut statements = Vec::new();
        while self.peek() != &TokKind::RBrace {
            if self.at_declaration() {
                self.local_declaration(&mut statements)?;
            } else {
                statements.extend(self.statement()?);
            }
        }
        let end = self.expect(&TokKind::RBrace, "}")?;
        self.scopes.pop();
        Ok(Stmt::Block { statements, pos: open, end })
    }

    /// Whether a declaration follows and not a statement. An attribute only stands in front of one.
    fn at_declaration(&self) -> bool {
        let label = matches!((self.peek(), self.peek_at(1)), (TokKind::Ident(_), TokKind::Colon));
        self.at_attribute(self.i) || self.at_static_assert() || !label && self.starts_specifier(self.peek())
    }

    /// A declaration in a block, whose initializers become statements. One without an initializer gives
    /// none: the variable is in the function's list of locals.
    fn local_declaration(&mut self, out: &mut Vec<Stmt>) -> Result<(), ParseError> {
        if self.at_static_assert() {
            return self.static_assert();
        }
        let start = self.peek_pos().clone();
        let attributes = self.attributes()?;
        attributes.reject_dampf(&start)?;
        if self.peek() == &TokKind::Semi {
            self.bump();
            if attributes.has("fallthrough") {
                out.push(Stmt::Fallthrough { pos: start });
            } else if let Some(name) = attributes.standard.first() {
                return Err(error(&start, format!("'[[{name}]];' has no meaning as a declaration on its own")));
            }
            return Ok(());
        }
        if !self.starts_specifier(self.peek()) {
            return Err(self.err(format!("expected a declaration, got {:?}", self.peek())));
        }
        self.declared_locals(&start, attributes.has("maybe_unused"), out)
    }

    /// The local variables of a declaration from its specifiers on, up to behind its `;`; `start` is
    /// where the declaration starts.
    fn declared_locals(&mut self, start: &SourcePos, maybe_unused: bool, out: &mut Vec<Stmt>) -> Result<(), ParseError> {
        let s = self.specs(start)?;
        if s.storage == Storage::Extern {
            return Err(unsupported(start, "'extern' inside a function"));
        }
        if self.eat(&TokKind::Semi) {
            return Ok(());
        }
        loop {
            let at = self.peek_pos().clone();
            let d = self.declarator(&s)?;
            self.reject_trailing(&d, &at)?;
            if d.params.is_some() {
                return Err(unsupported(&at, "function declarations inside a function"));
            }
            if s.storage == Storage::Typedef {
                return Err(unsupported(&at, "typedef inside a function"));
            }
            self.local_variable(d, s.storage, start, maybe_unused, out)?;
            if !self.eat(&TokKind::Comma) { break; }
        }
        self.expect(&TokKind::Semi, ";")?;
        Ok(())
    }

    /// One local variable behind its declarator. A `static` or `constexpr` one is a global with a name
    /// only its block sees. An automatic array or struct with an initializer is copied from a hidden
    /// template in ROM.
    fn local_variable(
        &mut self, d: Declared, storage: Storage, start: &SourcePos, maybe_unused: bool, out: &mut Vec<Stmt>,
    ) -> Result<(), ParseError> {
        let Declared { name, ty, object_const, pos, .. } = d;
        if ty == Type::Void {
            return Err(error(&pos, format!("variable '{name}' has type void")));
        }
        if self.scopes.last().is_some_and(|s| s.contains_key(&name)) {
            return Err(error(&pos, format!("redeclaration of '{name}'")));
        }
        let unknown_size = |ty: &Type, p: &Parser| if p.complete(ty) { Ok(()) } else {
            Err(error(&pos, format!("the size of '{name}' is unknown")))
        };
        if storage != Storage::None {
            let constexpr = storage == Storage::Constexpr;
            if constexpr { self.check_constexpr(&ty, &pos)?; }
            let label = self.local_label("_sl_", &name);
            let mut var = self.static_object(name.clone(), label, ty, &pos, object_const || constexpr);
            if self.eat(&TokKind::Assign) {
                var = self.static_init(var, constexpr)?; // (Java fault i: as for a global)
            } else {
                unknown_size(&var.ty, self)?;
            }
            self.declare(&name, Named::Var(var));
            return Ok(());
        }
        let assign = |var: &Arc<Variable>, value: Expr| Stmt::Expr {
            expr: Expr::Assign {
                target: Box::new(Expr::Var { var: var.clone(), pos: pos.clone() }),
                value: Box::new(value),
                pos: pos.clone(),
            },
            pos: start.clone(),
        };
        let initialised = self.eat(&TokKind::Assign);
        if initialised && (!is_scalar_type(&ty) || self.peek() == &TokKind::LBrace) {
            let label = self.local_label("_sl_", &format!("{name}__init"));
            let template = self.static_object(format!("{name} (initial value)"), label, ty, &pos, true);
            let template = self.static_init(template, false)?;
            if self.size_of(&template.ty) == 0 {
                // (dampf ends with an exception here)
                return Err(error(&pos, format!("the size of '{name}' is unknown")));
            }
            let var = self.automatic(&name, template.ty.clone(), &pos, maybe_unused);
            self.written.insert(var.label.clone());
            out.push(assign(&var, Expr::Var { var: template, pos: pos.clone() }));
            return Ok(());
        }
        unknown_size(&ty, self)?;
        // C: the variable is in scope inside its own initializer.
        let var = self.automatic(&name, ty, &pos, maybe_unused);
        if initialised {
            let value_start = self.peek_pos().clone();
            let value = self.assign()?;
            let value = self.rvalue(value);
            self.constant_fits(&value, &var.ty, &value_start);
            let value = self.assign_convert(value, &var.ty, &value_start)?;
            self.written.insert(var.label.clone());
            out.push(assign(&var, value.e));
        }
        Ok(())
    }

    /// A new object of static storage that belongs to a function. It is not in scope yet.
    fn static_object(&mut self, name: String, label: String, ty: Type, pos: &SourcePos, read_only: bool) -> Arc<Variable> {
        let v = Arc::new(Variable {
            name, label, ty, kind: Kind::StaticLocal, pos: pos.clone(), read_only, const_value: None,
        });
        self.globals.push(v.clone());
        v
    }

    /// A new automatic variable of the current function, in scope from here on.
    fn automatic(&mut self, name: &str, ty: Type, pos: &SourcePos, maybe_unused: bool) -> Arc<Variable> {
        let label = self.local_label("_l_", name);
        let v = self.hidden_local(name, label, ty, pos);
        self.declare(name, Named::Var(v.clone()));
        if !maybe_unused { self.possibly_unused.push(v.clone()); }
        v
    }

    /// A new automatic variable of the current function that no name in the program stands for.
    fn hidden_local(&mut self, name: &str, label: String, ty: Type, pos: &SourcePos) -> Arc<Variable> {
        let v = Arc::new(Variable {
            name: name.to_string(), label, ty, kind: Kind::Local, pos: pos.clone(), read_only: false, const_value: None,
        });
        self.current_locals.push(v.clone());
        v
    }

    /// A statement; `None` for an empty one.
    fn statement(&mut self) -> Result<Option<Stmt>, ParseError> {
        let pos = self.peek_pos().clone();
        if self.at_declaration() {
            return Err(self.err("a declaration where a statement is needed"));
        }
        if self.at_asm() {
            return Err(unsupported(&pos, "this statement"));
        }
        if let TokKind::Ident(name) = self.peek() {
            if self.peek_at(1) == &TokKind::Colon || name == "__label__" {
                return Err(unsupported(&pos, "labels and goto"));
            }
            if name == "goto" {
                return Err(unsupported(&pos, "'goto'"));
            }
        }
        Ok(Some(match self.peek() {
            TokKind::LBrace => self.block()?,
            TokKind::Semi => {
                self.bump();
                return Ok(None);
            }
            TokKind::Kw(Keyword::Return) => {
                self.bump();
                let value = self.returned(&pos)?;
                self.expect(&TokKind::Semi, ";")?;
                Stmt::Return { value, pos }
            }
            TokKind::Kw(Keyword::If) => self.if_stmt()?,
            TokKind::Kw(Keyword::While) => self.while_stmt()?,
            TokKind::Kw(Keyword::Do) => self.do_while_stmt()?,
            TokKind::Kw(Keyword::For) => self.for_stmt()?,
            TokKind::Kw(Keyword::Break) => {
                if self.break_depth == 0 { return Err(error(&pos, "'break' outside a loop or switch")); }
                self.bump();
                self.expect(&TokKind::Semi, ";")?;
                Stmt::Break { pos }
            }
            TokKind::Kw(Keyword::Switch) => self.switch_stmt()?,
            TokKind::Kw(Keyword::Continue) => {
                if self.loop_depth == 0 { return Err(error(&pos, "'continue' outside a loop")); }
                self.bump();
                self.expect(&TokKind::Semi, ";")?;
                Stmt::Continue { pos }
            }
            TokKind::Kw(k @ (Keyword::Case | Keyword::Default)) => {
                let label = if *k == Keyword::Case { "case" } else { "default" };
                return Err(unsupported(&pos, format!("'{label}' labels that are not directly in the switch body")));
            }
            _ => self.expression_statement(pos)?,
        }))
    }

    fn expression_statement(&mut self, pos: SourcePos) -> Result<Stmt, ParseError> {
        if let Some(hint) = self.hint(&pos)? {
            self.expect(&TokKind::Semi, ";")?;
            return Ok(hint);
        }
        let discards = matches!((self.peek(), self.peek_at(1), self.peek_at(2)),
            (TokKind::LParen, TokKind::Kw(Keyword::Void), TokKind::RParen));
        self.statement_at = self.i;
        let v = self.expression()?;
        self.expect(&TokKind::Semi, ";")?;
        if let Some(expanded) = self.expanded.take() {
            return Ok(expanded);
        }
        if let Expr::Call { label: Some(label), .. } = &v.e && !discards {
            let f = &self.functions[label];
            if f.nodiscard {
                return Err(error(&pos, format!("the result of '{}' is marked [[nodiscard]] and must not be discarded", f.name)));
            }
        }
        Ok(Stmt::Expr { expr: self.discarded(v)?, pos })
    }

    /// The value behind the `return` at `pos`, as one of the function's return type.
    fn returned(&mut self, pos: &SourcePos) -> Result<Option<Expr>, ParseError> {
        let ty = self.current_return_type.clone().expect("in a function");
        if self.peek() == &TokKind::Semi {
            return match ty {
                Type::Void => Ok(None),
                ty => Err(error(pos, format!("'return' without a value in a function returning {}", ty.name()))),
            };
        }
        if ty == Type::Void {
            return Err(error(pos, "'return' with a value in a void function"));
        }
        let start = self.peek_pos().clone();
        let value = self.value()?;
        self.constant_fits(&value, &ty, &start);
        Ok(Some(self.assign_convert(value, &ty, &start)?.e))
    }

    /// A hint from `<dampf.h>` as a statement, whose name is at `pos`; `None` where there is none.
    fn hint(&mut self, pos: &SourcePos) -> Result<Option<Stmt>, ParseError> {
        let TokKind::Ident(name) = self.peek().clone() else { return Ok(None) };
        let plain = name == "unreachable" && self.system_headers.is_none() && self.lookup(&name).is_none();
        if !name.starts_with("__dampf_") && !plain || self.peek_at(1) != &TokKind::LParen
            || self.toks[self.behind(self.i + 1)].kind != TokKind::Semi
        {
            return Ok(None);
        }
        self.bump();
        let count = self.count_arguments();
        Ok(Some(match name.as_str() {
            "__dampf_irq_hdma" => {
                if count != 2 {
                    return Err(error(pos, "SDEVKIT_IRQ_HDMA needs two arguments: the channels (SDEVKIT_HDMA_CHANNELn or'ed) \
                        and the bytes they write on the line"));
                }
                if self.current_interrupt != Some(Interrupt::IRQ) {
                    return Err(error(pos, "SDEVKIT_IRQ_HDMA belongs in the IRQ handler (DAMPF_INTERRUPT(irq) void game_irq(void))"));
                }
                let declared = self.arguments(|p, n| {
                    let what = if n == 0 { "channels" } else { "bytes" };
                    p.hint_constant(|k| k.filter(|k| (0..=255).contains(k))
                        .ok_or_else(|| format!("SDEVKIT_IRQ_HDMA: the {what} must be a constant from 0 to 255")))
                })?;
                // (kept for the check of the IRQ's window)
                self.irq_hdma.channels |= declared[0] as u8;
                self.irq_hdma.bytes = self.irq_hdma.bytes.max(declared[1] as u8);
                Stmt::Block { statements: vec![], pos: pos.clone(), end: pos.clone() }
            }
            "__dampf_unreachable" | "unreachable" => {
                if count != 0 {
                    return Err(error(pos, "unreachable() takes no arguments"));
                }
                self.arguments(|p, _| p.assign())?;
                Stmt::Unreachable { pos: pos.clone() }
            }
            "__dampf_range" => {
                if count != 3 {
                    return Err(error(pos, "DAMPF_RANGE needs three arguments: a variable, the lowest and the highest value"));
                }
                self.range_hint(pos)?
            }
            _ => return Err(error(pos, format!("unknown hint '{name}'"))),
        }))
    }

    /// `__dampf_range(v, lo, hi)` from its arguments on; MIR lowering turns the bounds into the check
    /// Java emits.
    fn range_hint(&mut self, pos: &SourcePos) -> Result<Stmt, ParseError> {
        let mut var = None;
        let bounds = self.arguments(|p, n| {
            if n > 0 {
                let ty: &Arc<Variable> = var.as_ref().expect("the first argument");
                let t = p.storage(&ty.ty).expect("a number");
                return p.hint_constant(|k| match k {
                    None => Err("the bounds of DAMPF_RANGE must be constants".to_string()),
                    Some(k) if t.wrap(k) != k => Err(format!("DAMPF_RANGE: {k} is outside the range of {}", ty.ty.name())),
                    Some(k) => Ok(k),
                });
            }
            match p.assign()?.e {
                Expr::Var { var: v, .. } if matches!(v.kind, Kind::Local | Kind::Param) && is_number(&v.ty) => var = Some(v),
                _ => return Err(error(pos, "DAMPF_RANGE needs a local variable or parameter of an integer type")),
            }
            Ok(0)
        })?;
        let (lo, hi) = (bounds[1], bounds[2]);
        if lo > hi {
            return Err(error(pos, "DAMPF_RANGE: the lowest value is above the highest"));
        }
        Ok(Stmt::Range { var, lo, hi, pos: pos.clone() })
    }

    /// An argument of a hint, which must be a constant that `check` takes; else its error is the text.
    fn hint_constant(&mut self, check: impl Fn(Option<i64>) -> Result<i64, String>) -> Result<i64, ParseError> {
        let start = self.peek_pos().clone();
        let v = self.assign()?;
        let v = self.rvalue(v);
        check(fold(&v.e)).map_err(|msg| error(&start, msg))
    }

    /// The body of an `if` or a loop: an empty statement is an empty block.
    fn substatement(&mut self) -> Result<Stmt, ParseError> {
        let pos = self.peek_pos().clone();
        Ok(self.statement()?.unwrap_or_else(|| Stmt::Block { statements: vec![], pos: pos.clone(), end: pos }))
    }

    /// The body of a loop, in which `break` and `continue` are allowed.
    fn loop_body(&mut self) -> Result<Stmt, ParseError> {
        self.loop_depth += 1;
        self.break_depth += 1;
        let body = self.substatement()?;
        self.loop_depth -= 1;
        self.break_depth -= 1;
        Ok(body)
    }

    /// The condition of an `if` or a loop with its parentheses.
    fn in_parentheses(&mut self) -> Result<Expr, ParseError> {
        self.expect(&TokKind::LParen, "(")?;
        let cond = self.condition()?;
        self.expect(&TokKind::RParen, ")")?;
        Ok(cond)
    }

    fn if_stmt(&mut self) -> Result<Stmt, ParseError> {
        let pos = self.bump().pos.clone();
        let cond = self.in_parentheses()?;
        let then = Box::new(self.substatement()?);
        let otherwise = if self.eat(&TokKind::Kw(Keyword::Else)) { Some(Box::new(self.substatement()?)) } else { None };
        Ok(Stmt::If { cond, then, otherwise, pos })
    }

    fn while_stmt(&mut self) -> Result<Stmt, ParseError> {
        let pos = self.bump().pos.clone();
        let cond = self.in_parentheses()?;
        Ok(Stmt::While { cond, body: Box::new(self.loop_body()?), pos })
    }

    fn do_while_stmt(&mut self) -> Result<Stmt, ParseError> {
        let pos = self.bump().pos.clone();
        let body = Box::new(self.loop_body()?);
        self.expect(&TokKind::Kw(Keyword::While), "while")?;
        let cond = self.in_parentheses()?;
        self.expect(&TokKind::Semi, ";")?;
        Ok(Stmt::DoWhile { body, cond, pos })
    }

    /// `switch (value) { body }`; `body` is a flat list in which the labels are statements of their own.
    fn switch_stmt(&mut self) -> Result<Stmt, ParseError> {
        let pos = self.bump().pos.clone();
        self.expect(&TokKind::LParen, "(")?;
        let value_pos = self.peek_pos().clone();
        let value = self.value()?;
        self.expect(&TokKind::RParen, ")")?;
        let ty = Type::Int(promote_int(&number(&value, &pos)?));
        // a switch on a char compares it with each case value: fine for values from 0 to 127
        let text = matches!(value.ty(), Type::Int(t) if t.plain_char);
        let value = if text { self.widen(value, &ty, &value_pos)? } else { self.convert(value, &ty, &value_pos)? }.e;
        if self.peek() != &TokKind::LBrace {
            return Err(unsupported(self.peek_pos(), "a switch body that is not a block"));
        }
        self.bump();
        self.break_depth += 1;
        self.scopes.push(HashMap::default());
        let mut body: Vec<Stmt> = Vec::new();
        let mut seen: HashSet<Option<i64>> = HashSet::default();
        while self.peek() != &TokKind::RBrace {
            if self.at_declaration() {
                self.local_declaration(&mut body)?;
                continue;
            }
            while matches!(self.peek(), TokKind::Kw(Keyword::Case | Keyword::Default)) {
                let label = self.case_label(&ty, text)?;
                if !seen.insert(label.0) {
                    return Err(error(&label.1, match label.0 {
                        None => "more than one default label".to_string(),
                        Some(v) => format!("duplicate case value {v}"),
                    }));
                }
                body.push(Stmt::Case { value: label.0, pos: label.1 });
            }
            body.extend(self.statement()?);
        }
        self.bump(); // `}`
        self.scopes.pop();
        self.break_depth -= 1;
        check_fallthrough(&body)?;
        Ok(Stmt::Switch { value, body, pos })
    }

    /// `case k:` or `default:`, whose value is `None`, with its place.
    fn case_label(&mut self, ty: &Type, text: bool) -> Result<(Option<i64>, SourcePos), ParseError> {
        let (is_case, pos) = { let t = self.bump(); (t.kind == TokKind::Kw(Keyword::Case), t.pos.clone()) };
        let mut label = None;
        if is_case {
            let v = self.conditional()?;
            let v = self.rvalue(v);
            let k = fold(&self.convert(v, ty, &pos)?.e).ok_or_else(|| error(&pos, "a case label must be an integer constant"))?;
            if text && !(0..=127).contains(&k) {
                return Err(error(&pos, format!("case {k} on a plain char: {}; only case values from 0 to 127 are allowed, or \
                    switch on (uint8_t)", value::CHAR_RULE)));
            }
            label = Some(k);
        }
        self.expect(&TokKind::Colon, ":")?;
        Ok((label, pos))
    }

    fn for_stmt(&mut self) -> Result<Stmt, ParseError> {
        let pos = self.bump().pos.clone();
        self.expect(&TokKind::LParen, "(")?;
        self.scopes.push(HashMap::default());
        let init_pos = self.peek_pos().clone();
        let block = |statements| Stmt::Block { statements, pos: init_pos.clone(), end: init_pos.clone() };
        let init = if self.eat(&TokKind::Semi) {
            None
        } else if self.starts_specifier(self.peek()) {
            let mut inits = Vec::new();
            self.declared_locals(&init_pos, false, &mut inits)?;
            Some(Box::new(block(inits)))
        } else {
            let mut parts = self.discarded_list()?;
            self.expect(&TokKind::Semi, ";")?;
            let mut statements = parts.drain(..).map(|(expr, pos)| Stmt::Expr { expr, pos }).collect::<Vec<_>>();
            Some(Box::new(if statements.len() == 1 { statements.remove(0) } else { block(statements) }))
        };
        let cond = if self.peek() == &TokKind::Semi { None } else { Some(self.condition()?) };
        self.expect(&TokKind::Semi, ";")?;
        let step = if self.peek() == &TokKind::RParen { Vec::new() } else { self.discarded_list()? };
        self.expect(&TokKind::RParen, ")")?;
        let body = Box::new(self.loop_body()?);
        self.scopes.pop();
        Ok(Stmt::For { init, cond, step: step.into_iter().map(|(e, _)| e).collect(), body, pos })
    }

    /// The expressions, separated by commas, in front of or behind a `for`'s condition.
    fn discarded_list(&mut self) -> Result<Vec<(Expr, SourcePos)>, ParseError> {
        let mut list = Vec::new();
        loop {
            let pos = self.peek_pos().clone();
            let v = self.assign()?;
            list.push((self.discarded(v)?, pos));
            if !self.eat(&TokKind::Comma) { return Ok(list); }
        }
    }
}

/// Falling from one case into the next needs `[[fallthrough]];`. Labels without anything between them
/// are fine.
fn check_fallthrough(body: &[Stmt]) -> Result<(), ParseError> {
    for pair in body.windows(2) {
        let Stmt::Case { value, pos } = &pair[1] else { continue };
        if matches!(pair[0], Stmt::Case { .. }) || terminates(&pair[0]) { continue; }
        let label = value.map_or("default:".to_string(), |k| format!("case {k}:"));
        return Err(error(pos, format!("implicit fallthrough into {label}: terminate the case with 'break', 'return', \
            'unreachable()' or mark it [[fallthrough]];")));
    }
    Ok(())
}

/// Whether nothing behind this statement in its block runs.
fn terminates(s: &Stmt) -> bool {
    match s {
        Stmt::Break { .. } | Stmt::Return { .. } | Stmt::Continue { .. } | Stmt::Unreachable { .. } | Stmt::Fallthrough { .. } => true,
        Stmt::Block { statements, .. } => statements.last().is_some_and(terminates),
        Stmt::If { then, otherwise: Some(otherwise), .. } => terminates(then) && terminates(otherwise),
        _ => false,
    }
}

fn error<S: Into<String>>(pos: &SourcePos, msg: S) -> ParseError {
    ParseError { pos: pos.clone(), msg: msg.into(), subset: false, syntax: false }
}

/// An error after which dampf points to docs/subset.md.
fn subset<S: Into<String>>(pos: &SourcePos, msg: S) -> ParseError {
    ParseError { subset: true, ..error(pos, msg) }
}

fn unsupported<S: AsRef<str>>(pos: &SourcePos, what: S) -> ParseError {
    subset(pos, format!("not supported yet: {}", what.as_ref()))
}

/// The error of a [`TokKind::Refused`].
fn refused(pos: &SourcePos, msg: String, subset: bool) -> ParseError {
    ParseError { subset, ..error(pos, msg) }
}

/// C's own integer type `name`, which is `t`, outside of dampf's headers.
fn plain_integer(name: &str, t: &IntType, pos: &SourcePos) -> ParseError {
    subset(pos, format!("'{name}' is not allowed: use {} (plain C integer types differ between the PC and the SNES)", t.name()))
}

/// C's words for the types of numbers.
fn is_type_keyword(name: &str) -> bool {
    matches!(name, "bool" | "_Bool" | "float" | "double" | "_Complex" | "__m128" | "__m128d" | "__m128i")
}

fn is_typeof(name: &str) -> bool { matches!(name, "typeof" | "__typeof__" | "__typeof" | "typeof_unqual" | "__typeof_unqual__") }

/// Whether the message of a refused constant is about a string literal.
fn is_about_a_string(message: &str) -> bool {
    ["escape ", "a character of the string ", "wide and unicode string "].iter().any(|s| message.starts_with(s))
}

/// The integer types that are known without `<stdint.h>`, and C23's `bool`.
fn builtin_type(name: &str) -> Option<Type> {
    Some(Type::Int(match name {
        "uint8_t" | "bool" | "_Bool" => U8,
        "int8_t" => I8,
        "uint16_t" => U16,
        "int16_t" => I16,
        "uint32_t" => U32,
        "int32_t" => I32,
        _ => return None,
    }))
}

/// `ty` with the array dimensions `dims`, the first of them outermost.
fn arrays_of(ty: Type, dims: &[i32]) -> Type {
    dims.iter().rev().fold(ty, |t, n| Type::Array { element: Box::new(t), length: *n })
}

impl Parser {
    /// True if the size of an object of this type is known.
    fn complete(&self, t: &Type) -> bool {
        match t {
            Type::Void => false,
            Type::Array { element, length } => *length >= 0 && self.complete(element),
            Type::Struct { name } => self.struct_defs.contains_key(name),
            _ => true,
        }
    }

    /// Byte size of a type, using the parser's struct/enum tables: char/bool 1, 16-bit types 2,
    /// 32-bit types 4, pointer 4 (bank+addr+zero), array = element * length, struct = sum of
    /// field sizes (no padding — dampf packs structs tight). 0 for an incomplete type.
    fn size_of(&self, t: &Type) -> i32 {
        match t {
            Type::Void => 0,
            Type::Int(it) => it.byte_size() as i32,
            Type::Pointer { .. } => 4,
            Type::Array { element, length } => self.size_of(element) * (*length).max(0),
            Type::Struct { name } => self.struct_defs.get(name)
                .map_or(0, |fields| fields.iter().map(|(_, ty)| self.size_of(ty)).sum()),
            Type::Enum { display, .. } => self.enums.get(display).map_or(4, |d| d.size as i32),
        }
    }

    /// Creates the hidden global of a string literal. The name is the literal with its quotes
    /// (`"VERSION 1.4.0"`), matching AstBuilder.
    fn string_object(&mut self, content: &Text, pos: &SourcePos) -> Arc<Variable> {
        let bytes = &content.bytes;
        let ty = Type::Array { element: Box::new(Type::Int(I8)), length: bytes.len() as i32 + 1 };
        let n = self.anonymous;
        self.anonymous += 1;
        // `mir_label` strips `_g_` and prepends one `_`: `__str<n>` on the MIR side.
        let label = self.unique_label("_g_", &format!("_str{n}"));
        let var = Arc::new(Variable {
            name: format!("\"{}\"", content.shown.replace('\n', "\\n")), label, ty, kind: Kind::Global,
            pos: pos.clone(), read_only: true, const_value: None,
        });
        // The NUL at the end is a byte no item covers, which is 0.
        let items = bytes.iter().enumerate().map(|(i, b)| InitItem::number(i as i32, 1, *b as i8 as i64)).collect();
        self.defined_globals.insert(var.label.clone(), (self.unit, pos.clone()));
        self.globals.push(var.clone());
        self.initial_values.push((var.clone(), Init { items }));
        var
    }
}

/// Width (in bytes) of the auto-sized enum whose enumerators range over `[min, max]`.
/// Mirrors Java's `EnumDef.valueType()` (ADR-6FKZFDJ3): pick the narrowest signed or
/// unsigned integer that fits the full range. `any_negative` is true if at least one
/// enumerator is negative — then the narrowest signed type wins.
fn auto_enum_size(min: i64, max: i64, any_negative: bool) -> i64 {
    if any_negative {
        if min >= -128 && max <= 127 { 1 }
        else if min >= -32768 && max <= 32767 { 2 }
        else { 4 }
    } else if max <= 255 { 1 }
    else if max <= 65535 { 2 }
    else { 4 }
}

/// True for the scalar types that a C initializer treats as "one value": integers, pointers
/// and enums. Arrays and structs need braces (or a string literal for a char array).
fn is_scalar_type(t: &Type) -> bool {
    matches!(t, Type::Int(_) | Type::Pointer { .. } | Type::Enum { .. })
}

/// Whether a declaration lands in ROM given the two const qualifiers it collected.
/// An array is const (its storage goes to ROM) when its innermost elements are:
/// for an array of scalars the `const` on the base type decides, for an array of pointers
/// the `const` right after the `*` decides. A non-array declaration uses the same rule —
/// a pointer's own const-ness comes from `*const`, a scalar's from the base. Mirrors
/// `AstBuilder.constElements` applied to every declaration (the same rule the Java frontend
/// uses when it fills `Variable.readOnly`).
fn const_elements(ty: &Type, base_const: bool, pointer_const: bool) -> bool {
    let mut e = ty;
    while let Type::Array { element, .. } = e {
        e = element;
    }
    match e {
        Type::Pointer { .. } => pointer_const,
        _ => base_const,
    }
}

