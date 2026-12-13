//! Hand-written recursive-descent C parser. Builds a parse tree whose expression nodes have their C
//! types; the type-check pass (`check.rs`) inserts explicit `Convert` nodes and folds constants.
//! Where the parser needs the value of a constant (array sizes, initialisers, enumerators, case
//! labels), it runs that pass on the expression (`const_int`).
//!
//! Covers the growing subset: top-level variables and functions with parameters, blocks, local
//! variable declarations (with optional initialiser), expression statements, return, control
//! flow (if/else, while, for, do-while, break, continue), function calls, the full C
//! expression grammar from assignment down to primary (with casts, postinc/dec and unary +).

use crate::ast::*;
use crate::check::{assign_convert, check_expr, common_int, decayed, fold, has_side_effects, promote_int, value_type};
use crate::lex::{IntSuffix, Keyword, Tok, TokKind};
use crate::source::SourcePos;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

#[derive(Debug)]
pub struct ParseError {
    pub pos: SourcePos,
    pub msg: String,
}

pub fn parse(toks: Vec<Tok>) -> Result<Program, ParseError> {
    let mut files = Files::new(HashMap::new());
    files.add(toks)?;
    files.finish()
}

/// The files of one program, parsed one after the other as Java's `AstBuilder` takes them: each
/// with its own types, enumerators and `static` names, and one program out of all of them.
pub(crate) struct Files {
    parser: Parser,
    program: Program,
}

impl Files {
    /// `struct_names`: what an earlier attempt returned in [`Files::struct_clash`].
    pub(crate) fn new(struct_names: HashMap<(usize, String), String>) -> Files {
        Files { parser: Parser { struct_names, ..Parser::default() }, program: Program::default() }
    }

    /// Parses the next file. After an error the rest of it is missing, and nothing but the errors of
    /// further files can be had from this object.
    pub(crate) fn add(&mut self, toks: Vec<Tok>) -> Result<(), ParseError> {
        self.parser.start_file(toks);
        self.parser.file(&mut self.program)
    }

    /// Set when [`Files::add`] failed because a file has another struct under the tag of an earlier
    /// file's: the file and the tag, and the name that tells the two apart. The types the file has
    /// used so far carry the wrong name, so the program is parsed again with this one.
    pub(crate) fn struct_clash(&mut self) -> Option<((usize, String), String)> {
        self.parser.struct_clash.take()
    }

    pub(crate) fn has_struct_clash(&self) -> bool { self.parser.struct_clash.is_some() }

    pub(crate) fn functions(&mut self) -> &mut [Function] { &mut self.program.functions }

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
    Var(Rc<Variable>),
    /// An enumerator: a constant of type int.
    Enumerator(i64),
    /// A function, by its label; its types are in `Parser::functions`.
    Function(String),
}

/// What a declaration says about a function.
struct Signature { name: String, return_type: Type, param_types: Vec<Type>, pos: SourcePos }

/// The definition of an enum, to tell two with the same display name apart.
#[derive(Clone, PartialEq)]
struct EnumDef { name: String, values: Vec<(String, i64)>, size: i64 }

#[derive(Clone, Copy, PartialEq)]
enum Storage { None, Static, Extern, Typedef, Constexpr }

/// Declaration specifiers: what stands in front of the first declarator.
struct Specs { storage: Storage, ty: Type, is_const: bool, is_volatile: bool }

/// dampf's own attributes that change how a function is compiled.
#[derive(Default)]
struct Attributes {
    /// The kind of a `dampf::interrupt(kind)` (DAMPF_INTERRUPT), and where it stands.
    interrupt: Option<(Interrupt, SourcePos)>,
    /// The file of a `dampf::asm("file.s")` (DAMPF_ASM).
    asm_file: Option<String>,
    /// The master cycles of a `dampf::budget(n)` (DAMPF_BUDGET), and where its `[[` stands.
    budget: Option<(i64, SourcePos)>,
}

/// A declarator applied to its specifiers. `object_const`: the object itself is const (an array's
/// innermost elements are), which puts a global into ROM.
struct Declared { name: String, ty: Type, object_const: bool, pos: SourcePos }

/// A parameter; a prototype may leave the name out.
struct Param { name: Option<String>, ty: Type, pos: SourcePos }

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
    extern_globals: HashMap<String, Rc<Variable>>,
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
    globals: Vec<Rc<Variable>>,
    /// Their initial contents.
    initial_values: Vec<(Rc<Variable>, Init)>,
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
    current_locals: Vec<Rc<Variable>>,
    /// The function currently being parsed, as its label has it. Prefixes local-variable labels so
    /// MIR's slot names match Java's (`_funcname__localname`).
    current_function_name: Option<String>,
    /// Loops around the current statement, and loops and switches.
    loop_depth: u32,
    break_depth: u32,
    /// `true` after the parser saw a `[[dampf::interrupt(...)]]` attribute on any decl.
    /// Exposed through `Program.has_interrupt_handler`.
    saw_interrupt: bool,
    /// The `[[dampf::interrupt(kind)]]` in front of the top-level declaration being parsed, with
    /// its place; the function definition takes it. One that is left when the declaration ends
    /// stood in front of something else, which is an error.
    pending_interrupt: Option<(Interrupt, SourcePos)>,
    /// The same for a `[[dampf::budget(n)]]`.
    pending_budget: Option<(i64, SourcePos)>,
    /// The interrupt that the function whose body is being parsed handles, and the HDMA it has
    /// declared so far (SDEVKIT_IRQ_HDMA).
    current_interrupt: Option<Interrupt>,
    irq_hdma: LineHdma,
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

    fn err<S: Into<String>>(&self, msg: S) -> ParseError {
        ParseError { pos: self.peek_pos().clone(), msg: msg.into() }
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

    // ---------- top ----------

    /// The state for the next file: nothing of the last one is in scope.
    fn start_file(&mut self, toks: Vec<Tok>) {
        self.toks = toks;
        self.i = 0;
        self.unit += 1;
        self.scopes = vec![HashMap::new()];
        self.typedefs.clear();
        self.struct_defs.clear();
        self.enum_tags.clear();
        // (an error in the last file can have left these)
        self.current_locals.clear();
        self.current_function_name = None;
        self.loop_depth = 0;
        self.break_depth = 0;
        self.pending_interrupt = None;
        self.pending_budget = None;
    }

    fn file(&mut self, prog: &mut Program) -> Result<(), ParseError> {
        while self.peek() != &TokKind::Eof {
            self.top_decl(prog)?;
            reject_budget(self.pending_budget.take())?;
            let left = self.pending_interrupt.take();
            reject_interrupt(left)?;
        }
        Ok(())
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
    fn top_decl(&mut self, prog: &mut Program) -> Result<(), ParseError> {
        let pos = self.peek_pos().clone();
        let found = self.attributes()?;
        if found.asm_file.is_some() {
            return Err(misplaced_asm(&pos));
        }
        self.pending_interrupt = found.interrupt;
        self.pending_budget = found.budget;
        if self.at_static_assert() {
            return self.static_assert();
        }
        let specs = self.specs()?;
        self.skip_attributes()?;
        if self.eat(&TokKind::Semi) {
            return Ok(()); // only a struct or enum definition
        }
        loop {
            let dec = self.declarator(&specs)?;
            if self.peek() == &TokKind::LParen && !matches!(dec.ty, Type::Array { .. }) {
                if specs.storage == Storage::Typedef {
                    return Err(error(&dec.pos, "not supported yet: this kind of typedef"));
                }
                return self.function_def(prog, dec, specs.storage == Storage::Static);
            }
            if specs.storage == Storage::Typedef {
                self.typedef(dec)?;
            } else {
                self.global_variable(dec, &specs)?;
            }
            if !self.eat(&TokKind::Comma) { break; }
        }
        self.expect(&TokKind::Semi, ";")?;
        Ok(())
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
        let cond = self.conditional()?;
        let message = if self.eat(&TokKind::Comma) { self.string_literal()? } else { String::new() };
        self.expect(&TokKind::RParen, ")")?;
        self.expect(&TokKind::Semi, ";")?;
        match const_int(&cond) {
            None => Err(error(&pos, "static_assert needs a compile-time constant condition")),
            Some(0) if message.is_empty() => Err(error(&pos, "static assertion failed")),
            Some(0) => Err(error(&pos, format!("static assertion failed: {message}"))),
            Some(_) => Ok(()),
        }
    }

    /// The string literals at the cursor, joined.
    fn string_literal(&mut self) -> Result<String, ParseError> {
        let TokKind::StringLit(mut content) = self.peek().clone() else {
            return Err(self.err("expected a string literal"));
        };
        self.bump();
        while let TokKind::StringLit(s) = self.peek().clone() {
            self.bump();
            content.push_str(&s);
        }
        Ok(content)
    }

    /// Consume a run of `signed`/`unsigned`/`short`/`int`/`char` keywords and return
    /// the resolved integer type. Plain `char` keeps its dampf-specific `plain_char` flag.
    fn compound_int_specifier(&mut self) -> Result<IntType, ParseError> {
        let mut signed: Option<bool> = None;
        let mut has_char = false;
        let mut has_short = false;
        loop {
            match self.peek() {
                TokKind::Kw(Keyword::Signed) => signed = Some(true),
                TokKind::Kw(Keyword::Unsigned) => signed = Some(false),
                TokKind::Kw(Keyword::Char) => has_char = true,
                TokKind::Kw(Keyword::Short) => has_short = true,
                TokKind::Kw(Keyword::Int) => {}
                TokKind::Kw(Keyword::Long) =>
                    return Err(self.err("'long' is not supported: use int32_t or uint32_t (long is 64 bit on the PC)")),
                _ => break,
            }
            self.bump();
        }
        Ok(match (has_char, has_short, signed) {
            // `char` alone is plain-char (signed on x86-64, 1-byte).
            (true, _, None) => CHAR,
            (true, _, Some(s)) => IntType::new(8, s),
            (_, true, s) => IntType::new(16, s.unwrap_or(true)),
            (_, _, s) => IntType::new(32, s.unwrap_or(true)),
        })
    }

    /// `struct TAG [{ fields }]` or `struct { fields }` (anonymous). Returns the `Type::Struct`
    /// identified by the tag — or by a generated `<anonymous ...>` name that matches Java's
    /// format. Fields are stored in `struct_defs` when the body is present.
    fn struct_specifier(&mut self) -> Result<Type, ParseError> {
        // Remember the `struct` keyword position for anonymous naming — matches Java's
        // `new StructDef("<anonymous at " + pos(ss) + ">")` using pos of the struct specifier.
        let kw_pos = self.peek_pos().clone();
        self.expect(&TokKind::Kw(Keyword::Struct), "struct")?;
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
            self.skip_attributes()?;
            let start = self.peek_pos().clone();
            let s = self.specs()?;
            let mut members: Vec<(String, Type, SourcePos)> = Vec::new();
            if self.peek() == &TokKind::Semi {
                // Anonymous struct member (C11): `struct { ... };` with no field name — the
                // inner struct's fields flatten into the outer at the current offset.
                let inner = match &s.ty { Type::Struct { name } => self.struct_defs.get(name), _ => None };
                let inner = inner.ok_or_else(|| error(&start, "an anonymous member must be a complete struct"))?;
                members.extend(inner.iter().map(|(n, t)| (n.clone(), t.clone(), start.clone())));
            } else {
                loop {
                    let d = self.declarator(&s)?;
                    if self.peek() == &TokKind::LParen || !self.complete(&d.ty) {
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
        let tag = if let TokKind::Ident(name) = self.peek().clone() {
            self.bump();
            Some(name)
        } else { None };
        // Optional C23 underlying type: `enum E : T { … }`, which fixes the size.
        let mut underlying: Option<IntType> = None;
        if self.eat(&TokKind::Colon) {
            let pos = self.peek_pos().clone();
            match self.type_specifier()? {
                Type::Int(it) if !it.plain_char => underlying = Some(it),
                other => return Err(error(&pos,
                    format!("an enum's underlying type must be an integer type, not {}", other.name()))),
            }
        }
        if self.peek() != &TokKind::LBrace {
            // Reference to an existing enum.
            let tag = tag.ok_or_else(|| self.err("enum without tag or body"))?;
            let (display, signed_values) = self.enum_tags.get(&tag).cloned()
                .ok_or_else(|| error(&kw_pos, format!("unknown enum '{tag}'")))?;
            return Ok(Type::Enum { display, signed_values });
        }
        self.bump(); // consume `{`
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
            self.skip_attributes()?;
            let pos = self.peek_pos().clone();
            let name = self.ident()?;
            self.skip_attributes()?;
            if self.eat(&TokKind::Assign) {
                let e = self.conditional()?;
                next = const_int(&e)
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
            self.declare(&name, Named::Enumerator(next));
            values.push((name, next));
            min_value = min_value.min(next);
            max_value = max_value.max(next);
            next += 1;
            if !self.eat(&TokKind::Comma) { break; }
        }
        self.expect(&TokKind::RBrace, "}")?;
        let signed_values = min_value < 0;
        let size = match underlying {
            Some(t) => t.byte_size(),
            None => auto_enum_size(min_value, max_value, signed_values),
        };
        let display = self.enum_display(&display, EnumDef { name: display.clone(), values, size });
        if let Some(t) = tag {
            self.enum_tags.insert(t, (display.clone(), signed_values));
        }
        Ok(Type::Enum { display, signed_values })
    }

    /// Consume any sequence of `[[ ... ]]` attributes (C23) where none of DAMPF_BUDGET,
    /// DAMPF_INTERRUPT and DAMPF_ASM belongs.
    fn skip_attributes(&mut self) -> Result<(), ParseError> {
        let pos = self.peek_pos().clone();
        let found = self.attributes()?;
        reject_budget(found.budget)?;
        reject_interrupt(found.interrupt)?;
        match found.asm_file {
            None => Ok(()),
            Some(_) => Err(misplaced_asm(&pos)),
        }
    }

    /// Consume any sequence of `[[ ... ]]` attributes (C23); returns dampf's own that say how the
    /// function is compiled. The dump records nothing about the others (except `nodiscard`,
    /// which only affects warnings, not the AST shape).
    fn attributes(&mut self) -> Result<Attributes, ParseError> {
        let mut found = Attributes::default();
        while self.peek() == &TokKind::LBracket && self.peek_at(1) == &TokKind::LBracket {
            let open = self.peek_pos().clone();
            self.bump(); self.bump();
            // Scan until the matching ]]. Attributes can nest parentheses with argument lists
            // like [[deprecated("msg")]]; the lexer gives us those tokens.
            let mut depth: usize = 0;
            loop {
                if self.at_attribute("interrupt") {
                    let pos = self.peek_pos().clone();
                    self.i += 4;
                    found.interrupt = Some((self.interrupt_kind(&pos)?, pos));
                    self.saw_interrupt = true;
                    continue;
                }
                if self.at_attribute("budget") {
                    let pos = self.peek_pos().clone();
                    self.i += 4;
                    found.budget = Some((self.budget_cycles(&pos)?, open.clone()));
                    continue;
                }
                if self.at_attribute("asm") {
                    let pos = self.peek_pos().clone();
                    let file = self.asm_attribute()?;
                    if found.asm_file.replace(file).is_some() {
                        return Err(error(&pos, "a function has at most one DAMPF_ASM"));
                    }
                    continue;
                }
                match self.peek() {
                    TokKind::LBracket => { depth += 1; self.bump(); }
                    TokKind::RBracket if depth > 0 => { depth -= 1; self.bump(); }
                    TokKind::RBracket if self.peek_at(1) == &TokKind::RBracket => {
                        self.bump(); self.bump(); break;
                    }
                    TokKind::Eof => return Err(self.err("unterminated attribute")),
                    _ => { self.bump(); }
                }
            }
        }
        Ok(found)
    }

    /// Whether the next four tokens are `dampf::name`.
    fn at_attribute(&self, name: &str) -> bool {
        let ident = |k: usize, name: &str| matches!(self.toks.get(self.i + k).map(|t| &t.kind), Some(TokKind::Ident(n)) if n == name);
        let colon = |k: usize| matches!(self.toks.get(self.i + k).map(|t| &t.kind), Some(TokKind::Colon));
        ident(0, "dampf") && colon(1) && colon(2) && ident(3, name)
    }

    /// The `(nmi)` or `(irq)` after `dampf::interrupt` at `pos`; any other argument is an error.
    fn interrupt_kind(&mut self, pos: &SourcePos) -> Result<Interrupt, ParseError> {
        let kind = match (self.peek(), self.peek_at(1), self.peek_at(2)) {
            (TokKind::LParen, TokKind::Ident(n), TokKind::RParen) => Interrupt::of(n),
            _ => None,
        };
        let kind = kind.ok_or_else(|| ParseError {
            pos: pos.clone(), msg: "DAMPF_INTERRUPT needs 'nmi' or 'irq'".to_string(),
        })?;
        self.i += 3;
        Ok(kind)
    }

    /// The `(number)` after `dampf::budget` at `pos`: a number alone, `U` behind it or not.
    fn budget_cycles(&mut self, pos: &SourcePos) -> Result<i64, ParseError> {
        let cycles = match (self.peek(), self.peek_at(1), self.peek_at(2)) {
            (TokKind::LParen, TokKind::IntLit(n, IntSuffix::None | IntSuffix::U), TokKind::RParen) => i64::try_from(*n).ok(),
            _ => None,
        };
        let cycles = cycles.ok_or_else(|| error(pos, "DAMPF_BUDGET needs a number of master cycles"))?;
        self.i += 3;
        Ok(cycles)
    }

    /// `dampf::asm("file.s")`, from `dampf`: the file. Reads on only over what is right, up to the
    /// closing parenthesis.
    fn asm_attribute(&mut self) -> Result<String, ParseError> {
        let pos = self.peek_pos().clone();
        for _ in ["dampf", ":", ":", "asm"] {
            self.bump();
        }
        match (self.peek(), self.peek_at(1).clone(), self.peek_at(2)) {
            (TokKind::LParen, TokKind::StringLit(file), TokKind::RParen) => {
                if file.trim().is_empty() {
                    return Err(error(&pos, "DAMPF_ASM needs the name of the assembly file"));
                }
                for _ in ["(", "file", ")"] {
                    self.bump();
                }
                // (the lexer has a string's bytes, one in each char)
                Ok(String::from_utf8_lossy(&literal_bytes(&file)).into_owned())
            }
            _ => Err(error(&pos, "DAMPF_ASM needs one string, the assembly file: DAMPF_ASM(\"asm/f.s\")")),
        }
    }

    // ---------- declarations ----------

    /// Storage class, qualifiers and the type, in any order.
    fn specs(&mut self) -> Result<Specs, ParseError> {
        let mut s = Specs { storage: Storage::None, ty: Type::Void, is_const: false, is_volatile: false };
        let mut typed = false;
        loop {
            let storage = match self.peek() {
                TokKind::Kw(Keyword::Static) => Storage::Static,
                TokKind::Kw(Keyword::Extern) => Storage::Extern,
                TokKind::Kw(Keyword::Typedef) => Storage::Typedef,
                TokKind::Ident(n) if n == "constexpr" => Storage::Constexpr,
                TokKind::Kw(Keyword::Const) => { self.bump(); s.is_const = true; continue; }
                TokKind::Kw(Keyword::Volatile) => { self.bump(); s.is_volatile = true; continue; }
                // A hint; dampf decides inlining itself.
                TokKind::Ident(n) if n == "inline" || n == "_Inline" || n == "_Noreturn" => { self.bump(); continue; }
                _ if typed => return Ok(s),
                _ => { s.ty = self.type_specifier()?; typed = true; continue; }
            };
            if s.storage != Storage::None {
                return Err(self.err("more than one storage class"));
            }
            self.bump();
            s.storage = storage;
        }
    }

    /// Reads a declarator and applies it to the specifiers' type.
    fn declarator(&mut self, s: &Specs) -> Result<Declared, ParseError> {
        self.declarator_of(s.ty.clone(), s.is_const, s.is_volatile)
    }

    /// C reads declarators inside out: `T *a[3]` is an array of pointers, `T (*p)[3]` a pointer to
    /// an array. Mirrors `AstBuilder.declare`.
    fn declarator_of(&mut self, base: Type, base_const: bool, base_volatile: bool) -> Result<Declared, ParseError> {
        let mut object_const = base_const;
        let (mut ty, pointers) = self.pointers(base, base_volatile, &mut object_const)?;
        if base_volatile && !pointers {
            return Err(self.err("not supported yet: volatile variables (only pointers to volatile memory)"));
        }
        if self.peek() == &TokKind::LParen {
            // The suffixes after the parentheses apply first, then the declarator inside them.
            let inner = self.i + 1;
            self.skip_parentheses()?;
            if self.peek() == &TokKind::LParen {
                return Err(self.err("not supported yet: this kind of declarator (function pointers, bit fields)"));
            }
            let dims = self.array_suffix(false)?;
            let after = self.i;
            ty = arrays_of(ty, &dims);
            if !dims.is_empty() {
                object_const = const_elements(&ty, base_const, object_const);
            }
            self.i = inner;
            let d = self.declarator_of(ty, object_const, false)?;
            self.expect(&TokKind::RParen, ")")?;
            self.i = after;
            return Ok(d);
        }
        let pos = self.peek_pos().clone();
        let name = self.ident()?;
        let dims = self.array_suffix(true)?;
        ty = arrays_of(ty, &dims);
        if !dims.is_empty() {
            object_const = const_elements(&ty, base_const, object_const);
        }
        let misplaced = self.attributes()?;
        reject_budget(misplaced.budget)?;
        reject_interrupt(misplaced.interrupt)?;
        if misplaced.asm_file.is_some() {
            return Err(misplaced_asm(&pos));
        }
        if self.peek() == &TokKind::Colon {
            return Err(self.err("bit fields are not supported"));
        }
        Ok(Declared { name, ty, object_const, pos })
    }

    /// The `*`s of a declarator. `object_const` says afterwards whether the last one is `* const`;
    /// without a `*` it stays. Returns whether there were any.
    fn pointers(&mut self, mut ty: Type, volatile: bool, object_const: &mut bool) -> Result<(Type, bool), ParseError> {
        let mut pointers = false;
        while self.eat(&TokKind::Star) {
            ty = Type::Pointer { target: Box::new(ty), volatile_target: volatile && !pointers };
            pointers = true;
            *object_const = false; // a pointer is const only if its own qualifier says so
            loop {
                match self.peek() {
                    TokKind::Kw(Keyword::Const) => { self.bump(); *object_const = true; }
                    TokKind::Kw(Keyword::Volatile) =>
                        return Err(self.err("not supported yet: 'volatile' on a pointer itself")),
                    _ => break,
                }
            }
        }
        Ok((ty, pointers))
    }

    /// Moves from a `(` behind its `)`.
    fn skip_parentheses(&mut self) -> Result<(), ParseError> {
        let open = self.peek_pos().clone();
        let mut depth = 0;
        loop {
            match self.peek() {
                TokKind::LParen => depth += 1,
                TokKind::RParen => depth -= 1,
                TokKind::Eof => return Err(error(&open, "'(' without ')'")),
                _ => {}
            }
            self.bump();
            if depth == 0 { return Ok(()); }
        }
    }

    /// The `[N]`s of a declarator as written, outermost first; -1 for `[]`, which only the first
    /// may be, and only if `open`.
    fn array_suffix(&mut self, open: bool) -> Result<Vec<i32>, ParseError> {
        let mut dims: Vec<i32> = Vec::new();
        while self.peek() == &TokKind::LBracket && self.peek_at(1) != &TokKind::LBracket {
            self.bump();
            if self.peek() == &TokKind::RBracket {
                if !open || !dims.is_empty() {
                    return Err(self.err("only the first dimension of an array may be left out"));
                }
                dims.push(-1);
            } else {
                let pos = self.peek_pos().clone();
                let e = self.expression()?;
                match const_int(&e) {
                    Some(n) if n > 0 && n <= i32::MAX as i64 => dims.push(n as i32),
                    _ => return Err(error(&pos, "an array size must be a positive integer constant")),
                }
            }
            self.expect(&TokKind::RBracket, "]")?;
        }
        Ok(dims)
    }

    /// A type name, as in a cast or `sizeof`: specifiers and `*`s.
    fn type_name(&mut self) -> Result<Type, ParseError> {
        let pos = self.peek_pos().clone();
        let s = self.specs()?;
        if s.storage != Storage::None {
            return Err(error(&pos, "a storage class in a type name"));
        }
        let (ty, pointers) = self.pointers(s.ty, s.is_volatile, &mut false)?;
        if matches!(self.peek(), TokKind::LBracket | TokKind::LParen) {
            return Err(self.err("not supported yet: this kind of type name"));
        }
        if s.is_volatile && !pointers {
            return Err(error(&pos, "not supported yet: volatile values (only pointers to volatile memory)"));
        }
        Ok(ty)
    }

    /// The parameter list of a function, from its `(` to behind its `)`.
    fn parameters(&mut self) -> Result<Vec<Param>, ParseError> {
        self.expect(&TokKind::LParen, "(")?;
        let mut params = Vec::new();
        if self.eat(&TokKind::RParen) {
            return Ok(params); // C23: f() means f(void)
        }
        if self.peek() == &TokKind::Kw(Keyword::Void) && self.peek_at(1) == &TokKind::RParen {
            self.bump();
            self.bump();
            return Ok(params);
        }
        loop {
            self.skip_attributes()?;
            let start = self.peek_pos().clone();
            if self.peek() == &TokKind::Ellipsis {
                return Err(self.err("variadic functions are not supported"));
            }
            let s = self.specs()?;
            if s.storage != Storage::None {
                return Err(error(&start, "storage class on a parameter"));
            }
            self.skip_attributes()?;
            // A prototype may leave the name out: `int32_t wide(int32_t, uint8_t *);`.
            let declarator = self.i;
            let (unnamed, _) = self.pointers(s.ty.clone(), s.is_volatile, &mut false)?;
            let (name, ty, pos) = if matches!(self.peek(), TokKind::Comma | TokKind::RParen) {
                (None, unnamed, start)
            } else {
                self.i = declarator;
                let d = self.declarator(&s)?;
                if self.peek() == &TokKind::LParen {
                    return Err(self.err("not supported yet: function pointers"));
                }
                (Some(d.name), d.ty, d.pos)
            };
            let ty = match ty {
                // an array parameter is a pointer
                Type::Array { element, .. } => Type::Pointer { target: element, volatile_target: false },
                Type::Struct { .. } =>
                    return Err(error(&pos, "structs passed by value are not supported: pass a pointer")),
                Type::Void => return Err(error(&pos, "a parameter cannot have type void")),
                other => other,
            };
            params.push(Param { name, ty, pos });
            if !self.eat(&TokKind::Comma) { break; }
        }
        self.expect(&TokKind::RParen, ")")?;
        Ok(params)
    }

    fn typedef(&mut self, dec: Declared) -> Result<(), ParseError> {
        if self.peek() == &TokKind::Assign {
            return Err(self.err("not supported yet: this kind of typedef"));
        }
        let mut ty = dec.ty;
        // An enum without a tag is shown by its first typedef name.
        if let Type::Enum { display, signed_values } = &ty {
            if display.starts_with("enum <anonymous at ") {
                let signed_values = *signed_values;
                let def = self.enums[display].clone();
                ty = Type::Enum { display: self.enum_display(&dec.name, def), signed_values };
            }
        }
        self.typedefs.insert(dec.name, ty);
        Ok(())
    }

    /// A global variable after its declarator, with its initializer.
    fn global_variable(&mut self, dec: Declared, s: &Specs) -> Result<(), ParseError> {
        let Declared { name, ty, object_const, pos } = dec;
        if ty == Type::Void {
            return Err(error(&pos, format!("variable '{name}' has type void")));
        }
        let constexpr = s.storage == Storage::Constexpr;
        if constexpr { self.check_constexpr(&ty, &pos)?; }
        let shared = s.storage != Storage::Static && !constexpr;
        // what this file knows under the name, else what another file defines or declares
        let known = self.scopes[0].get(&name).cloned()
            .or_else(|| self.extern_globals.get(&name).filter(|_| shared).cloned().map(Named::Var));
        let mut var = match known {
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
            Some(Named::Function(_)) =>
                return Err(error(&pos, format!("'{name}' is already declared as a function"))),
            Some(Named::Enumerator(_)) => return Err(error(&pos, format!("'{name}' is already declared"))),
            None => {
                let label = self.unique_label("_g_", &name);
                let v = Rc::new(Variable {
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
        if self.peek() == &TokKind::Assign {
            if s.storage == Storage::Extern {
                return Err(self.err("an extern declaration cannot have an initializer"));
            }
            if self.initial_values.iter().any(|(v, _)| Rc::ptr_eq(v, &var)) {
                return Err(self.err(format!("'{name}' is initialised twice")));
            }
            var = self.static_init(var, constexpr)?;
        }
        if s.storage != Storage::Extern && !self.complete(&var.ty) {
            return Err(error(&pos, format!("the size of '{name}' is unknown")));
        }
        Ok(())
    }

    fn check_constexpr(&self, ty: &Type, pos: &SourcePos) -> Result<(), ParseError> {
        if self.peek() != &TokKind::Assign {
            return Err(error(pos, "a constexpr object needs an initializer"));
        }
        if !matches!(ty, Type::Int(_) | Type::Enum { .. }) {
            return Err(error(pos, "constexpr is only supported for scalar integer types"));
        }
        Ok(())
    }

    /// Replaces an object of static storage by the same one with a completed type or a constexpr
    /// value, wherever it is known.
    fn replace_global(&mut self, old: &Rc<Variable>, ty: Type, const_value: Option<i64>) -> Rc<Variable> {
        let new = Rc::new(Variable {
            name: old.name.clone(), label: old.label.clone(), ty, kind: old.kind, pos: old.pos.clone(),
            read_only: old.read_only, const_value,
        });
        for v in &mut self.globals {
            if Rc::ptr_eq(v, old) { *v = new.clone(); }
        }
        for (v, _) in &mut self.initial_values {
            if Rc::ptr_eq(v, old) { *v = new.clone(); }
        }
        for named in self.scopes.iter_mut().flat_map(|s| s.values_mut()) {
            if matches!(named, Named::Var(v) if Rc::ptr_eq(v, old)) { *named = Named::Var(new.clone()); }
        }
        if let Some(v) = self.extern_globals.get_mut(&new.name).filter(|v| Rc::ptr_eq(v, old)) { *v = new.clone(); }
        new
    }

    /// Reads `= initializer` of an object of static storage that is already in `globals`, and
    /// completes an array's size from it. Returns the variable as it is then.
    fn static_init(&mut self, var: Rc<Variable>, constexpr: bool) -> Result<Rc<Variable>, ParseError> {
        self.expect(&TokKind::Assign, "=")?;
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
        if self.eat(&TokKind::LBrace) {
            let n = if is_scalar_type(ty) {
                if self.peek() != &TokKind::RBrace {
                    self.initialize(ty, offset, items)?;
                    self.eat(&TokKind::Comma);
                }
                if self.peek() != &TokKind::RBrace || self.toks[self.i - 1].kind == TokKind::LBrace {
                    return Err(error(&pos, "a scalar needs exactly one initializer"));
                }
                1
            } else if self.peek() == &TokKind::RBrace {
                0 // `{}`: all zero
            } else {
                self.aggregate(ty, offset, items, true)?
            };
            if self.peek() != &TokKind::RBrace {
                return Err(self.err("too many initializers"));
            }
            self.bump();
            return Ok(n);
        }
        if let (Type::Array { element, length }, true) = (ty, self.at_string_initializer()) {
            let bytes = literal_bytes(&self.string_literal()?);
            let n = if *length < 0 { bytes.len() as i32 + 1 } else { *length };
            if !matches!(&**element, Type::Int(it) if it.bits == 8) || bytes.len() as i32 > n {
                return Err(error(&pos, "string literal does not fit"));
            }
            for (i, b) in bytes.iter().enumerate() {
                items.push(InitItem::number(offset + i as i32, 1, *b as i8 as i64));
            }
            return Ok(n);
        }
        if !is_scalar_type(ty) {
            return Err(error(&pos, "an array or struct needs a brace initializer"));
        }
        let e = self.assign()?;
        items.push(self.scalar_init(ty, e, offset, &pos)?);
        Ok(1)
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
                    return Err(self.err("only the outermost array may leave its size out"));
                }
                if !self.complete(element) {
                    return Err(self.err("an array of incomplete type"));
                }
                let size = self.size_of(element);
                let mut n = 0;
                while (open || n < *length) && self.peek() != &TokKind::RBrace {
                    let start = self.i;
                    self.member_init(element, offset + n * size, items)?;
                    if self.i == start {
                        return Err(self.err("too many initializers")); // an element without fields
                    }
                    n += 1;
                }
                Ok(n)
            }
            Type::Struct { name } => {
                let Some(fields) = self.struct_defs.get(name).cloned() else {
                    return Err(self.err(format!("struct {name} is incomplete")));
                };
                let mut at = offset;
                for (_, field) in &fields {
                    if self.peek() == &TokKind::RBrace { break; }
                    self.member_init(field, at, items)?;
                    at += self.size_of(field);
                }
                Ok(1)
            }
            _ => Err(self.err("expected array or struct")),
        }
    }

    /// The initializer of one element or field, and the comma behind it.
    fn member_init(&mut self, ty: &Type, offset: i32, items: &mut Vec<InitItem>) -> Result<(), ParseError> {
        if matches!(self.peek(), TokKind::Dot | TokKind::LBracket) {
            return Err(self.err("not supported yet: designated initializers"));
        }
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
    fn scalar_init(&self, ty: &Type, e: Expr, offset: i32, pos: &SourcePos) -> Result<InitItem, ParseError> {
        let v = check_expr(e).and_then(|e| assign_convert(e, ty)).map_err(|e| ParseError { pos: e.pos, msg: e.msg })?;
        if let Type::Pointer { .. } = ty {
            return self.address_constant(&v, offset)
                .ok_or_else(|| error(pos, "the initializer of a static pointer must be a constant address"));
        }
        let k = fold(&v).ok_or_else(|| error(pos, "the initializer of a static object must be a constant"))?;
        let size = self.size_of(ty);
        if let Type::Enum { signed_values, .. } = ty {
            if IntType::new(size as u8 * 8, *signed_values).wrap(k) != k {
                return Err(error(pos, format!("an object of type {} takes only its enumerators, not {k}", ty.name())));
            }
        }
        Ok(InitItem::number(offset, size, k))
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

    /// A function from its parameter list on: a prototype or a definition.
    fn function_def(&mut self, prog: &mut Program, dec: Declared, is_static: bool) -> Result<(), ParseError> {
        let Declared { name, ty: ret_ty, pos, .. } = dec;
        let parameters = self.parameters()?;
        let param_types: Vec<Type> = parameters.iter().map(|p| p.ty.clone()).collect();
        // The signature is known here, whether a body or a `;` follows: a call after a prototype
        // converts its arguments to the parameter types as one after the body does.
        let known = self.scopes[0].get(&name).cloned()
            .or_else(|| self.extern_functions.get(&name).filter(|_| !is_static).cloned().map(Named::Function));
        let label = match known {
            Some(Named::Function(label)) => {
                let first = &self.functions[&label];
                if first.return_type != ret_ty || first.param_types != param_types {
                    return Err(error(&pos, format!("conflicting types for '{name}' (first declared at {})", first.pos)));
                }
                label
            }
            Some(_) => return Err(error(&pos, format!("'{name}' is already declared as a variable"))),
            None => {
                // a `static` function has its name for itself: another file's gets another label
                let label = self.unique_label("_f_", &name);
                if !is_static {
                    self.extern_functions.insert(name.clone(), label.clone());
                }
                self.functions.insert(label.clone(), Signature {
                    name: name.clone(), return_type: ret_ty.clone(), param_types: param_types.clone(), pos: pos.clone(),
                });
                label
            }
        };
        self.scopes[0].insert(name.clone(), Named::Function(label.clone()));
        // The label's stem goes into the labels of the locals.
        let prev_function_name = self.current_function_name.replace(label["_f_".len()..].to_string());
        // Attributes after the parameter list: `[[nodiscard]]`, `[[dampf::asm("…")]]`, etc.
        let Attributes { interrupt: misplaced, asm_file, budget: misplaced_budget } = self.attributes()?;
        reject_budget(misplaced_budget)?;
        reject_interrupt(misplaced)?;

        // Function prototype without body: declaration only. Java's AstBuilder also adds
        // these to `functions` at first declaration, in order, so prototype-only functions
        // from a header (e.g. `game_init` in `sdevkit/loop.h`) appear in the dump before any
        // of the functions declared later.
        let is_prototype = self.eat(&TokKind::Semi);
        if is_prototype && asm_file.is_some() {
            return Err(misplaced_asm(&pos));
        }
        let mut interrupt = None;
        let mut budget = None;
        self.irq_hdma = LineHdma::default();
        let (body, locals, params) = if is_prototype {
            (None, Vec::new(), Vec::new())
        } else {
            if self.peek() != &TokKind::LBrace {
                return Err(self.err("expected the body of a function or ';'"));
            }
            if matches!(ret_ty, Type::Struct { .. }) {
                return Err(error(&pos, "structs returned by value are not supported"));
            }
            if let Some(f) = prog.functions.iter().find(|f| f.label == label && f.body.is_some()) {
                return Err(error(&pos, format!("redefinition of '{name}' (first defined at {})", f.definition_pos)));
            }
            self.current_locals.clear();
            self.scopes.push(HashMap::new());
            let mut params = Vec::new();
            for p in parameters {
                let Some(pname) = p.name else {
                    return Err(error(&p.pos, format!("a parameter of '{name}' has no name")));
                };
                if self.scopes[1].contains_key(&pname) {
                    return Err(error(&p.pos, format!("duplicate parameter '{pname}'")));
                }
                let label = self.local_label("_l_", &pname);
                let var = Rc::new(Variable {
                    name: pname.clone(), label, ty: p.ty, kind: Kind::Param, pos: p.pos,
                    read_only: false, const_value: None,
                });
                self.declare(&pname, Named::Var(var.clone()));
                params.push(var);
            }
            if self.pending_interrupt.is_some() && (ret_ty != Type::Void || !param_types.is_empty()) {
                return Err(ParseError { pos, msg: format!("an interrupt handler must be 'void {name}(void)' (DAMPF_INTERRUPT)") });
            }
            interrupt = self.pending_interrupt.take().map(|(kind, _)| kind);
            budget = self.pending_budget.take().map(|(cycles, _)| cycles);
            self.current_interrupt = interrupt;
            let body = self.block()?;
            self.scopes.pop();
            (Some(body), std::mem::take(&mut self.current_locals), params)
        };
        self.current_function_name = prev_function_name;

        // On redeclaration: Java's AstBuilder keeps the first Function and only updates
        // fields that the second declaration carries (notably the body). Match that.
        if let Some(existing) = prog.functions.iter_mut().find(|f| f.label == label) {
            if body.is_some() {
                existing.definition_pos = pos;
                existing.body = body;
                existing.params = params;
                existing.locals = locals;
                existing.asm_file = asm_file;
                existing.budget = budget;
                existing.irq_hdma = self.irq_hdma;
            }
            if interrupt.is_some() {
                existing.interrupt = interrupt;
            }
            return Ok(());
        }
        let f = Function {
            name, label, return_type: ret_ty, param_types, definition_pos: pos.clone(), pos,
            params, locals, body, interrupt, asm_file, budget, irq_hdma: self.irq_hdma,
        };
        prog.functions.push(f);
        Ok(())
    }

    // ---------- types ----------

    fn type_specifier(&mut self) -> Result<Type, ParseError> {
        match self.peek().clone() {
            TokKind::Kw(Keyword::Void) => {
                self.bump();
                Ok(Type::Void)
            }
            TokKind::Kw(Keyword::Struct) => self.struct_specifier(),
            TokKind::Kw(Keyword::Union) => Err(self.err("unions are not supported")),
            TokKind::Kw(Keyword::Enum) => self.enum_specifier(),
            // Compound integer specifiers (`signed char`, `unsigned short`, `int`,
            // `unsigned int`, …). Needed only for stdint.h's own `typedef signed char int8_t;`
            // style — user code is confined to the stdint typedefs by the subset rules.
            TokKind::Kw(Keyword::Signed | Keyword::Unsigned | Keyword::Short | Keyword::Long
                | Keyword::Int | Keyword::Char) => Ok(Type::Int(self.compound_int_specifier()?)),
            // C23 `typeof(expr)` / `typeof_unqual(expr)`: the type of the expression (or type
            // name) in parens, no run-time evaluation. An array is a pointer there.
            TokKind::Ident(name) if name == "typeof" || name == "typeof_unqual" => {
                self.bump();
                self.expect(&TokKind::LParen, "(")?;
                let ty = if self.starts_type(self.peek()) { self.type_name()? } else { decayed(&self.expression()?.ty()) };
                self.expect(&TokKind::RParen, ")")?;
                Ok(match ty {
                    Type::Pointer { target, .. } if name == "typeof_unqual" =>
                        Type::Pointer { target, volatile_target: false },
                    other => other,
                })
            }
            TokKind::Ident(name) => {
                let ty = builtin_type(&name).or_else(|| self.typedef_named(&name).cloned())
                    .ok_or_else(|| self.err(format!("expected a type, got identifier {name:?}")))?;
                self.bump();
                Ok(ty)
            }
            _ => Err(self.err("expected a type specifier")),
        }
    }

    /// True if a type name can start with this token.
    fn starts_type(&self, t: &TokKind) -> bool {
        match t {
            TokKind::Kw(k) => matches!(k, Keyword::Void | Keyword::Struct | Keyword::Union | Keyword::Enum
                | Keyword::Char | Keyword::Short | Keyword::Int | Keyword::Long | Keyword::Signed | Keyword::Unsigned
                | Keyword::Const | Keyword::Volatile),
            TokKind::Ident(name) => name == "typeof" || name == "typeof_unqual" || builtin_type(name).is_some()
                || self.typedef_named(name).is_some(),
            _ => false,
        }
    }

    /// True if the next tokens start a declaration (type specifier, possibly after
    /// storage keywords or `[[attribute]]`). Used by `statement` to decide whether
    /// a local declaration or an expression follows.
    fn at_declaration(&self) -> bool {
        let mut j = self.i;
        // Skip over any leading [[ ... ]] attributes.
        loop {
            if j + 1 < self.toks.len()
                && self.toks[j].kind == TokKind::LBracket
                && self.toks[j + 1].kind == TokKind::LBracket
            {
                j += 2;
                let mut depth: usize = 0;
                while j < self.toks.len() {
                    match &self.toks[j].kind {
                        TokKind::LBracket => { depth += 1; j += 1; }
                        TokKind::RBracket if depth > 0 => { depth -= 1; j += 1; }
                        TokKind::RBracket if j + 1 < self.toks.len()
                            && self.toks[j + 1].kind == TokKind::RBracket => { j += 2; break; }
                        TokKind::Eof => return false,
                        _ => { j += 1; }
                    }
                }
            } else { break; }
        }
        match &self.toks[j].kind {
            TokKind::Kw(Keyword::Static | Keyword::Extern | Keyword::Typedef) => true,
            TokKind::Ident(name) if name == "constexpr" || name == "inline" => true,
            t => self.starts_type(t),
        }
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
        self.scopes.push(HashMap::new());
        let mut statements = Vec::new();
        while self.peek() != &TokKind::RBrace {
            // Compile-time `static_assert(...)` inside a block: no statement enters the list.
            if self.at_static_assert() {
                self.static_assert()?;
            } else if self.at_declaration() {
                self.local_declaration(&mut statements)?;
            } else {
                statements.push(self.statement()?);
            }
        }
        let end = self.expect(&TokKind::RBrace, "}")?;
        self.scopes.pop();
        Ok(Stmt::Block { statements, pos: open, end })
    }

    /// Local variable declaration. One statement per initialiser (assignment); a declaration
    /// without an initialiser produces no statement — matches AstBuilder: the variable goes
    /// into the function's locals list; its reference comes through `Var` later.
    ///
    /// A `static` or `constexpr` local is a global with a name only its block sees. An automatic
    /// array or struct with an initialiser is copied from a hidden template in ROM.
    fn local_declaration(&mut self, out: &mut Vec<Stmt>) -> Result<(), ParseError> {
        self.skip_attributes()?;
        let s = self.specs()?;
        self.skip_attributes()?;
        if s.storage == Storage::Extern {
            return Err(self.err("not supported yet: 'extern' inside a function"));
        }
        if self.eat(&TokKind::Semi) {
            return Ok(());
        }
        loop {
            let d = self.declarator(&s)?;
            if self.peek() == &TokKind::LParen {
                return Err(error(&d.pos, "not supported yet: function declarations inside a function"));
            }
            if s.storage == Storage::Typedef {
                return Err(error(&d.pos, "not supported yet: typedef inside a function"));
            }
            self.local_variable(d, s.storage, out)?;
            if !self.eat(&TokKind::Comma) { break; }
        }
        self.expect(&TokKind::Semi, ";")?;
        Ok(())
    }

    fn local_variable(&mut self, d: Declared, storage: Storage, out: &mut Vec<Stmt>) -> Result<(), ParseError> {
        let Declared { name, ty, object_const, pos } = d;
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
            if self.peek() == &TokKind::Assign {
                var = self.static_init(var, constexpr)?;
            }
            unknown_size(&var.ty, self)?;
            self.declare(&name, Named::Var(var));
            return Ok(());
        }
        let assign = |var: &Rc<Variable>, value: Expr| Stmt::Expr {
            expr: Expr::Assign {
                target: Box::new(Expr::Var { var: var.clone(), pos: pos.clone() }),
                value: Box::new(value),
                pos: pos.clone(),
            },
            pos: pos.clone(),
        };
        let initialised = self.peek() == &TokKind::Assign;
        if initialised && (!is_scalar_type(&ty) || self.peek_at(1) == &TokKind::LBrace) {
            let label = self.local_label("_sl_", &format!("{name}__init"));
            let template = self.static_object(format!("{name} (initial value)"), label, ty, &pos, true);
            let template = self.static_init(template, false)?;
            unknown_size(&template.ty, self)?;
            let var = self.automatic(&name, template.ty.clone(), &pos);
            out.push(assign(&var, Expr::Var { var: template, pos: pos.clone() }));
            return Ok(());
        }
        unknown_size(&ty, self)?;
        // C: the variable is in scope inside its own initializer.
        let var = self.automatic(&name, ty, &pos);
        if initialised {
            self.bump();
            let value = self.assign()?;
            out.push(assign(&var, value));
        }
        Ok(())
    }

    /// A new object of static storage that belongs to a function. It is not in scope yet.
    fn static_object(&mut self, name: String, label: String, ty: Type, pos: &SourcePos, read_only: bool) -> Rc<Variable> {
        let v = Rc::new(Variable {
            name, label, ty, kind: Kind::StaticLocal, pos: pos.clone(), read_only, const_value: None,
        });
        self.globals.push(v.clone());
        v
    }

    /// A new automatic variable of the current function, in scope from here on.
    fn automatic(&mut self, name: &str, ty: Type, pos: &SourcePos) -> Rc<Variable> {
        let label = self.local_label("_l_", name);
        let v = Rc::new(Variable {
            name: name.to_string(), label, ty, kind: Kind::Local, pos: pos.clone(), read_only: false, const_value: None,
        });
        self.current_locals.push(v.clone());
        self.declare(name, Named::Var(v.clone()));
        v
    }

    fn statement(&mut self) -> Result<Stmt, ParseError> {
        // C23 attributes in statement position: `[[fallthrough]];`, `[[unreachable]];`, and
        // other `[[...]];` (ignored). Only make a Stmt node for the two that have one.
        if self.peek() == &TokKind::LBracket && self.peek_at(1) == &TokKind::LBracket {
            let pos = self.peek_pos().clone();
            self.bump();
            self.bump();
            // Capture the first identifier (the attribute's name), then scan up to `]]`.
            let mut attr_name: Option<String> = None;
            loop {
                match self.peek().clone() {
                    TokKind::RBracket if self.peek_at(1) == &TokKind::RBracket => {
                        self.bump(); self.bump();
                        break;
                    }
                    TokKind::Ident(n) if n == "dampf" && matches!(self.peek_at(3), TokKind::Ident(n) if n == "asm") =>
                        return Err(misplaced_asm(&pos)),
                    TokKind::Ident(n) if n == "dampf" && self.at_attribute("budget") => return Err(misplaced_budget(&pos)),
                    TokKind::Ident(n) => {
                        if attr_name.is_none() { attr_name = Some(n); }
                        self.bump();
                    }
                    TokKind::Eof => return Err(self.err("unterminated attribute")),
                    _ => { self.bump(); }
                }
            }
            // Attributes stand alone as a statement if followed by `;`.
            if self.peek() == &TokKind::Semi {
                self.bump();
                return Ok(match attr_name.as_deref() {
                    Some("fallthrough") => Stmt::Fallthrough { pos },
                    Some("unreachable") => Stmt::Unreachable { pos },
                    _ => Stmt::Block { statements: vec![], pos: pos.clone(), end: pos },
                });
            }
            // Otherwise the attribute attaches to a following statement; fall through.
        }
        if self.at_static_assert() {
            let pos = self.peek_pos().clone();
            self.static_assert()?;
            return Ok(Stmt::Block { statements: vec![], pos: pos.clone(), end: pos });
        }
        // Dampf intrinsics at statement level — AstBuilder lowers these to dedicated Stmt
        // kinds that the dump renders with the `UNSUPPORTED Stmt: <Name>` default-case line.
        if let TokKind::Ident(name) = self.peek().clone() {
            let pos = self.peek_pos().clone();
            if name == "__dampf_range" || name == "__dampf_irq_hdma" {
                self.bump();
                let args = self.arguments()?;
                self.expect(&TokKind::Semi, ";")?;
                return self.hint(&name, args, pos);
            }
            if name == "__dampf_unreachable" || name == "unreachable" && self.lookup(&name).is_none() {
                self.bump();
                if !self.arguments()?.is_empty() {
                    return Err(error(&pos, "unreachable() takes no arguments"));
                }
                self.expect(&TokKind::Semi, ";")?;
                return Ok(Stmt::Unreachable { pos });
            }
            if self.peek_at(1) == &TokKind::Colon {
                return Err(error(&pos, "not supported yet: labels and goto"));
            }
        }
        match self.peek() {
            TokKind::LBrace => self.block(),
            TokKind::Semi => {
                // Empty statement: C allows `;`. The Java dump never emits anything for these;
                // return an empty block, which the dump collapses.
                let pos = self.peek_pos().clone(); self.bump();
                Ok(Stmt::Block { statements: vec![], pos: pos.clone(), end: pos })
            }
            TokKind::Kw(Keyword::Return) => {
                let pos = self.peek_pos().clone(); self.bump();
                let value = if self.peek() == &TokKind::Semi { None } else { Some(self.expression()?) };
                self.expect(&TokKind::Semi, ";")?;
                // Implicit conversion to the function's return type lives in the checker,
                // where expression types have settled (Expr::Binary's parser type is wider
                // than the final).
                Ok(Stmt::Return { value, pos })
            }
            TokKind::Kw(Keyword::If) => self.if_stmt(),
            TokKind::Kw(Keyword::While) => self.while_stmt(),
            TokKind::Kw(Keyword::Do) => self.do_while_stmt(),
            TokKind::Kw(Keyword::For) => self.for_stmt(),
            TokKind::Kw(Keyword::Break) => {
                if self.break_depth == 0 { return Err(self.err("'break' outside a loop or switch")); }
                let pos = self.peek_pos().clone(); self.bump();
                self.expect(&TokKind::Semi, ";")?;
                Ok(Stmt::Break { pos })
            }
            TokKind::Kw(Keyword::Switch) => self.switch_stmt(),
            TokKind::Kw(Keyword::Continue) => {
                if self.loop_depth == 0 { return Err(self.err("'continue' outside a loop")); }
                let pos = self.peek_pos().clone(); self.bump();
                self.expect(&TokKind::Semi, ";")?;
                Ok(Stmt::Continue { pos })
            }
            TokKind::Kw(Keyword::Case | Keyword::Default) =>
                Err(self.err("not supported yet: 'case' and 'default' labels that are not directly in the switch body")),
            _ => {
                let pos = self.peek_pos().clone();
                let e = self.expression()?;
                self.expect(&TokKind::Semi, ";")?;
                // Unwrap a non-Var compound assignment into AstBuilder's two-statement
                // block pattern (hidden address temp, then write through its deref). The
                // simple `v op= x` case stays an Expr, as before.
                if let Expr::LvalueCompoundAssign { target, op, rhs, pos: p } = e {
                    return self.expand_lvalue_compound_assign(*target, op, *rhs, p);
                }
                Ok(Stmt::Expr { expr: e, pos })
            }
        }
    }

    /// Expand `lvalue op= rhs` where `lvalue` isn't a plain Var into the Block AstBuilder
    /// produces for `lvalueCompoundAssign`: a hidden `(the address of the left side)` local
    /// Variable of pointer type gets `&lvalue`, then `*temp = *temp op rhs` (through the
    /// usual integer promotion and assign-convert insertion).
    fn expand_lvalue_compound_assign(
        &mut self, target: Expr, op: BinOp, rhs: Expr, pos: SourcePos,
    ) -> Result<Stmt, ParseError> {
        let target_ty = target.ty();
        let ptr_ty = Type::Pointer {
            target: Box::new(target_ty.clone()),
            volatile_target: false,
        };
        // Hidden pointer temporary — name matches Java's exact phrase so the dump lines up.
        let label = format!("lhs{}", self.anonymous);
        self.anonymous += 1;
        let hidden_var = Rc::new(Variable {
            name: "(the address of the left side)".to_string(),
            label: self.local_label("_l_", &label),
            ty: ptr_ty.clone(),
            kind: Kind::Local,
            pos: pos.clone(),
            read_only: false,
            const_value: None,
        });
        self.current_locals.push(hidden_var.clone());
        let addr_of = Expr::AddressOf {
            lvalue: Box::new(target.clone()),
            ty: ptr_ty,
            pos: target.pos().clone(),
        };
        let stmt1 = Stmt::Expr {
            expr: Expr::Assign {
                target: Box::new(Expr::Var { var: hidden_var.clone(), pos: pos.clone() }),
                value: Box::new(addr_of),
                pos: pos.clone(),
            },
            pos: pos.clone(),
        };
        let deref_lhs = Expr::Deref {
            pointer: Box::new(Expr::Var { var: hidden_var.clone(), pos: target.pos().clone() }),
            ty: target_ty.clone(),
            pos: target.pos().clone(),
        };
        let deref_in_binary = Expr::Deref {
            pointer: Box::new(Expr::Var { var: hidden_var.clone(), pos: target.pos().clone() }),
            ty: target_ty,
            pos: target.pos().clone(),
        };
        let binop = self.binary(op, deref_in_binary, rhs, pos.clone())?;
        let stmt2 = Stmt::Expr {
            expr: Expr::Assign {
                target: Box::new(deref_lhs),
                value: Box::new(binop),
                pos: pos.clone(),
            },
            pos: pos.clone(),
        };
        Ok(Stmt::Block { statements: vec![stmt1, stmt2], pos: pos.clone(), end: pos })
    }

    /// `__dampf_range(v, lo, hi)`, whose bounds MIR lowering turns into the check Java emits, and
    /// `__dampf_irq_hdma(channels, bytes)`, which is kept for the check of the IRQ's window.
    fn hint(&mut self, name: &str, args: Vec<Expr>, pos: SourcePos) -> Result<Stmt, ParseError> {
        if name == "__dampf_irq_hdma" {
            let [channels, bytes] = args.as_slice() else {
                return Err(error(&pos, "SDEVKIT_IRQ_HDMA needs two arguments: the channels (SDEVKIT_HDMA_CHANNELn or'ed) and the \
                    bytes they write on the line"));
            };
            if self.current_interrupt != Some(Interrupt::IRQ) {
                return Err(error(&pos, "SDEVKIT_IRQ_HDMA belongs in the IRQ handler (DAMPF_INTERRUPT(irq) void game_irq(void))"));
            }
            let byte = |e: &Expr, what: &str| const_int(e).and_then(|k| u8::try_from(k).ok())
                .ok_or_else(|| error(e.pos(), format!("SDEVKIT_IRQ_HDMA: the {what} must be a constant from 0 to 255")));
            let (channels, bytes) = (byte(channels, "channels")?, byte(bytes, "bytes")?);
            self.irq_hdma.channels |= channels;
            self.irq_hdma.bytes = self.irq_hdma.bytes.max(bytes);
            return Ok(Stmt::Block { statements: vec![], pos: pos.clone(), end: pos });
        }
        let [v, lo, hi] = args.as_slice() else {
            return Err(error(&pos, "DAMPF_RANGE needs three arguments: a variable, the lowest and the highest value"));
        };
        let var = match v {
            Expr::Var { var, .. } if matches!(var.kind, Kind::Local | Kind::Param)
                && matches!(var.ty, Type::Int(_) | Type::Enum { .. }) => var.clone(),
            _ => return Err(error(&pos, "DAMPF_RANGE needs a local variable or parameter of an integer type")),
        };
        let bound = |e: &Expr| {
            let k = const_int(e).ok_or_else(|| error(e.pos(), "the bounds of DAMPF_RANGE must be constants"))?;
            match &var.ty {
                Type::Int(it) if it.wrap(k) != k =>
                    Err(error(e.pos(), format!("DAMPF_RANGE: {k} is outside the range of {}", it.name()))),
                _ => Ok(k),
            }
        };
        let (lo, hi) = (bound(lo)?, bound(hi)?);
        if lo > hi {
            return Err(error(&pos, "DAMPF_RANGE: the lowest value is above the highest"));
        }
        Ok(Stmt::Range { var: Some(var), lo, hi, pos })
    }

    /// The body of a loop, in which `break` and `continue` are allowed.
    fn loop_body(&mut self) -> Result<Stmt, ParseError> {
        self.loop_depth += 1;
        self.break_depth += 1;
        let body = self.statement()?;
        self.loop_depth -= 1;
        self.break_depth -= 1;
        Ok(body)
    }

    fn if_stmt(&mut self) -> Result<Stmt, ParseError> {
        let pos = self.peek_pos().clone(); self.bump();
        self.expect(&TokKind::LParen, "(")?;
        let cond = self.expression()?;
        self.expect(&TokKind::RParen, ")")?;
        let then = self.statement()?;
        let otherwise = if self.eat(&TokKind::Kw(Keyword::Else)) {
            Some(Box::new(self.statement()?))
        } else { None };
        Ok(Stmt::If { cond, then: Box::new(then), otherwise, pos })
    }

    fn while_stmt(&mut self) -> Result<Stmt, ParseError> {
        let pos = self.peek_pos().clone(); self.bump();
        self.expect(&TokKind::LParen, "(")?;
        let cond = self.expression()?;
        self.expect(&TokKind::RParen, ")")?;
        let body = self.loop_body()?;
        Ok(Stmt::While { cond, body: Box::new(body), pos })
    }

    fn do_while_stmt(&mut self) -> Result<Stmt, ParseError> {
        let pos = self.peek_pos().clone(); self.bump();
        let body = self.loop_body()?;
        self.expect(&TokKind::Kw(Keyword::While), "while")?;
        self.expect(&TokKind::LParen, "(")?;
        let cond = self.expression()?;
        self.expect(&TokKind::RParen, ")")?;
        self.expect(&TokKind::Semi, ";")?;
        Ok(Stmt::DoWhile { body: Box::new(body), cond, pos })
    }

    /// Switch: parses `switch (value) { body }` where `body` is a flat list of statements
    /// interleaved with `case <int>:` and `default:` labels. The dump renders the whole thing
    /// as one-line `UNSUPPORTED Stmt: Switch`, so field contents don't affect the dump — but
    /// MIR lowering needs the real tree.
    fn switch_stmt(&mut self) -> Result<Stmt, ParseError> {
        let pos = self.peek_pos().clone();
        self.bump(); // `switch`
        self.expect(&TokKind::LParen, "(")?;
        let value = self.expression()?;
        self.expect(&TokKind::RParen, ")")?;
        if self.peek() != &TokKind::LBrace {
            return Err(self.err("expected `{` after switch(...)"));
        }
        self.bump();
        // C integer promotion: a switch's scrutinee is always promoted to int, so Java's MIR
        // switches on i32. The case values are converted to the same type.
        let ty = self.promoted(&value, &pos)?;
        let value = match value.ty() {
            Type::Int(it) if it == ty => value,
            _ => Expr::Convert { operand: Box::new(value), ty: ty.clone(), explicit: false, pos: pos.clone() },
        };
        self.break_depth += 1;
        self.scopes.push(HashMap::new());
        let mut body: Vec<Stmt> = Vec::new();
        let mut seen: HashSet<Option<i64>> = HashSet::new();
        while self.peek() != &TokKind::RBrace {
            let p = self.peek_pos().clone();
            let label = match self.peek() {
                TokKind::Eof => return Err(self.err("unterminated switch body")),
                TokKind::Kw(Keyword::Case) => {
                    self.bump();
                    let k = const_int(&self.conditional()?)
                        .ok_or_else(|| error(&p, "a case label must be an integer constant"))?;
                    Some(ty.wrap(k))
                }
                TokKind::Kw(Keyword::Default) => { self.bump(); None }
                _ => {
                    if self.at_static_assert() {
                        self.static_assert()?;
                    } else if self.at_declaration() {
                        self.local_declaration(&mut body)?;
                    } else {
                        body.push(self.statement()?);
                    }
                    continue;
                }
            };
            self.expect(&TokKind::Colon, ":")?;
            if !seen.insert(label) {
                return Err(error(&p, match label {
                    None => "more than one default label".to_string(),
                    Some(v) => format!("duplicate case value {v}"),
                }));
            }
            body.push(Stmt::Case { value: label, pos: p });
        }
        self.bump(); // `}`
        self.scopes.pop();
        self.break_depth -= 1;
        Ok(Stmt::Switch { value, body, pos })
    }

    fn for_stmt(&mut self) -> Result<Stmt, ParseError> {
        let pos = self.peek_pos().clone(); self.bump();
        self.expect(&TokKind::LParen, "(")?;
        self.scopes.push(HashMap::new());

        // init: either a declaration, an expression, or empty
        let init: Option<Box<Stmt>> = if self.eat(&TokKind::Semi) {
            None
        } else if self.at_declaration() {
            // Java wraps a declaration init in a Block even when there is only one assign.
            let mut inits: Vec<Stmt> = Vec::new();
            self.local_declaration(&mut inits)?;
            Some(Box::new(Stmt::Block {
                statements: inits, pos: pos.clone(), end: pos.clone(),
            }))
        } else {
            let mut parts = Vec::new();
            loop {
                let pos = self.peek_pos().clone();
                parts.push(Stmt::Expr { expr: self.expression()?, pos });
                if !self.eat(&TokKind::Comma) { break; }
            }
            self.expect(&TokKind::Semi, ";")?;
            Some(Box::new(if parts.len() == 1 { parts.remove(0) } else {
                Stmt::Block { statements: parts, pos: pos.clone(), end: pos.clone() }
            }))
        };

        // cond
        let cond = if self.peek() == &TokKind::Semi {
            None
        } else {
            Some(self.expression()?)
        };
        self.expect(&TokKind::Semi, ";")?;

        // step: zero or more comma-separated expressions
        let mut step: Vec<Expr> = Vec::new();
        if self.peek() != &TokKind::RParen {
            loop {
                step.push(self.expression()?);
                if !self.eat(&TokKind::Comma) { break; }
            }
        }
        self.expect(&TokKind::RParen, ")")?;

        let body = self.loop_body()?;
        self.scopes.pop();
        Ok(Stmt::For { init, cond, step, body: Box::new(body), pos })
    }

    // ---------- expressions ----------

    fn expression(&mut self) -> Result<Expr, ParseError> { self.assign() }

    fn assign(&mut self) -> Result<Expr, ParseError> {
        let cast = self.at_cast();
        let left = self.conditional()?;
        let assignable = |pos: &SourcePos| match left.ty() {
            // `(void)x` leaves nothing in the tree but `x`
            _ if cast => Err(error(pos, "a cast cannot be assigned to")),
            Type::Array { .. } => Err(error(pos, "arrays cannot be assigned")),
            _ => Ok(()),
        };
        let compound = match self.peek() {
            TokKind::Assign => {
                let pos = self.peek_pos().clone(); self.bump();
                assignable(&pos)?;
                let right = self.assign()?;
                return Ok(Expr::Assign { target: Box::new(left), value: Box::new(right), pos });
            }
            TokKind::PlusAssign    => BinOp::Add,
            TokKind::MinusAssign   => BinOp::Sub,
            TokKind::StarAssign    => BinOp::Mul,
            TokKind::SlashAssign   => BinOp::Div,
            TokKind::PercentAssign => BinOp::Mod,
            TokKind::AmpAssign     => BinOp::And,
            TokKind::PipeAssign    => BinOp::Or,
            TokKind::CaretAssign   => BinOp::Xor,
            TokKind::ShlAssign     => BinOp::Shl,
            TokKind::ShrAssign     => BinOp::Shr,
            _ => return Ok(left),
        };
        let pos = self.peek_pos().clone(); self.bump();
        assignable(&pos)?;
        let right = self.assign()?;
        // AstBuilder's `lvalueCompoundAssign` kicks in only when the lvalue has side
        // effects (a `Call`, a `PostIncDec`, or a nested `Assign`). Otherwise it
        // duplicates the lvalue in the expanded `lhs = lhs op rhs` — cheap and matches
        // the Java dump for `arr[i] |= x` with a plain index.
        if has_side_effects(&left) {
            return Ok(Expr::LvalueCompoundAssign { target: Box::new(left), op: compound, rhs: Box::new(right), pos });
        }
        let value = self.binary(compound, left.clone(), right, pos.clone())?;
        Ok(Expr::Assign { target: Box::new(left), value: Box::new(value), pos })
    }

    /// Whether a cast starts here: `(` and a type.
    fn at_cast(&self) -> bool {
        self.peek() == &TokKind::LParen && self.starts_type(self.peek_at(1))
    }

    fn conditional(&mut self) -> Result<Expr, ParseError> {
        let c = self.log_or()?;
        if self.peek() == &TokKind::Question {
            let pos = self.peek_pos().clone(); self.bump();
            let t = self.expression()?;
            self.expect(&TokKind::Colon, ":")?;
            let e = self.conditional()?;
            let ty = match (value_type(&t.ty()), value_type(&e.ty())) {
                (Type::Int(a), Type::Int(b)) => Type::Int(common_int(&a, &b)),
                (p @ Type::Pointer { .. }, _) | (_, p @ Type::Pointer { .. }) => p,
                _ => return Err(error(&pos, "the branches of ?: must both be numbers or pointers")),
            };
            return Ok(Expr::Conditional { cond: Box::new(c), then: Box::new(t), otherwise: Box::new(e), ty, pos });
        }
        Ok(c)
    }

    fn log_or(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.log_and()?;
        while self.peek() == &TokKind::OrOr {
            let pos = self.peek_pos().clone(); self.bump();
            let r = self.log_and()?;
            e = Expr::Logical { and: false, left: Box::new(e), right: Box::new(r), pos };
        }
        Ok(e)
    }
    fn log_and(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.bit_or()?;
        while self.peek() == &TokKind::AndAnd {
            let pos = self.peek_pos().clone(); self.bump();
            let r = self.bit_or()?;
            e = Expr::Logical { and: true, left: Box::new(e), right: Box::new(r), pos };
        }
        Ok(e)
    }

    fn bit_or(&mut self) -> Result<Expr, ParseError> { self.left_assoc(&[(TokKind::Pipe, BinOp::Or)], Self::bit_xor) }
    fn bit_xor(&mut self) -> Result<Expr, ParseError> { self.left_assoc(&[(TokKind::Caret, BinOp::Xor)], Self::bit_and) }
    fn bit_and(&mut self) -> Result<Expr, ParseError> { self.left_assoc(&[(TokKind::Amp, BinOp::And)], Self::equality) }
    fn equality(&mut self) -> Result<Expr, ParseError> {
        self.left_assoc(&[(TokKind::Eq, BinOp::Eq), (TokKind::Ne, BinOp::Ne)], Self::relational)
    }
    fn relational(&mut self) -> Result<Expr, ParseError> {
        self.left_assoc(&[(TokKind::Lt, BinOp::Lt), (TokKind::Le, BinOp::Le), (TokKind::Gt, BinOp::Gt), (TokKind::Ge, BinOp::Ge)], Self::shift)
    }
    fn shift(&mut self) -> Result<Expr, ParseError> {
        self.left_assoc(&[(TokKind::Shl, BinOp::Shl), (TokKind::Shr, BinOp::Shr)], Self::additive)
    }
    fn additive(&mut self) -> Result<Expr, ParseError> {
        self.left_assoc(&[(TokKind::Plus, BinOp::Add), (TokKind::Minus, BinOp::Sub)], Self::multiplicative)
    }
    fn multiplicative(&mut self) -> Result<Expr, ParseError> {
        self.left_assoc(&[(TokKind::Star, BinOp::Mul), (TokKind::Slash, BinOp::Div), (TokKind::Percent, BinOp::Mod)], Self::unary)
    }

    fn left_assoc(&mut self, ops: &[(TokKind, BinOp)], next: fn(&mut Self) -> Result<Expr, ParseError>) -> Result<Expr, ParseError> {
        let mut e = next(self)?;
        while let Some((_, op)) = ops.iter().find(|(k, _)| self.peek() == k) {
            let pos = self.peek_pos().clone(); self.bump();
            let r = next(self)?;
            e = self.binary(*op, e, r, pos)?;
        }
        Ok(e)
    }

    /// A binary operator with the type of its result; the checker converts the operands. Pointer
    /// arithmetic has nodes of its own: PointerAdd with the pointer on the left, as in Java, and
    /// PointerDiff. An array operand counts as a pointer to its first element.
    fn binary(&self, op: BinOp, left: Expr, right: Expr, pos: SourcePos) -> Result<Expr, ParseError> {
        let (lt, rt) = (value_type(&left.ty()), value_type(&right.ty()));
        let ty = match (&lt, &rt) {
            (Type::Int(a), Type::Int(b)) => match op {
                _ if op.is_cmp() => I32,
                _ if op.is_shift() => promote_int(a),
                _ => common_int(a, b),
            },
            (Type::Pointer { .. }, Type::Int(_)) if matches!(op, BinOp::Add | BinOp::Sub) => {
                self.element_size(&lt, &pos)?;
                return Ok(Expr::PointerAdd {
                    pointer: Box::new(left), offset: Box::new(right), subtract: op == BinOp::Sub, ty: lt, pos,
                });
            }
            (Type::Int(_), Type::Pointer { .. }) if op == BinOp::Add => {
                self.element_size(&rt, &pos)?;
                return Ok(Expr::PointerAdd {
                    pointer: Box::new(right), offset: Box::new(left), subtract: false, ty: rt, pos,
                });
            }
            (Type::Pointer { .. }, Type::Pointer { .. }) if op == BinOp::Sub => {
                self.element_size(&lt, &pos)?;
                return Ok(Expr::Unsupported {
                    name: "PointerDiff", ty: Type::Int(I32), pos, const_value: None, label: None,
                    side_effects: has_side_effects(&left) || has_side_effects(&right), operands: vec![left, right],
                });
            }
            (Type::Pointer { .. } | Type::Int(_), Type::Pointer { .. }) | (Type::Pointer { .. }, Type::Int(_)) => {
                if !op.is_cmp() {
                    return Err(error(&pos, format!("operator '{}' does not work on pointers", op.symbol())));
                }
                I32
            }
            (Type::Void, _) | (_, Type::Void) => return Err(error(&pos, "a void value is used")),
            _ => return Err(error(&pos, format!("operator '{}' does not work on {} and {}", op.symbol(), lt.name(), rt.name()))),
        };
        Ok(Expr::Binary { op, left: Box::new(left), right: Box::new(right), ty, pos })
    }

    /// The promoted type of a number.
    fn promoted(&self, e: &Expr, pos: &SourcePos) -> Result<IntType, ParseError> {
        match value_type(&e.ty()) {
            Type::Int(it) => Ok(promote_int(&it)),
            Type::Void => Err(error(pos, "a void value is used")),
            t => Err(error(pos, format!("a number is needed here, not {}", t.name()))),
        }
    }

    fn unary(&mut self) -> Result<Expr, ParseError> {
        let pos = self.peek_pos().clone();
        match self.peek().clone() {
            TokKind::Minus | TokKind::Tilde => {
                let op = if self.bump().kind == TokKind::Minus { UnOp::Neg } else { UnOp::Not };
                let operand = self.unary()?;
                let ty = self.promoted(&operand, &pos)?;
                Ok(Expr::Unary { op, operand: Box::new(operand), ty, pos })
            }
            TokKind::Plus => {
                self.bump();
                let operand = self.unary()?;
                let ty = self.promoted(&operand, &pos)?;
                if operand.ty() == Type::Int(ty.clone()) { return Ok(operand); }
                Ok(Expr::Convert { operand: Box::new(operand), ty, explicit: false, pos })
            }
            // Pre-increment / pre-decrement. AstBuilder has two lowerings, picked by whether
            // the lvalue has side effects:
            //   no side effects: `++E` → `E = E + 1` (we duplicate E in place).
            //   side effects:    `++E` → `E++ + 1` (PostIncDec evaluates E once, then + 1),
            //                    converted back to E's type.
            TokKind::Inc | TokKind::Dec => {
                let increment = self.bump().kind == TokKind::Inc;
                if self.at_cast() {
                    return Err(error(&pos, "a cast cannot be assigned to"));
                }
                let target = self.unary()?;
                let ty = target.ty();
                if let Type::Array { .. } = ty {
                    return Err(error(&pos, "arrays cannot be assigned"));
                }
                if let Type::Enum { display, .. } = &ty {
                    return Err(error(&pos, format!("'{}' cannot be used on an object of type {}: it takes only its enumerators",
                        if increment { "++" } else { "--" }, shown(display))));
                }
                let op = if increment { BinOp::Add } else { BinOp::Sub };
                let one = Expr::Const { value: 1, ty: I32, pos: pos.clone() };
                if !has_side_effects(&target) {
                    let value = self.binary(op, target.clone(), one, pos.clone())?;
                    return Ok(Expr::Assign { target: Box::new(target), value: Box::new(value), pos });
                }
                let old = Expr::PostIncDec { target: Box::new(target), increment, step: 1, pos: pos.clone() };
                let value = self.binary(op, old, one, pos.clone())?;
                Ok(match ty {
                    Type::Int(ty) if value.ty() != Type::Int(ty.clone()) =>
                        Expr::Convert { operand: Box::new(value), ty, explicit: false, pos },
                    _ => value,
                })
            }
            // Pointer dereference: `*ptr` → pointee type.
            TokKind::Star => {
                self.bump();
                let pointer = self.unary()?;
                match decayed(&pointer.ty()) {
                    Type::Pointer { target, .. } if *target == Type::Void =>
                        Err(error(&pos, "cannot dereference a void pointer")),
                    Type::Pointer { target, .. } => Ok(Expr::Deref { pointer: Box::new(pointer), ty: *target, pos }),
                    _ => Err(error(&pos, "'*' needs a pointer")),
                }
            }
            // Address-of: `&x` → pointer to x's type.
            TokKind::Amp => {
                self.bump();
                let lvalue = self.unary()?;
                let ty = Type::Pointer { target: Box::new(lvalue.ty()), volatile_target: false };
                Ok(Expr::AddressOf { lvalue: Box::new(lvalue), ty, pos })
            }
            // sizeof — dampf's size in bytes on the SNES, folded to a Const uint32_t.
            TokKind::Kw(Keyword::Sizeof) => {
                self.bump();
                let ty = if self.peek() == &TokKind::LParen && self.starts_type(self.peek_at(1)) {
                    self.bump();
                    let ty = self.type_name()?;
                    self.expect(&TokKind::RParen, ")")?;
                    ty
                } else {
                    self.unary()?.ty()
                };
                if !self.complete(&ty) {
                    return Err(error(&pos, "sizeof of an incomplete type"));
                }
                Ok(Expr::Const { value: self.size_of(&ty) as i64, ty: U32, pos })
            }
            TokKind::Bang => {
                self.bump();
                let operand = self.unary()?;
                Ok(Expr::LogicalNot { operand: Box::new(operand), pos })
            }
            TokKind::LParen if self.starts_type(self.peek_at(1)) => {
                self.bump();
                let ty = self.type_name()?;
                self.expect(&TokKind::RParen, ")")?;
                if self.peek() == &TokKind::LBrace {
                    return Err(error(&pos, "not supported yet: compound literals"));
                }
                let operand = self.unary()?;
                match ty {
                    Type::Int(ty) => Ok(Expr::Convert { operand: Box::new(operand), ty, explicit: true, pos }),
                    Type::Void => Ok(operand),
                    Type::Enum { display, signed_values } =>
                        Ok(Expr::ToEnum { operand: Box::new(operand), display, signed_values, pos }),
                    // The checker fills in the operand's value if it is constant.
                    Type::Pointer { .. } => Ok(Expr::Unsupported {
                        name: "PointerCast", ty, pos, side_effects: has_side_effects(&operand), const_value: None,
                        operands: vec![operand], label: None,
                    }),
                    _ => Err(error(&pos, format!("cannot cast to {}", ty.name()))),
                }
            }
            _ => self.postfix(),
        }
    }

    fn postfix(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.primary()?;
        loop {
            let pos = self.peek_pos().clone();
            match self.peek() {
                TokKind::Inc | TokKind::Dec => {
                    let increment = self.bump().kind == TokKind::Inc;
                    self.element_size(&e.ty(), &pos)?;
                    e = Expr::PostIncDec { target: Box::new(e), increment, step: 1, pos };
                }
                // Array/pointer subscript: `base[idx]` → element type. C allows `2[a]`.
                TokKind::LBracket => {
                    self.bump();
                    let index = self.expression()?;
                    self.expect(&TokKind::RBracket, "]")?;
                    let (base, index) = match decayed(&e.ty()) {
                        Type::Pointer { .. } => (e, index),
                        _ => (index, e),
                    };
                    let Type::Pointer { target, .. } = decayed(&base.ty()) else {
                        return Err(error(&pos, "'[]' needs an array or a pointer"));
                    };
                    if !self.complete(&target) {
                        return Err(error(&pos, "indexing an array of incomplete type"));
                    }
                    e = Expr::Index { base: Box::new(base), index: Box::new(index), ty: *target, pos };
                }
                // Struct member access: `base.name` → type of that field. `base->name` is
                // `(*base).name`; reflect that in the AST.
                TokKind::Dot | TokKind::Arrow => {
                    if self.bump().kind == TokKind::Arrow {
                        let Type::Pointer { target, .. } = decayed(&e.ty()) else {
                            return Err(error(&pos, "'->' needs a pointer to a struct"));
                        };
                        e = Expr::Deref { pointer: Box::new(e), ty: *target, pos: pos.clone() };
                    }
                    let field = self.ident()?;
                    let ty = self.field_type(&e.ty(), &field, &pos)?;
                    e = Expr::Member { base: Box::new(e), field, ty, pos };
                }
                // `_Generic(...)(x)`: the selection has given a function's name.
                TokKind::LParen => {
                    let Expr::Unsupported { name: "FunctionName", label: Some(label), pos, .. } = &e else {
                        return Err(error(&pos, "not supported yet: calling the result of an expression"));
                    };
                    let name = label.trim_start_matches("_f_").to_string();
                    e = self.call(name, pos.clone())?;
                }
                _ => break,
            }
        }
        Ok(e)
    }

    fn primary(&mut self) -> Result<Expr, ParseError> {
        let pos = self.peek_pos().clone();
        match self.peek().clone() {
            TokKind::IntLit(v, suffix) => {
                self.bump();
                let unsigned = match suffix {
                    IntSuffix::None => false,
                    IntSuffix::U => true,
                    _ => return Err(error(&pos, "the 'l' suffix is not supported: on the PC it makes a 64-bit long")),
                };
                if v > u32::MAX as u64 {
                    return Err(error(&pos, "an integer constant does not fit in 32 bits (on the PC it would be a 64-bit long)"));
                }
                // A hexadecimal constant above INT32_MAX is unsigned. (A decimal one would be a
                // long on the PC; the token does not say which it is.)
                let ty = if unsigned || v > i32::MAX as u64 { U32 } else { I32 };
                Ok(Expr::Const { value: v as i64, ty, pos })
            }
            TokKind::CharLit(ch) => {
                self.bump();
                if ch > 127 {
                    return Err(error(&pos,
                        "character constants above 127 are not supported (their value depends on the signedness of char)"));
                }
                Ok(Expr::Const { value: ch as i64, ty: I32, pos })
            }
            TokKind::StringLit(_) => {
                let content = self.string_literal()?;
                let var = self.string_object(&content, &pos);
                Ok(Expr::Var { var, pos })
            }
            TokKind::Ident(name) => {
                self.bump();
                // C23 keyword constants, AstBuilder lowers them to int32_t constants.
                match name.as_str() {
                    "_Generic" => return self.generic_selection(pos),
                    "true" => return Ok(Expr::Const { value: 1, ty: I32, pos }),
                    "false" | "nullptr" => return Ok(Expr::Const { value: 0, ty: I32, pos }),
                    _ => {}
                }
                if self.peek() == &TokKind::LParen {
                    return self.call(name, pos);
                }
                match self.lookup(&name) {
                    Some(Named::Var(var)) => Ok(Expr::Var { var: var.clone(), pos }),
                    Some(Named::Enumerator(value)) => Ok(Expr::Const { value: *value, ty: I32, pos }),
                    // `_Generic(...) → abs_i16`: lets the `(args)` behind the selection find it.
                    // Anywhere else the checker refuses it.
                    Some(Named::Function(label)) => Ok(self.function_name(label, pos)),
                    None => Err(error(&pos, format!("'{name}' is not declared"))),
                }
            }
            TokKind::LParen => {
                self.bump();
                let e = self.expression()?;
                self.expect(&TokKind::RParen, ")")?;
                Ok(e)
            }
            _ => Err(self.err(format!("unexpected {:?} in expression", self.peek()))),
        }
    }

    /// The name of a declared function, by its label; its type is the one a call gives.
    fn function_name(&self, label: &str, pos: SourcePos) -> Expr {
        Expr::Unsupported {
            name: "FunctionName", ty: self.functions[label].return_type.clone(), pos, side_effects: false,
            const_value: None, operands: Vec::new(), label: Some(label.to_string()),
        }
    }

    /// C11 `_Generic(expr, type: val, type: val, ..., default: val)`. Match `expr`'s type
    /// against each branch's type-name and fold the whole expression to the matching
    /// branch's value — no run-time evaluation, as in the C spec. An exact type match is
    /// required (no implicit conversions), so `signed int` and `int` behave as one type
    /// via our `Type` equality. Only the chosen branch is parsed as an expression: the others
    /// leave no string literal in ROM.
    fn generic_selection(&mut self, pos: SourcePos) -> Result<Expr, ParseError> {
        self.expect(&TokKind::LParen, "(")?;
        let want = decayed(&self.expression()?.ty());
        let (mut matched, mut default) = (None, None);
        while self.eat(&TokKind::Comma) {
            let branch = self.peek_pos().clone();
            let is_default = self.eat(&TokKind::Kw(Keyword::Default));
            let matches = !is_default && self.type_name()? == want;
            self.expect(&TokKind::Colon, ":")?;
            let slot = if is_default { &mut default } else { &mut matched };
            if is_default || matches {
                if slot.replace(self.i).is_some() {
                    return Err(error(&branch, "_Generic has two associations for one type"));
                }
            }
            while !matches!(self.peek(), TokKind::Comma | TokKind::RParen | TokKind::Eof) {
                if self.peek() == &TokKind::LParen { self.skip_parentheses()?; } else { self.bump(); }
            }
        }
        self.expect(&TokKind::RParen, ")")?;
        let after = self.i;
        self.i = matched.or(default).ok_or_else(||
            error(&pos, format!("_Generic has no association for type {} and no default", want.name())))?;
        let value = self.assign()?;
        self.i = after;
        Ok(value)
    }

    /// The arguments of a call, from its `(` to behind its `)`.
    fn arguments(&mut self) -> Result<Vec<Expr>, ParseError> {
        self.expect(&TokKind::LParen, "(")?;
        let mut args: Vec<Expr> = Vec::new();
        if self.peek() != &TokKind::RParen {
            loop {
                args.push(self.assign()?);
                if !self.eat(&TokKind::Comma) { break; }
            }
        }
        self.expect(&TokKind::RParen, ")")?;
        Ok(args)
    }

    fn call(&mut self, name: String, pos: SourcePos) -> Result<Expr, ParseError> {
        // Dampf intrinsics at expression level — AstBuilder has a dedicated Expr kind that
        // the dump prints through its default case.
        if name == "__dampf_likely" || name == "__dampf_unlikely" {
            // BranchHint wraps a condition. Keep the operand so MIR lowering can read the
            // condition's value (Java drops the hint in the end, but it still has to lower
            // the condition because the branch result depends on it). The direction
            // (likely vs unlikely) travels on `label` so Lower can tag the Branch with
            // BranchHint::True / False — Java folds the hint into the Branch's `hint` field
            // in `Lower.branch`.
            let operands = self.arguments()?;
            let [condition] = operands.as_slice() else {
                return Err(error(&pos, "DAMPF_LIKELY and DAMPF_UNLIKELY take one argument (a condition)"));
            };
            return Ok(Expr::Unsupported {
                name: "BranchHint", ty: decayed(&condition.ty()), pos,
                side_effects: has_side_effects(condition), const_value: None,
                operands, label: Some(name.trim_start_matches("__dampf_").to_string()),
            });
        }
        let label = match self.lookup(&name) {
            Some(Named::Function(label)) => label.clone(),
            Some(_) => return Err(error(&pos, format!("'{name}' is not a function"))),
            None => return Err(error(&pos, format!("implicit declaration of function '{name}'"))),
        };
        let args = self.arguments()?;
        let Signature { return_type, param_types, .. } = &self.functions[&label];
        let (ty, param_types) = (return_type.clone(), param_types.clone());
        if matches!(ty, Type::Struct { .. }) {
            return Err(error(&pos, "calls to functions that return a struct by value are not supported"));
        }
        if args.len() != param_types.len() {
            return Err(error(&pos, format!("'{name}' takes {} argument(s), not {}", param_types.len(), args.len())));
        }
        if !self.first_call.iter().any(|(l, _)| *l == label) {
            self.first_call.push((label.clone(), pos.clone()));
        }
        // A direct call records the function's name as its callee. The parameter types travel on
        // the Call so the checker can insert implicit Convert nodes on the arguments.
        Ok(Expr::Call {
            callee: Box::new(self.function_name(&label, pos.clone())), args,
            label: Some(label), param_types: Some(param_types), ty, pos,
        })
    }
}

/// An interrupt handler's attribute (with its place) where no function definition follows it.
fn reject_interrupt(interrupt: Option<(Interrupt, SourcePos)>) -> Result<(), ParseError> {
    match interrupt {
        Some((_, pos)) => Err(ParseError { pos, msg: "DAMPF_INTERRUPT belongs in front of a function definition".to_string() }),
        None => Ok(()),
    }
}

/// The same for a budget.
fn reject_budget(budget: Option<(i64, SourcePos)>) -> Result<(), ParseError> {
    budget.map_or(Ok(()), |(_, pos)| Err(misplaced_budget(&pos)))
}

fn misplaced_budget(pos: &SourcePos) -> ParseError {
    error(pos, "DAMPF_BUDGET belongs in front of a function definition")
}

fn misplaced_asm(pos: &SourcePos) -> ParseError {
    error(pos, "DAMPF_ASM belongs on a function's definition after the parameter list")
}

fn error<S: Into<String>>(pos: &SourcePos, msg: S) -> ParseError {
    ParseError { pos: pos.clone(), msg: msg.into() }
}

/// The value of a constant expression, or None if it is none: computed in the types of C, as
/// Java's `fold` does (`~0u >> 4` is 0x0FFFFFFF).
fn const_int(e: &Expr) -> Option<i64> {
    fold(&check_expr(e.clone()).ok()?)
}

/// The bytes of a string literal's characters. The lexer keeps each byte as one `char`.
fn literal_bytes(content: &str) -> Vec<u8> {
    content.chars().map(|c| c as u32 as u8).collect()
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
    fn string_object(&mut self, content: &str, pos: &SourcePos) -> Rc<Variable> {
        let bytes = literal_bytes(content);
        let ty = Type::Array { element: Box::new(Type::Int(I8)), length: bytes.len() as i32 + 1 };
        let n = self.anonymous;
        self.anonymous += 1;
        // `mir_label` strips `_g_` and prepends one `_`: `__str<n>` on the MIR side.
        let label = self.unique_label("_g_", &format!("_str{n}"));
        let var = Rc::new(Variable {
            name: format!("\"{}\"", content.replace('\n', "\\n")), label, ty, kind: Kind::Global,
            pos: pos.clone(), read_only: true, const_value: None,
        });
        // The NUL at the end is a byte no item covers, which is 0.
        let items = bytes.iter().enumerate().map(|(i, b)| InitItem::number(i as i32, 1, *b as i8 as i64)).collect();
        self.defined_globals.insert(var.label.clone(), (self.unit, pos.clone()));
        self.globals.push(var.clone());
        self.initial_values.push((var.clone(), Init { items }));
        var
    }

    /// The type of the field `name` of `base`.
    fn field_type(&self, base: &Type, name: &str, pos: &SourcePos) -> Result<Type, ParseError> {
        let Type::Struct { name: tag } = base else {
            return Err(error(pos, "'.' needs a struct"));
        };
        self.struct_defs.get(tag).and_then(|fields| fields.iter().find(|(n, _)| n == name)).map(|(_, t)| t.clone())
            .ok_or_else(|| error(pos, format!("struct {} has no field '{name}'", shown(tag))))
    }

    /// Pointer arithmetic on a `pointer` needs the size of what it points to.
    fn element_size(&self, pointer: &Type, pos: &SourcePos) -> Result<(), ParseError> {
        match decayed(pointer) {
            Type::Pointer { target, .. } if !self.complete(&target) =>
                Err(error(pos, "arithmetic on a pointer to an incomplete type")),
            _ => Ok(()),
        }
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

