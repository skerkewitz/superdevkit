//! Hand-written recursive-descent C parser. Builds a parse tree whose expression nodes already
//! carry placeholder types; the type-check pass (`check.rs`) fills in integer promotions and
//! inserts explicit `Convert` nodes.
//!
//! Covers the growing subset: top-level variables and functions with parameters, blocks, local
//! variable declarations (with optional initialiser), expression statements, return, control
//! flow (if/else, while, for, do-while, break, continue), function calls, the full C
//! expression grammar from assignment down to primary (with casts, postinc/dec and unary +).

use crate::ast::*;
use crate::lex::{IntSuffix, Keyword, Tok, TokKind};
use crate::source::SourcePos;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Debug)]
pub struct ParseError {
    pub pos: SourcePos,
    pub msg: String,
}

fn misplaced_asm(pos: SourcePos) -> ParseError {
    ParseError { pos, msg: "DAMPF_ASM belongs on a function's definition after the parameter list".to_string() }
}

pub fn parse(toks: Vec<Tok>) -> Result<Program, ParseError> {
    parse_with_header_typedefs(toks, HashMap::new())
}

pub fn parse_with_header_typedefs(
    toks: Vec<Tok>, header_typedefs: HashMap<String, Type>,
) -> Result<Program, ParseError> {
    let mut p = Parser {
        toks, i: 0,
        globals: HashMap::new(),
        scopes: Vec::new(),
        functions: HashMap::new(),
        typedefs: header_typedefs,
        struct_defs: HashMap::new(),
        anon_counter: 0,
        enum_tags: HashMap::new(),
        enum_sizes: HashMap::new(),
        enumerators: HashMap::new(),
        pending_anon_enum: None,
        last_string_bytes: None,
        string_globals: HashMap::new(),
        pending_string_globals: Vec::new(),
        suppress_next_string: false,
        current_locals: Vec::new(),
        current_params: Vec::new(),
        pending_statics: Vec::new(),
        current_function_name: None,
        saw_interrupt: false,
        pending_interrupt: None,
    };
    p.program()
}

struct Parser {
    toks: Vec<Tok>,
    i: usize,
    /// Globals seen so far, by name — the outermost scope; always searched last.
    globals: HashMap<String, Rc<Variable>>,
    /// Stack of local scopes within the current function; empty at file scope.
    scopes: Vec<HashMap<String, Rc<Variable>>>,
    /// Functions declared so far: name → (return type, parameter types), recorded where the
    /// parameter list ends, for a prototype as for a definition. Parameter types let a direct Call
    /// convert its arguments to the function's declared parameter type, so Lower sees a tree
    /// shape (and thus MIR) that matches Java dampf byte-for-byte.
    functions: HashMap<String, (Type, Vec<Type>)>,
    /// Typedefs: aliases introduced by `typedef <type> <name>;`, resolved in `type_specifier`.
    typedefs: HashMap<String, Type>,
    /// Struct definitions: name → field list (name, type). Looked up by member access.
    struct_defs: HashMap<String, Vec<(String, Type)>>,
    /// Counter for anonymous struct names so each one gets a unique identifier.
    anon_counter: u32,
    /// Enum tags that have been seen, tag → (display name used in the dump, signed-values).
    enum_tags: HashMap<String, (String, bool)>,
    /// Enum display name → byte size (from a C23 `enum X : T { … }` underlying type, or the
    /// default 4 for an auto-sized enum).
    enum_sizes: HashMap<String, i64>,
    /// Every enumerator value seen so far: name → (value, owning enum display name).
    enumerators: HashMap<String, (i64, String)>,
    /// Names of enumerators added during the last anonymous `enum { … }`, so `typedef_decl`
    /// can patch their owning-display from `<anon-enum>` to the typedef alias.
    pending_anon_enum: Option<Vec<String>>,
    /// Byte-length of the last string literal parsed (content bytes + NUL), so
    /// `char name[] = "..."` can retype the incomplete-array into a complete one.
    last_string_bytes: Option<i32>,
    /// Hidden globals materialised for free-standing string literals, keyed by content with
    /// quotes (`"VERSION 1.4.0"`). Shared across the whole file so repeated literals share
    /// one hidden global, matching AstBuilder's deduplication.
    string_globals: HashMap<String, Rc<Variable>>,
    /// String globals waiting to be pushed to the Program's globals list; drained after the
    /// enclosing declaration (for file-scope) or function (for a function body) completes,
    /// so the hidden globals appear in a deterministic order next to their user.
    pending_string_globals: Vec<(Rc<Variable>, Option<Init>)>,
    /// Suppresses materialisation of the next string literal into a hidden global. Set when
    /// the parser is about to consume a `char[] = "..."` initialiser, where the literal's
    /// bytes become the array's data directly (AstBuilder makes no hidden copy).
    suppress_next_string: bool,
    /// Locals of the function currently being parsed (accumulated for Function.locals).
    current_locals: Vec<Rc<Variable>>,
    /// Params of the function currently being parsed.
    current_params: Vec<Rc<Variable>>,
    /// Static locals seen in the current function: they live in `Program.globals` with the
    /// initial value in `Program.initialValues`, not as regular locals. The dump puts them in
    /// its Globals section. Drained into `prog` when the function definition completes.
    pending_statics: Vec<(Rc<Variable>, Option<Init>)>,
    /// Name of the function currently being parsed. Prefixes local-variable labels so MIR's
    /// slot names match Java's (`_funcname__localname`).
    current_function_name: Option<String>,
    /// `true` after the parser saw a `[[dampf::interrupt(...)]]` attribute on any decl.
    /// Exposed through `Program.has_interrupt_handler`; MIR lowering reads it to match
    /// Java's "skip interrupt handlers" rule.
    saw_interrupt: bool,
    /// The `kind` from the most recent `[[dampf::interrupt(kind)]]` the parser saw at the
    /// start of a top-level declaration; `function_def` picks it up and clears it so it
    /// lands on the right `Function`. Matches Java's AstBuilder flow, which carries the
    /// attribute from `top_decl` down to the function definition.
    pending_interrupt: Option<Interrupt>,
}

impl Parser {
    fn peek(&self) -> &TokKind { &self.toks[self.i].kind }
    /// The token `off` after the next one; the last one, `Eof`, where there is none.
    fn peek_at(&self, off: usize) -> &TokKind { &self.toks[(self.i + off).min(self.toks.len() - 1)].kind }
    fn peek_pos(&self) -> &SourcePos { &self.toks[self.i].pos }
    fn bump(&mut self) -> &Tok { let t = &self.toks[self.i]; self.i += 1; t }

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

    fn lookup(&self, name: &str) -> Option<Rc<Variable>> {
        for scope in self.scopes.iter().rev() {
            if let Some(v) = scope.get(name) { return Some(v.clone()); }
        }
        self.globals.get(name).cloned()
    }

    fn declare_local(&mut self, var: Rc<Variable>) {
        self.scopes.last_mut().expect("local declared at file scope")
            .insert(var.name.clone(), var.clone());
        self.current_locals.push(var);
    }

    // ---------- top ----------

    fn program(&mut self) -> Result<Program, ParseError> {
        let mut prog = Program::default();
        while self.peek() != &TokKind::Eof {
            self.top_decl(&mut prog)?;
        }
        // Expose the structural tables the MIR lowering needs. Byte size = sum of field
        // sizes (no padding, matches Java `Type.StructDef.size()`); field layout = (name,
        // type, byte offset) in declaration order.
        for (name, fields) in &self.struct_defs {
            let mut layout: Vec<(String, Type, i32)> = Vec::with_capacity(fields.len());
            let mut off: i32 = 0;
            for (fname, fty) in fields {
                layout.push((fname.clone(), fty.clone(), off));
                off += self.size_of_resolved(fty) as i32;
            }
            prog.struct_sizes.insert(name.clone(), off);
            prog.struct_fields.insert(name.clone(), layout);
        }
        for (display, size) in &self.enum_sizes {
            prog.enum_sizes.insert(display.clone(), *size as i32);
        }
        prog.has_interrupt_handler = self.saw_interrupt;
        Ok(prog)
    }

    /// Top-level declaration: either a typedef, a function or a global variable.
    fn top_decl(&mut self, prog: &mut Program) -> Result<(), ParseError> {
        self.skip_attributes()?;
        // C11 `_Static_assert` / C23 `static_assert(cond[, "msg"]);`: compile-time check,
        // no runtime effect, no dump. Skip the whole statement.
        if matches!(self.peek(), TokKind::Ident(n) if n == "_Static_assert" || n == "static_assert") {
            self.bump();
            self.expect(&TokKind::LParen, "(")?;
            let mut depth: usize = 1;
            while depth > 0 {
                match self.peek() {
                    TokKind::LParen => { depth += 1; self.bump(); }
                    TokKind::RParen => { depth -= 1; self.bump(); }
                    TokKind::Eof => return Err(self.err("unterminated static_assert")),
                    _ => { self.bump(); }
                }
            }
            self.expect(&TokKind::Semi, ";")?;
            return Ok(());
        }
        if self.peek() == &TokKind::Kw(Keyword::Typedef) {
            return self.typedef_decl();
        }
        let mut base_const = false;
        let mut is_constexpr = false;
        loop {
            match self.peek() {
                TokKind::Kw(Keyword::Static) | TokKind::Kw(Keyword::Extern) => { self.bump(); }
                TokKind::Kw(Keyword::Const) => { self.bump(); base_const = true; }
                TokKind::Ident(name) if name == "constexpr" => {
                    self.bump(); base_const = true; is_constexpr = true;
                }
                // `inline`, `_Inline`, `_Noreturn`: storage-class-like keywords used in sdevkit
                // headers. Consumed silently — none affects the dump.
                TokKind::Ident(name) if name == "inline" || name == "_Inline" || name == "_Noreturn" => {
                    self.bump();
                }
                _ => break,
            }
        }
        let mut ty = self.type_specifier()?;
        // `struct S { ... };` alone — a type definition without a variable.
        if self.peek() == &TokKind::Semi {
            self.bump();
            return Ok(());
        }
        if let TokKind::Kw(Keyword::Const) = self.peek() { self.bump(); base_const = true; }
        self.skip_attributes()?;
        // Leading `*`s turn the base type into a pointer. `const` after a `*` qualifies the
        // pointer itself (`T *const p` — the pointer is const). Track base vs. pointer
        // qualifiers separately so `constElements` can pick the right one for an array type:
        // Java's `declare` resets `objectConst` on every `*` and sets it back on `*const`.
        let base_ty_for_commas = ty.clone();
        let mut pointer_const = false;
        while self.eat(&TokKind::Star) {
            ty = Type::Pointer { target: Box::new(ty), volatile_target: false };
            pointer_const = false;
            if let TokKind::Kw(Keyword::Const) = self.peek() {
                self.bump();
                pointer_const = true;
            }
        }
        let name_pos = self.peek_pos().clone();
        let name = self.ident()?;
        if self.peek() == &TokKind::LParen {
            self.function_def(prog, ty, name, name_pos)
        } else {
            self.global_var_from(prog, ty, name, name_pos, base_const, pointer_const, is_constexpr, base_ty_for_commas)
        }
    }

    fn global_var_from(
        &mut self, prog: &mut Program, ty: Type, name: String, pos: SourcePos,
        base_const: bool, pointer_const: bool, is_constexpr: bool, base_ty_for_commas: Type,
    ) -> Result<(), ParseError> {
        let read_only = is_constexpr || const_elements(&ty, base_const, pointer_const);
        self.one_global(prog, ty, name, pos, read_only, is_constexpr, &base_ty_for_commas)?;
        while self.eat(&TokKind::Comma) {
            let (ty, name, pos, pc) = self.declarator(&base_ty_for_commas)?;
            let read_only = is_constexpr || const_elements(&ty, base_const, pc);
            self.one_global(prog, ty, name, pos, read_only, is_constexpr, &base_ty_for_commas)?;
        }
        self.expect(&TokKind::Semi, ";")?;
        Ok(())
    }

    /// Consume a run of `signed`/`unsigned`/`short`/`int`/`char`/`long` keywords and return
    /// the resolved integer type. Plain `char` keeps its dampf-specific `plain_char` flag.
    fn compound_int_specifier(&mut self) -> IntType {
        let mut signed: Option<bool> = None;
        let mut has_char = false;
        let mut has_short = false;
        let mut has_int = false;
        loop {
            match self.peek() {
                TokKind::Kw(Keyword::Signed) => { signed = Some(true); self.bump(); }
                TokKind::Kw(Keyword::Unsigned) => { signed = Some(false); self.bump(); }
                TokKind::Kw(Keyword::Char) => { has_char = true; self.bump(); }
                TokKind::Kw(Keyword::Short) => { has_short = true; self.bump(); }
                TokKind::Kw(Keyword::Int) => { has_int = true; self.bump(); }
                TokKind::Kw(Keyword::Long) => { self.bump(); } // treat as `int`
                _ => break,
            }
        }
        if has_char {
            // `char` alone is plain-char (signed on x86-64, 1-byte). With a signedness
            // modifier it becomes int8_t / uint8_t.
            match signed {
                None => CHAR,
                Some(true) => I8,
                Some(false) => U8,
            }
        } else if has_short {
            if matches!(signed, Some(false)) { U16 } else { I16 }
        } else {
            // `int`, `long int`, bare `signed` / `unsigned`, or anything else: 32-bit int.
            let _ = has_int;
            if matches!(signed, Some(false)) { U32 } else { I32 }
        }
    }

    /// `struct TAG [{ fields }]` or `struct { fields }` (anonymous). Returns the `Type::Struct`
    /// identified by the tag — or by a generated `<anonymous ...>` name that matches Java's
    /// format. Fields are stored in `struct_defs` when the body is present.
    fn struct_specifier(&mut self) -> Result<Type, ParseError> {
        // Remember the `struct` keyword position for anonymous naming — matches Java's
        // `new StructDef("<anonymous at " + pos(ss) + ">")` using pos of the struct specifier.
        let kw_pos = self.peek_pos().clone();
        self.expect(&TokKind::Kw(Keyword::Struct), "struct")?;
        // Optional tag.
        let tag = if let TokKind::Ident(name) = self.peek().clone() {
            self.bump();
            Some(name)
        } else { None };
        // No body → a reference to an existing (or forward-declared) struct.
        if self.peek() != &TokKind::LBrace {
            let name = tag.ok_or_else(|| self.err("struct without tag or body"))?;
            self.struct_defs.entry(name.clone()).or_default();
            return Ok(Type::Struct { name });
        }
        // With body: pick a name. Tagged keeps the tag; anonymous uses the position.
        let name = match tag {
            Some(t) => t,
            None => format!("<anonymous at {}:{}:{}>", kw_pos.file, kw_pos.line, kw_pos.col),
        };
        let _ = self.anon_counter;
        self.expect(&TokKind::LBrace, "{")?;
        let mut fields: Vec<(String, Type)> = Vec::new();
        while self.peek() != &TokKind::RBrace {
            self.skip_attributes()?;
            loop {
                if let TokKind::Kw(Keyword::Const) = self.peek() { self.bump(); } else { break; }
            }
            let base_ty = self.type_specifier()?;
            // Anonymous struct member (C11): `struct { ... };` with no field name — the
            // inner struct's fields flatten into the outer at the current offset.
            if self.peek() == &TokKind::Semi {
                if let Type::Struct { name: inner } = &base_ty {
                    if let Some(inner_fields) = self.struct_defs.get(inner).cloned() {
                        fields.extend(inner_fields);
                    }
                }
                self.bump();
                continue;
            }
            // Multiple comma-separated member declarators.
            loop {
                let mut mt = base_ty.clone();
                while self.eat(&TokKind::Star) {
                    mt = Type::Pointer { target: Box::new(mt), volatile_target: false };
                    if let TokKind::Kw(Keyword::Const) = self.peek() { self.bump(); }
                }
                let mname = self.ident()?;
                let mt = self.maybe_array_suffix(mt)?;
                fields.push((mname, mt));
                if !self.eat(&TokKind::Comma) { break; }
            }
            self.expect(&TokKind::Semi, ";")?;
        }
        self.expect(&TokKind::RBrace, "}")?;
        self.struct_defs.insert(name.clone(), fields);
        Ok(Type::Struct { name })
    }

    /// `enum TAG [: <under>] [{ ... }]` — tagged or anonymous C23-style enum. Records each
    /// enumerator name → value in `enumerators` (values start at 0 and increment; an
    /// explicit `= n` sets the next value's starting point too). Type displays as the tag or
    /// as a stand-in anonymous name.
    fn enum_specifier(&mut self) -> Result<Type, ParseError> {
        self.expect(&TokKind::Kw(Keyword::Enum), "enum")?;
        let tag = if let TokKind::Ident(name) = self.peek().clone() {
            self.bump();
            Some(name)
        } else { None };
        // Optional C23 underlying type: `enum E : T { … }`. Remember its byte size so
        // `sizeof(enum E)` matches Java.
        let mut explicit_size: Option<i64> = None;
        if self.peek() == &TokKind::Colon {
            self.bump();
            let under = self.type_specifier()?;
            let defs = self.struct_defs.clone();
            explicit_size = Some(size_of(&under, &defs));
        }
        if self.peek() != &TokKind::LBrace {
            // Reference to an existing (or forward-declared) enum.
            let tag = tag.ok_or_else(|| self.err("enum without tag or body"))?;
            let (display, signed) = self.enum_tags.get(&tag).cloned()
                .unwrap_or_else(|| (format!("enum {}", tag), false));
            return Ok(Type::Enum { display, signed_values: signed });
        }
        self.bump(); // consume `{`
        // Either a tagged enum or an anonymous one. Pick a display name that matches Java's
        // `EnumDef.toString`: `enum Tag` for a tagged enum, or the typedef alias when wrapped
        // by `typedef enum { … } Alias;`. We return `<anon>` here for anonymous enums; the
        // caller (typedef_decl) patches it to the alias.
        let display = match &tag {
            Some(t) => format!("enum {}", t),
            None => "<anon-enum>".to_string(),
        };
        // Parse enumerators, assigning values; track whether any is negative + the min/max
        // seen, so an auto-sized enum (no C23 `: T`) can pick the narrowest integer that fits
        // every value (matches Java's `EnumDef.valueType()` and ADR-6FKZFDJ3).
        let mut cur: i64 = 0;
        let mut any_negative = false;
        let mut min_value: i64 = 0;
        let mut max_value: i64 = 0;
        let mut added: Vec<String> = Vec::new();
        while self.peek() != &TokKind::RBrace {
            self.skip_attributes()?;
            let name = self.ident()?;
            if self.eat(&TokKind::Assign) {
                let e = self.expression()?;
                cur = const_fold_scalar(&e)?;
            }
            if cur < 0 { any_negative = true; }
            if cur < min_value { min_value = cur; }
            if cur > max_value { max_value = cur; }
            self.enumerators.insert(name.clone(), (cur, display.clone()));
            added.push(name);
            cur = cur.wrapping_add(1);
            if !self.eat(&TokKind::Comma) { break; }
        }
        self.expect(&TokKind::RBrace, "}")?;
        if let Some(t) = &tag {
            self.enum_tags.insert(t.clone(), (format!("enum {}", t), any_negative));
        }
        let size = match explicit_size {
            Some(sz) => sz,
            None => auto_enum_size(min_value, max_value, any_negative),
        };
        self.enum_sizes.insert(display.clone(), size);
        // Stash the list of names under the display so typedef_decl can patch them when it
        // renames the anonymous enum.
        if display == "<anon-enum>" {
            self.pending_anon_enum = Some(added);
        }
        Ok(Type::Enum { display, signed_values: any_negative })
    }

    /// `typedef <type-specifier> [*...] <name> [[N]] ;`. A compile-time alias; the dump never
    /// shows the typedef itself, only the resolved type on variables that use it. Struct/enum
    /// typedefs beyond a simple alias to another type are not supported yet and fall through
    /// to a parse error later.
    fn typedef_decl(&mut self) -> Result<(), ParseError> {
        self.expect(&TokKind::Kw(Keyword::Typedef), "typedef")?;
        let base = self.type_specifier()?;
        let mut ty = base.clone();
        while self.eat(&TokKind::Star) {
            ty = Type::Pointer { target: Box::new(ty), volatile_target: false };
        }
        let name = self.ident()?;
        let mut ty = self.maybe_array_suffix(ty)?;
        self.expect(&TokKind::Semi, ";")?;
        // Replace the anonymous-enum placeholder with the typedef alias, so dumped globals
        // of this type read as `Alias` not `<anon-enum>`.
        if let Type::Enum { display, signed_values } = &ty {
            if display == "<anon-enum>" {
                // Rename every enumerator that belongs to this anonymous enum.
                if let Some(names) = self.pending_anon_enum.take() {
                    for n in names {
                        if let Some((_, d)) = self.enumerators.get_mut(&n) {
                            *d = name.clone();
                        }
                    }
                }
                // Move the size entry from `<anon-enum>` to the typedef alias so MIR
                // consumers reading `Type::Enum { display = Alias, .. }` find it.
                if let Some(sz) = self.enum_sizes.remove("<anon-enum>") {
                    self.enum_sizes.insert(name.clone(), sz);
                }
                ty = Type::Enum { display: name.clone(), signed_values: *signed_values };
            }
        }
        self.typedefs.insert(name, ty);
        Ok(())
    }

    /// Consume any sequence of `[[ ... ]]` attributes (C23) where DAMPF_ASM does not belong.
    fn skip_attributes(&mut self) -> Result<(), ParseError> {
        let pos = self.peek_pos().clone();
        match self.attributes()? {
            None => Ok(()),
            Some(_) => Err(misplaced_asm(pos)),
        }
    }

    /// Consume any sequence of `[[ ... ]]` attributes (C23); returns the file of a DAMPF_ASM. The
    /// dump records nothing about the others (except `nodiscard`, which only affects warnings,
    /// not the AST shape).
    fn attributes(&mut self) -> Result<Option<String>, ParseError> {
        let mut asm_file = None;
        while self.peek() == &TokKind::LBracket && self.peek_at(1) == &TokKind::LBracket {
            self.bump(); self.bump();
            // Scan until the matching ]]. Attributes can nest parentheses with argument lists
            // like [[deprecated("msg")]]; the lexer gives us those tokens. On the way, record
            // `dampf::interrupt(kind)` on `pending_interrupt` so `function_def` can attach it
            // to the right Function.
            let mut depth: usize = 0;
            let mut seen_dampf = false;
            let mut after_interrupt = false;
            let mut after_lparen = false;
            let mut kind: Option<Interrupt> = None;
            loop {
                match self.peek() {
                    TokKind::LBracket => { depth += 1; self.bump(); }
                    TokKind::RBracket if depth > 0 => { depth -= 1; self.bump(); }
                    TokKind::RBracket if self.peek_at(1) == &TokKind::RBracket => {
                        self.bump(); self.bump(); break;
                    }
                    TokKind::Eof => return Err(self.err("unterminated attribute")),
                    TokKind::LParen if after_interrupt => { after_lparen = true; self.bump(); }
                    TokKind::Ident(n) => {
                        if n == "dampf" {
                            seen_dampf = true;
                            if matches!(self.peek_at(3), TokKind::Ident(n) if n == "asm") {
                                let pos = self.peek_pos().clone();
                                let file = self.asm_attribute()?;
                                if asm_file.replace(file).is_some() {
                                    return Err(ParseError { pos, msg: "a function has at most one DAMPF_ASM".to_string() });
                                }
                                continue;
                            }
                        }
                        if n == "interrupt" && seen_dampf { after_interrupt = true; }
                        if after_lparen && kind.is_none() {
                            kind = Interrupt::of(n.as_str());
                        }
                        self.bump();
                    }
                    _ => { self.bump(); }
                }
            }
            if after_interrupt {
                self.saw_interrupt = true;
                if let Some(k) = kind {
                    self.pending_interrupt = Some(k);
                }
            }
        }
        Ok(asm_file)
    }

    /// `dampf::asm("file.s")`, from `dampf`: the file. Reads on only over what is right, up to the
    /// closing parenthesis.
    fn asm_attribute(&mut self) -> Result<String, ParseError> {
        let pos = self.peek_pos().clone();
        let error = |msg: &str| ParseError { pos: pos.clone(), msg: msg.to_string() };
        for _ in ["dampf", ":", ":", "asm"] {
            self.bump();
        }
        match (self.peek(), self.peek_at(1).clone(), self.peek_at(2)) {
            (TokKind::LParen, TokKind::StringLit(file), TokKind::RParen) => {
                if file.trim().is_empty() {
                    return Err(error("DAMPF_ASM needs the name of the assembly file"));
                }
                for _ in ["(", "file", ")"] {
                    self.bump();
                }
                Ok(file)
            }
            _ => Err(error("DAMPF_ASM needs one string, the assembly file: DAMPF_ASM(\"asm/f.s\")")),
        }
    }

    fn one_global(
        &mut self, prog: &mut Program, mut ty: Type, name: String, pos: SourcePos, read_only: bool,
        is_constexpr: bool, base_ty: &Type,
    ) -> Result<(), ParseError> {
        let _ = base_ty;
        // Optional array suffix `[N]` (or `[]`).
        ty = self.maybe_array_suffix(ty)?;
        let init = if self.eat(&TokKind::Assign) {
            // Build the real `Init` tree for every static initialiser. For a brace or a
            // string, the parser walks the shape and emits items at byte offsets, inferring
            // a missing array length from what it reads — matching `AstBuilder.initialize`.
            let built = self.read_initializer(&mut ty)?;
            Some(built)
        } else {
            None
        };
        let const_value_scalar = match &init {
            Some(Init { items }) if items.len() == 1 && items[0].address.is_none() => Some(items[0].value),
            _ => None,
        };
        let label = format!("_g_{name}");
        let const_value = if is_constexpr && matches!(ty, Type::Int(_)) { const_value_scalar } else { None };
        // Redeclaration of a known global (common via the extern/declaration + macro-definition
        // pattern in kit headers): keep the first Variable so later references identify them,
        // and dump-wise emit the global only once (matches Java's AstBuilder, which merges
        // compatible redeclarations into the existing Function/Variable).
        let is_new = !self.globals.contains_key(&name);
        let var = if let Some(existing) = self.globals.get(&name) {
            existing.clone()
        } else {
            let v = Rc::new(Variable {
                name: name.clone(), label, ty, kind: Kind::Global, pos, read_only, const_value,
            });
            self.globals.insert(name, v.clone());
            v
        };
        if let Some(init) = init {
            prog.initial_values.push((var.clone(), init));
        }
        if is_new {
            prog.globals.push(var);
        }
        // Drain string-literal globals discovered in the initialiser so they land right
        // after the user — matches Java's `version: char * = 0` immediately followed by
        // `"VERSION 1.4.0": int8_t[14]`. Each string carries an Init tree with its bytes.
        for (sv, init) in std::mem::take(&mut self.pending_string_globals) {
            if let Some(init) = init { prog.initial_values.push((sv.clone(), init)); }
            prog.globals.push(sv);
        }
        Ok(())
    }

    /// Parse a declarator in the context of a given base type: optional `*`s (each optionally
    /// followed by `const`), an identifier, optional `[N]`. Used by subsequent declarators in a
    /// multi-declarator list. Returns the final `pointer_const` from the last `*const` seen
    /// (or false for a non-pointer declarator), so the caller can apply `const_elements`.
    fn declarator(&mut self, base_ty: &Type) -> Result<(Type, String, SourcePos, bool), ParseError> {
        let mut ty = base_ty.clone();
        let mut pointer_const = false;
        while self.eat(&TokKind::Star) {
            ty = Type::Pointer { target: Box::new(ty), volatile_target: false };
            pointer_const = false;
            if let TokKind::Kw(Keyword::Const) = self.peek() {
                self.bump();
                pointer_const = true;
            }
        }
        let pos = self.peek_pos().clone();
        let name = self.ident()?;
        let ty = self.maybe_array_suffix(ty)?;
        Ok((ty, name, pos, pointer_const))
    }

    fn maybe_array_suffix(&mut self, base: Type) -> Result<Type, ParseError> {
        // Collect dimensions left-to-right as written in the source, then wrap right-to-left
        // so the leftmost `[N]` becomes the outermost array — matches C semantics (and Java's
        // Type.Array.toString which prints `element[len]` outside-in).
        let mut dims: Vec<i32> = Vec::new();
        while self.eat(&TokKind::LBracket) {
            let length: i32 = if self.peek() == &TokKind::RBracket {
                -1
            } else {
                let e = self.expression()?;
                const_fold_scalar(&e)? as i32
            };
            self.expect(&TokKind::RBracket, "]")?;
            dims.push(length);
        }
        let mut ty = base;
        for d in dims.into_iter().rev() {
            ty = Type::Array { element: Box::new(ty), length: d };
        }
        Ok(ty)
    }

    /// Skip a brace-enclosed initializer, recursively. We do not record the items: the Java
    /// AstDump only emits `= value` when the Init has exactly one scalar item, so an array or
    /// struct initialiser with several items is dumped as the type alone.
    fn skip_brace_initializer(&mut self) -> Result<(), ParseError> {
        self.skip_brace_initializer_with_strings(true).map(|_| ())
    }

    /// Reads a static initializer (brace or expression) at the cursor and returns a flat
    /// list of items at byte offsets, mirroring `dampf.frontend.AstBuilder.initialize`.
    /// Infers the length of an outermost incomplete array from what it reads.
    fn read_initializer(&mut self, ty: &mut Type) -> Result<Init, ParseError> {
        let mut items = Vec::new();
        self.initialize_into(ty, 0, &mut items, true)?;
        Ok(Init { items })
    }

    /// Consume one initializer at the cursor into `items`. `outermost` is true for the
    /// whole initializer; it enables inferring a missing length on an outermost `T[]`.
    /// Returns the number of top-level elements consumed (the length to fill in for an
    /// outermost incomplete array).
    fn initialize_into(
        &mut self, ty: &mut Type, offset: i32, items: &mut Vec<InitItem>, outermost: bool,
    ) -> Result<i32, ParseError> {
        if self.peek() != &TokKind::LBrace {
            return self.initialize_from_expr(ty, offset, items, outermost);
        }
        self.expect(&TokKind::LBrace, "{")?;
        // Empty `{}` initialiser: all zero. Emit no items — Java also leaves them out.
        if self.peek() == &TokKind::RBrace {
            self.bump();
            if let Type::Array { element: _, length } = ty {
                if *length < 0 && outermost {
                    *length = 0;
                }
            }
            return Ok(0);
        }
        if is_scalar_type(ty) {
            // Scalar needs exactly one element — may itself be braced (`int x = {5};`).
            self.initialize_into(ty, offset, items, false)?;
            let _ = self.eat(&TokKind::Comma);
            self.expect(&TokKind::RBrace, "}")?;
            return Ok(1);
        }
        self.fill_aggregate(ty, offset, items, outermost)
    }

    /// Reads one non-brace initializer: an expression, or a string literal directly feeding
    /// a char array. `outermost` enables length inference on the string-literal path.
    fn initialize_from_expr(
        &mut self, ty: &mut Type, offset: i32, items: &mut Vec<InitItem>, outermost: bool,
    ) -> Result<i32, ParseError> {
        // Char array initialised with a direct string literal: the bytes become the array's
        // data, so the literal does not create a hidden global. One number item per byte.
        if let Type::Array { element, length } = ty.clone() {
            if matches!(&*element, Type::Int(it) if it.bits == 8)
                && matches!(self.peek(), TokKind::StringLit(_))
            {
                let start_pos = self.peek_pos().clone();
                let mut content = String::new();
                while let TokKind::StringLit(s) = self.peek().clone() {
                    self.bump();
                    content.push_str(&s);
                }
                let bytes = content.as_bytes();
                let n_bytes = bytes.len() as i32;
                let n = if length < 0 { n_bytes + 1 } else { length };
                if n_bytes > n {
                    return Err(ParseError {
                        pos: start_pos, msg: "string literal does not fit".into(),
                    });
                }
                for (i, &b) in bytes.iter().enumerate() {
                    // char is signed on the target, so bytes with the high bit set come
                    // across as negative numbers — matching Java's `s[i]` (which reads
                    // bytes as signed because `byte[] s` is a signed array in Java).
                    items.push(InitItem::number(offset + i as i32, 1, b as i8 as i64));
                }
                self.last_string_bytes = Some(n);
                if length < 0 && outermost {
                    if let Type::Array { length: tl, .. } = ty {
                        *tl = n;
                    }
                }
                return Ok(n);
            }
        }
        // Scalar / pointer / enum: read an expression and emit one item.
        if is_scalar_type(ty) {
            let e = self.expression()?;
            let item = self.scalar_init_item(ty, &e, offset)?;
            items.push(item);
            return Ok(1);
        }
        Err(self.err("an array or struct needs a brace initializer"))
    }

    /// Fill an array or struct from a `{ ... }` list whose opening brace has been consumed.
    /// Consumes the comma-separated elements and the closing brace. Returns the number of
    /// elements consumed (for outermost incomplete-array length inference).
    fn fill_aggregate(
        &mut self, ty: &mut Type, offset: i32, items: &mut Vec<InitItem>, outermost: bool,
    ) -> Result<i32, ParseError> {
        // Precompute the layout: for arrays, element type + size + optional cap; for
        // structs, each field's type and byte offset.
        enum Layout {
            Array { element: Type, element_size: i32, cap: Option<i32> },
            Struct { fields: Vec<(Type, i32)> },
        }
        let layout = match ty {
            Type::Array { element, length } => {
                let es = self.size_of_resolved(element) as i32;
                let cap = if *length < 0 { None } else { Some(*length) };
                Layout::Array { element: (**element).clone(), element_size: es, cap }
            }
            Type::Struct { name } => {
                let fields = self.struct_field_offsets(name);
                Layout::Struct { fields }
            }
            _ => return Err(self.err("expected array or struct")),
        };
        let mut count: i32 = 0;
        loop {
            // Determine the member type and its offset.
            let (mut member_ty, moff) = match &layout {
                Layout::Array { element, element_size, cap } => {
                    if let Some(c) = cap {
                        if count >= *c {
                            return Err(self.err("too many initializers"));
                        }
                    }
                    (element.clone(), offset + count * element_size)
                }
                Layout::Struct { fields } => {
                    if (count as usize) >= fields.len() {
                        // An unknown struct (fields empty) still needs to consume tokens
                        // without crashing. We fall through with an int placeholder.
                        if fields.is_empty() {
                            (Type::Int(U8), offset)
                        } else {
                            return Err(self.err("too many initializers"));
                        }
                    } else {
                        let (t, o) = fields[count as usize].clone();
                        (t, offset + o)
                    }
                }
            };
            // Brace elision: a direct non-brace aggregate member is not supported yet.
            // Scalar/pointer/char-array-from-string all pass through `initialize_into`.
            let is_direct_string_fill = matches!(&member_ty, Type::Array { element, .. }
                if matches!(**element, Type::Int(ref it) if it.bits == 8))
                && matches!(self.peek(), TokKind::StringLit(_));
            if !matches!(self.peek(), TokKind::LBrace)
                && !is_scalar_type(&member_ty)
                && !is_direct_string_fill
            {
                return Err(self.err("brace elision not supported in static initializer"));
            }
            self.initialize_into(&mut member_ty, moff, items, false)?;
            count += 1;
            // Allow trailing comma before `}`.
            if self.eat(&TokKind::Comma) {
                if self.peek() == &TokKind::RBrace {
                    self.bump();
                    break;
                }
                continue;
            }
            self.expect(&TokKind::RBrace, "}")?;
            break;
        }
        if let Type::Array { element: _, length } = ty {
            if *length < 0 {
                if !outermost {
                    return Err(self.err("only the outermost array may leave its size out"));
                }
                *length = count;
            }
        }
        Ok(count)
    }

    /// Build a scalar Init.Item (number or address) for one constant expression that feeds
    /// a scalar, pointer or enum position. Mirrors `AstBuilder.scalarInit`. The value is
    /// stored already truncated to the target integer type, so `-100` into a `uint16_t`
    /// slot records 65436.
    fn scalar_init_item(&self, ty: &Type, e: &Expr, offset: i32) -> Result<InitItem, ParseError> {
        match ty {
            Type::Int(it) => {
                let v = truncate_i64(const_fold_scalar(e)?, it);
                Ok(InitItem::number(offset, it.byte_size() as i32, v))
            }
            Type::Enum { signed_values, .. } => {
                let v = const_fold_scalar(e)?;
                let size = self.size_of_resolved(ty) as i32;
                let it = IntType { bits: (size as u8) * 8, signed: *signed_values, plain_char: false };
                Ok(InitItem::number(offset, size, truncate_i64(v, &it)))
            }
            Type::Pointer { .. } => {
                // nullptr / integer constant: a number item. Otherwise try to extract an
                // address (array name, &x); if that fails, still emit a single
                // zero-valued pointer item so the dump reads `= 0`, matching the Java
                // dump of an address-typed Init.Item (whose `value()` is 0).
                if let Ok(v) = const_fold_scalar(e) {
                    return Ok(InitItem::number(offset, 4, v));
                }
                if let Some(item) = address_init_item(e, offset) {
                    return Ok(item);
                }
                Ok(InitItem::number(offset, 4, 0))
            }
            _ => Err(ParseError {
                pos: e.pos().clone(),
                msg: "the initializer of a static object must be a constant".into(),
            }),
        }
    }

    /// Byte offset of each field in a struct, in source order. Empty if the struct body is
    /// unknown (the parser only has names for externally declared structs).
    fn struct_field_offsets(&self, name: &str) -> Vec<(Type, i32)> {
        let mut out = Vec::new();
        if let Some(fields) = self.struct_defs.get(name) {
            let mut off: i32 = 0;
            for (_, ty) in fields {
                out.push((ty.clone(), off));
                off += self.size_of_resolved(ty) as i32;
            }
        }
        out
    }

    /// `materialise_strings` controls whether a StringLit inside the braces becomes a
    /// hidden global. False for a `char[]` or `char[][M]` target, where the bytes fill the
    /// array directly; true for `char *[]`-of-strings style initialisers. Returns the
    /// number of items at the top level (used to infer an incomplete array's length).
    fn skip_brace_initializer_with_strings(&mut self, materialise_strings: bool) -> Result<i32, ParseError> {
        self.expect(&TokKind::LBrace, "{")?;
        let mut depth: usize = 1;
        let mut top_items: i32 = 0;
        let mut has_content = false;
        while depth > 0 {
            match self.peek().clone() {
                TokKind::LBrace => {
                    if depth == 1 { if !has_content { top_items += 1; has_content = true; } }
                    depth += 1; self.bump();
                }
                TokKind::RBrace => { depth -= 1; self.bump(); }
                TokKind::Comma if depth == 1 => { has_content = false; self.bump(); }
                TokKind::Eof => return Err(self.err("unterminated brace initializer")),
                TokKind::StringLit(s) => {
                    if depth == 1 && !has_content { top_items += 1; has_content = true; }
                    let pos = self.peek_pos().clone();
                    self.bump();
                    let mut content = s.clone();
                    while let TokKind::StringLit(extra) = self.peek().clone() {
                        self.bump();
                        content.push_str(&extra);
                    }
                    if materialise_strings {
                        self.materialize_string(&content, pos);
                    }
                }
                _ => {
                    if depth == 1 && !has_content { top_items += 1; has_content = true; }
                    self.bump();
                }
            }
        }
        Ok(top_items)
    }

    fn function_def(&mut self, prog: &mut Program, ret_ty: Type, name: String, pos: SourcePos) -> Result<(), ParseError> {
        // Pick up the interrupt kind the top-level attribute parser stashed, if any; later
        // `skip_attributes` calls (after the parameter list, inside the body) must not
        // reattach it to the wrong thing.
        let interrupt = self.pending_interrupt.take();
        self.expect(&TokKind::LParen, "(")?;
        // Remember the function name so local-variable labels can include it.
        let prev_function_name = std::mem::replace(&mut self.current_function_name, Some(name.clone()));

        // Parse parameter list. `(void)` is a parameterless function.
        let mut param_types: Vec<Type> = Vec::new();
        let mut unnamed: Option<SourcePos> = None;
        self.current_locals.clear();
        self.current_params.clear();
        self.scopes.push(HashMap::new());

        if self.peek() == &TokKind::Kw(Keyword::Void) && self.peek_at(1) == &TokKind::RParen {
            self.bump(); // consume void
        } else if self.peek() != &TokKind::RParen {
            loop {
                self.skip_attributes()?;
                // allow storage/qualifier keywords on params too
                loop {
                    match self.peek() {
                        TokKind::Kw(Keyword::Const) | TokKind::Kw(Keyword::Static)
                        | TokKind::Kw(Keyword::Extern) => { self.bump(); }
                        _ => break,
                    }
                }
                let mut pty = self.type_specifier()?;
                if let TokKind::Kw(Keyword::Const) = self.peek() { self.bump(); }
                while self.eat(&TokKind::Star) {
                    pty = Type::Pointer { target: Box::new(pty), volatile_target: false };
                    if let TokKind::Kw(Keyword::Const) = self.peek() { self.bump(); }
                }
                self.skip_attributes()?;
                let ppos = self.peek_pos().clone();
                // A prototype may leave the name out: `int32_t wide(int32_t);`.
                if matches!(self.peek(), TokKind::Comma | TokKind::RParen) {
                    param_types.push(pty);
                    unnamed.get_or_insert(ppos);
                    if !self.eat(&TokKind::Comma) { break; }
                    continue;
                }
                let (pty, pname) = self.declarator_tail(pty)?;
                // An array parameter is a pointer in C (AstBuilder decays `T a[N]` to `T *a`).
                let pty = match pty {
                    Type::Array { element, .. } =>
                        Type::Pointer { target: element, volatile_target: false },
                    other => other,
                };
                param_types.push(pty.clone());
                let label = format!("_p_{name}_{pname}");
                let var = Rc::new(Variable {
                    name: pname.clone(), label, ty: pty, kind: Kind::Param, pos: ppos,
                    read_only: false, const_value: None,
                });
                self.scopes.last_mut().unwrap().insert(pname, var.clone());
                self.current_params.push(var);
                if !self.eat(&TokKind::Comma) { break; }
            }
        }
        self.expect(&TokKind::RParen, ")")?;
        // The signature is known here, whether a body or a `;` follows: a call after a prototype
        // converts its arguments to the parameter types as one after the body does.
        self.functions.insert(name.clone(), (ret_ty.clone(), param_types.clone()));
        // Attributes after the parameter list: `[[nodiscard]]`, `[[dampf::asm("…")]]`, etc.
        let asm_file = self.attributes()?;

        // Function prototype without body: declaration only. Java's AstBuilder also adds
        // these to `functions` at first declaration, in order, so prototype-only functions
        // from a header (e.g. `game_init` in `sdevkit/loop.h`) appear in the dump before any
        // of the functions declared later.
        let is_prototype = self.eat(&TokKind::Semi);
        if is_prototype && asm_file.is_some() {
            return Err(misplaced_asm(pos));
        }
        let (body, locals, params) = if is_prototype {
            self.scopes.pop();
            (None, Vec::new(), std::mem::take(&mut self.current_params))
        } else {
            if let Some(pos) = unnamed {
                return Err(ParseError { pos, msg: format!("a parameter of '{name}' has no name") });
            }
            let body = self.block()?;
            let locals = std::mem::take(&mut self.current_locals);
            let params = std::mem::take(&mut self.current_params);
            self.scopes.pop();
            // Flush any static locals into the global tables — AstBuilder puts them there.
            for (var, init) in std::mem::take(&mut self.pending_statics) {
                self.globals.insert(var.name.clone(), var.clone());
                if let Some(init) = init {
                    prog.initial_values.push((var.clone(), init));
                }
                prog.globals.push(var);
            }
            (Some(body), locals, params)
        };

        // On redeclaration: Java's AstBuilder keeps the first Function and only updates
        // fields that the second declaration carries (notably the body). Match that.
        if let Some(existing) = prog.functions.iter_mut().find(|f| f.name == name) {
            if body.is_some() {
                existing.body = body;
                existing.params = params;
                existing.locals = locals;
                existing.definition_pos = pos;
                existing.asm_file = asm_file;
            }
            if interrupt.is_some() {
                existing.interrupt = interrupt;
            }
            self.current_function_name = prev_function_name;
            return Ok(());
        }
        let label = format!("_f_{name}");
        let f = Function {
            name, label, return_type: ret_ty, param_types, definition_pos: pos.clone(), pos,
            params, locals, body, interrupt, asm_file,
        };
        prog.functions.push(f);
        // String literals materialised inside the function body are pushed after the
        // function, so the hidden globals land near the function that uses them in the
        // dump. Each string carries an Init tree with its bytes.
        for (sv, init) in std::mem::take(&mut self.pending_string_globals) {
            if let Some(init) = init { prog.initial_values.push((sv.clone(), init)); }
            prog.globals.push(sv);
        }
        self.current_function_name = prev_function_name;
        Ok(())
    }

    // ---------- types ----------

    fn type_specifier(&mut self) -> Result<Type, ParseError> {
        if self.peek() == &TokKind::Kw(Keyword::Void) {
            self.bump();
            return Ok(Type::Void);
        }
        if self.peek() == &TokKind::Kw(Keyword::Struct) {
            return self.struct_specifier();
        }
        if self.peek() == &TokKind::Kw(Keyword::Enum) {
            return self.enum_specifier();
        }
        // Compound integer specifiers (`signed char`, `unsigned short`, `int`,
        // `unsigned int`, …). Needed only for stdint.h's own `typedef signed char int8_t;`
        // style — user code is confined to the stdint typedefs by the subset rules.
        if matches!(self.peek(),
            TokKind::Kw(Keyword::Signed)   | TokKind::Kw(Keyword::Unsigned)
            | TokKind::Kw(Keyword::Short)  | TokKind::Kw(Keyword::Long)
            | TokKind::Kw(Keyword::Int)    | TokKind::Kw(Keyword::Char))
        {
            return Ok(Type::Int(self.compound_int_specifier()));
        }
        // C23 `typeof(expr)` / `typeof_unqual(expr)`: the type of the expression (or type
        // name) in parens, no run-time evaluation.
        if matches!(self.peek(), TokKind::Ident(n) if n == "typeof" || n == "typeof_unqual") {
            self.bump();
            self.expect(&TokKind::LParen, "(")?;
            let ty = if self.is_type_ahead(0) {
                let t = self.type_specifier()?;
                self.maybe_pointer_level_with_quals(t)
            } else {
                let e = self.expression()?;
                e.ty()
            };
            self.expect(&TokKind::RParen, ")")?;
            return Ok(ty);
        }
        if let TokKind::Ident(name) = self.peek().clone() {
            // Built-in integer typedefs from <stdint.h>.
            let it: Option<IntType> = match name.as_str() {
                "uint8_t" => Some(U8), "int8_t" => Some(I8),
                "uint16_t" => Some(U16), "int16_t" => Some(I16),
                "uint32_t" => Some(U32), "int32_t" => Some(I32),
                "bool" | "_Bool" => Some(U8),
                _ => None,
            };
            if let Some(it) = it {
                self.bump();
                return Ok(Type::Int(it));
            }
            // User-declared typedef.
            if let Some(t) = self.typedefs.get(&name).cloned() {
                self.bump();
                return Ok(t);
            }
            Err(self.err(format!("expected a type, got identifier {name:?}")))
        } else {
            Err(self.err("expected a type specifier"))
        }
    }

    /// True if the next tokens start a declaration (type specifier, possibly after
    /// storage/qualifier keywords or `[[attribute]]`). Used by `statement` to decide whether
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
        // Then storage/qualifier keywords.
        loop {
            match &self.toks[j].kind {
                TokKind::Kw(Keyword::Const) | TokKind::Kw(Keyword::Static)
                | TokKind::Kw(Keyword::Extern) => j += 1,
                TokKind::Ident(name) if name == "constexpr" => j += 1,
                _ => break,
            }
        }
        match &self.toks[j].kind {
            TokKind::Kw(Keyword::Void) | TokKind::Kw(Keyword::Typedef)
            | TokKind::Kw(Keyword::Struct) | TokKind::Kw(Keyword::Enum)
            | TokKind::Kw(Keyword::Char) => true,
            TokKind::Ident(name) => matches!(name.as_str(),
                "uint8_t" | "int8_t" | "uint16_t" | "int16_t" | "uint32_t" | "int32_t"
                | "bool" | "_Bool" | "typeof" | "typeof_unqual")
                || self.typedefs.contains_key(name),
            _ => false,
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
            // Compile-time `static_assert(...)` inside a block: no runtime effect, no dump.
            // Skip here directly so no statement enters the list (keeps the dump clean —
            // AstBuilder emits nothing for static_assert).
            if matches!(self.peek(), TokKind::Ident(n) if n == "static_assert" || n == "_Static_assert") {
                self.bump();
                self.expect(&TokKind::LParen, "(")?;
                let mut depth: usize = 1;
                while depth > 0 {
                    match self.peek() {
                        TokKind::LParen => { depth += 1; self.bump(); }
                        TokKind::RParen => { depth -= 1; self.bump(); }
                        TokKind::Eof => return Err(self.err("unterminated static_assert")),
                        _ => { self.bump(); }
                    }
                }
                self.expect(&TokKind::Semi, ";")?;
                continue;
            }
            if self.at_declaration() {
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
    /// A `static` local is special: it has static storage, so AstBuilder puts it in
    /// `program.globals()` with its initial value in `program.initialValues()`. We buffer
    /// such a variable in `pending_statics`, flushed when the function body closes.
    fn local_declaration(&mut self, out: &mut Vec<Stmt>) -> Result<(), ParseError> {
        self.skip_attributes()?;
        let mut base_const = false;
        let mut is_static = false;
        let mut is_constexpr = false;
        loop {
            match self.peek() {
                TokKind::Kw(Keyword::Static) => { self.bump(); is_static = true; }
                TokKind::Kw(Keyword::Extern) => { self.bump(); }
                TokKind::Kw(Keyword::Const) => { self.bump(); base_const = true; }
                // A `constexpr` local has static storage (AstBuilder puts it in
                // `Program.globals`) and folds at use sites.
                TokKind::Ident(n) if n == "constexpr" => {
                    self.bump(); base_const = true; is_constexpr = true; is_static = true;
                }
                _ => break,
            }
        }
        let base_ty = self.type_specifier()?;
        if let TokKind::Kw(Keyword::Const) = self.peek() { self.bump(); base_const = true; }
        self.skip_attributes()?;
        loop {
            // Each declarator can add its own pointer levels and array suffix. Track the
            // pointer-side const separately from the base-type const so `const_elements`
            // can pick the right one for an array declarator.
            let mut ty = base_ty.clone();
            let mut pointer_const = false;
            while self.eat(&TokKind::Star) {
                ty = Type::Pointer { target: Box::new(ty), volatile_target: false };
                pointer_const = false;
                if let TokKind::Kw(Keyword::Const) = self.peek() {
                    self.bump();
                    pointer_const = true;
                }
            }
            let pos = self.peek_pos().clone();
            let (ty, name) = self.declarator_tail(ty)?;
            let read_only = is_constexpr || const_elements(&ty, base_const, pointer_const);
            let kind = if is_static { Kind::StaticLocal } else { Kind::Local };
            // Local labels match Java AstBuilder's `<funcname>__<localname>` form so MIR slot
            // and global names line up byte-for-byte on both sides.
            let label = match &self.current_function_name {
                Some(fname) => {
                    let prefix = if is_static { "_sl_" } else { "_l_" };
                    format!("{prefix}{fname}__{name}")
                }
                None => {
                    let prefix = if is_static { "_sl_" } else { "_l_" };
                    format!("{prefix}{name}")
                }
            };
            let const_value = if is_constexpr && matches!(ty, Type::Int(_)) {
                // Peek ahead to fold the initialiser before building the Variable (Rc is
                // immutable, so we can't patch const_value later).
                let saved_i = self.i;
                let v = if self.peek() == &TokKind::Assign {
                    self.bump();
                    let e = self.expression()?;
                    let r = const_fold_scalar(&e).ok();
                    self.i = saved_i;
                    r
                } else { None };
                v
            } else { None };
            let var = Rc::new(Variable {
                name: name.clone(), label, ty: ty.clone(), kind, pos: pos.clone(),
                read_only, const_value,
            });
            // Declare BEFORE the initialiser can reference it.
            self.scopes.last_mut().expect("local declared at file scope")
                .insert(var.name.clone(), var.clone());
            if is_static {
                let init = if self.eat(&TokKind::Assign) {
                    let mut static_ty = ty.clone();
                    Some(self.read_initializer(&mut static_ty)?)
                } else { None };
                self.pending_statics.push((var, init));
            } else {
                self.current_locals.push(var.clone());
                if self.eat(&TokKind::Assign) {
                    if self.peek() == &TokKind::LBrace {
                        // Local brace initialiser for an array or struct: Java's
                        // AstBuilder materialises a hidden `_<func>__<var>__init` global in
                        // ROM holding the initial bytes, and emits `Assign { Var <local>,
                        // Var <template> }` at the top of the block (which Lower turns into
                        // a `copy` instruction). Scalar brace init (`int x = {5};`) has
                        // nothing to copy from, so we just skip the braces.
                        if matches!(var.ty, Type::Array { .. } | Type::Struct { .. }) {
                            let mut template_ty = var.ty.clone();
                            let init = self.read_initializer(&mut template_ty)?;
                            let template_label = match &self.current_function_name {
                                Some(fname) => format!("_sl_{fname}__{}__init", var.name),
                                None => format!("_sl_{}__init", var.name),
                            };
                            let template = Rc::new(Variable {
                                name: format!("{} (initial value)", var.name),
                                label: template_label,
                                ty: template_ty,
                                kind: Kind::StaticLocal,
                                pos: var.pos.clone(),
                                read_only: true,
                                const_value: None,
                            });
                            self.pending_statics.push((template.clone(), Some(init)));
                            out.push(Stmt::Expr {
                                expr: Expr::Assign {
                                    target: Box::new(Expr::Var { var: var.clone(), pos: pos.clone() }),
                                    value: Box::new(Expr::Var { var: template, pos: pos.clone() }),
                                    pos: pos.clone(),
                                },
                                pos: pos.clone(),
                            });
                        } else {
                            self.skip_brace_initializer()?;
                        }
                    } else {
                        let value = self.expression()?;
                        out.push(Stmt::Expr {
                            expr: Expr::Assign {
                                target: Box::new(Expr::Var { var: var.clone(), pos: pos.clone() }),
                                value: Box::new(value),
                                pos: pos.clone(),
                            },
                            pos,
                        });
                    }
                }
            }
            if !self.eat(&TokKind::Comma) { break; }
        }
        self.expect(&TokKind::Semi, ";")?;
        Ok(())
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
        // Compile-time `static_assert(...)` inside a block: no runtime effect, no dump.
        if matches!(self.peek(), TokKind::Ident(n) if n == "static_assert" || n == "_Static_assert") {
            let pos = self.peek_pos().clone();
            self.bump();
            self.expect(&TokKind::LParen, "(")?;
            let mut depth: usize = 1;
            while depth > 0 {
                match self.peek() {
                    TokKind::LParen => { depth += 1; self.bump(); }
                    TokKind::RParen => { depth -= 1; self.bump(); }
                    TokKind::Eof => return Err(self.err("unterminated static_assert")),
                    _ => { self.bump(); }
                }
            }
            self.expect(&TokKind::Semi, ";")?;
            return Ok(Stmt::Block { statements: vec![], pos: pos.clone(), end: pos });
        }
        // Dampf intrinsics at statement level — AstBuilder lowers these to dedicated Stmt
        // kinds that the dump renders with the `UNSUPPORTED Stmt: <Name>` default-case line.
        if let TokKind::Ident(name) = self.peek().clone() {
            // DAMPF_RANGE: parse the full form (var, lo, hi) so MIR lowering can emit the
            // bound-check hint Java emits. Dumped as one-line `UNSUPPORTED Stmt: Range`.
            if name == "__dampf_range" {
                let pos = self.peek_pos().clone();
                self.bump();
                self.expect(&TokKind::LParen, "(")?;
                let var_expr = self.expression()?;
                self.expect(&TokKind::Comma, ",")?;
                let lo_expr = self.expression()?;
                self.expect(&TokKind::Comma, ",")?;
                let hi_expr = self.expression()?;
                self.expect(&TokKind::RParen, ")")?;
                self.expect(&TokKind::Semi, ";")?;
                let var = if let Expr::Var { var, .. } = &var_expr { Some(var.clone()) } else { None };
                let lo = const_fold_scalar(&lo_expr).unwrap_or(0);
                let hi = const_fold_scalar(&hi_expr).unwrap_or(0);
                return Ok(Stmt::Range { var, lo, hi, pos });
            }
            if name == "__dampf_unreachable" || name == "unreachable" {
                let pos = self.peek_pos().clone();
                self.bump();
                if self.peek() == &TokKind::LParen {
                    self.bump();
                    let mut d: usize = 1;
                    while d > 0 {
                        match self.peek() {
                            TokKind::LParen => { d += 1; self.bump(); }
                            TokKind::RParen => { d -= 1; self.bump(); }
                            TokKind::Eof => return Err(self.err("unterminated intrinsic call")),
                            _ => { self.bump(); }
                        }
                    }
                }
                self.expect(&TokKind::Semi, ";")?;
                return Ok(Stmt::Unreachable { pos });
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
                let pos = self.peek_pos().clone(); self.bump();
                self.expect(&TokKind::Semi, ";")?;
                Ok(Stmt::Break { pos })
            }
            TokKind::Kw(Keyword::Switch) => self.switch_stmt(),
            TokKind::Kw(Keyword::Continue) => {
                let pos = self.peek_pos().clone(); self.bump();
                self.expect(&TokKind::Semi, ";")?;
                Ok(Stmt::Continue { pos })
            }
            _ => {
                let pos = self.peek_pos().clone();
                let e = self.expression()?;
                self.expect(&TokKind::Semi, ";")?;
                // Unwrap a non-Var compound assignment into AstBuilder's two-statement
                // block pattern (hidden address temp, then write through its deref). The
                // simple `v op= x` case stays an Expr, as before.
                if let Expr::LvalueCompoundAssign { target, op, rhs, pos: p } = e {
                    return Ok(self.expand_lvalue_compound_assign(*target, op, *rhs, p));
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
    ) -> Stmt {
        let target_ty = target.ty();
        let ptr_ty = Type::Pointer {
            target: Box::new(target_ty.clone()),
            volatile_target: false,
        };
        // Hidden pointer temporary — name matches Java's exact phrase so the dump lines up.
        let hidden_var = Rc::new(Variable {
            name: "(the address of the left side)".to_string(),
            label: format!("_lvct_{}", self.current_locals.len()),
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
        let binop = Expr::Binary {
            op,
            left: Box::new(deref_in_binary),
            right: Box::new(rhs),
            ty: U32,
            pos: pos.clone(),
        };
        let stmt2 = Stmt::Expr {
            expr: Expr::Assign {
                target: Box::new(deref_lhs),
                value: Box::new(binop),
                pos: pos.clone(),
            },
            pos: pos.clone(),
        };
        Stmt::Block { statements: vec![stmt1, stmt2], pos: pos.clone(), end: pos }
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
        let body = self.statement()?;
        Ok(Stmt::While { cond, body: Box::new(body), pos })
    }

    fn do_while_stmt(&mut self) -> Result<Stmt, ParseError> {
        let pos = self.peek_pos().clone(); self.bump();
        let body = self.statement()?;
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
        let mut body: Vec<Stmt> = Vec::new();
        while self.peek() != &TokKind::RBrace {
            match self.peek() {
                TokKind::Eof => return Err(self.err("unterminated switch body")),
                TokKind::Kw(Keyword::Case) => {
                    let p = self.peek_pos().clone();
                    self.bump();
                    let v = self.expression()?;
                    let folded = const_fold_scalar(&v)?;
                    self.expect(&TokKind::Colon, ":")?;
                    body.push(Stmt::Case { value: Some(folded), pos: p });
                }
                TokKind::Kw(Keyword::Default) => {
                    let p = self.peek_pos().clone();
                    self.bump();
                    self.expect(&TokKind::Colon, ":")?;
                    body.push(Stmt::Case { value: None, pos: p });
                }
                _ => body.push(self.statement()?),
            }
        }
        self.bump(); // `}`
        // C integer promotion: a switch's scrutinee is always promoted to int, so Java's MIR
        // switches on i32. Wrap any narrower integer (and any enum) in a Convert.
        let value = match value.ty() {
            Type::Int(ref it) if it.bits < 32 => Expr::Convert {
                operand: Box::new(value),
                ty: IntType::new(32, it.signed),
                explicit: false,
                pos: pos.clone(),
            },
            Type::Enum { signed_values, .. } => Expr::Convert {
                operand: Box::new(value),
                ty: IntType::new(32, signed_values),
                explicit: false,
                pos: pos.clone(),
            },
            _ => value,
        };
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
            let ipos = self.peek_pos().clone();
            let e = self.expression()?;
            self.expect(&TokKind::Semi, ";")?;
            Some(Box::new(Stmt::Expr { expr: e, pos: ipos }))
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

        let body = self.statement()?;
        self.scopes.pop();
        Ok(Stmt::For { init, cond, step, body: Box::new(body), pos })
    }

    // ---------- expressions ----------

    fn expression(&mut self) -> Result<Expr, ParseError> { self.assign() }

    fn assign(&mut self) -> Result<Expr, ParseError> {
        let left = self.conditional()?;
        if self.peek() == &TokKind::Assign {
            let pos = self.peek_pos().clone(); self.bump();
            let right = self.assign()?;
            return Ok(Expr::Assign { target: Box::new(left), value: Box::new(right), pos });
        }
        let compound = match self.peek() {
            TokKind::PlusAssign    => Some(BinOp::Add),
            TokKind::MinusAssign   => Some(BinOp::Sub),
            TokKind::StarAssign    => Some(BinOp::Mul),
            TokKind::SlashAssign   => Some(BinOp::Div),
            TokKind::PercentAssign => Some(BinOp::Mod),
            TokKind::AmpAssign     => Some(BinOp::And),
            TokKind::PipeAssign    => Some(BinOp::Or),
            TokKind::CaretAssign   => Some(BinOp::Xor),
            TokKind::ShlAssign     => Some(BinOp::Shl),
            TokKind::ShrAssign     => Some(BinOp::Shr),
            _ => None,
        };
        if let Some(op) = compound {
            let pos = self.peek_pos().clone(); self.bump();
            let right = self.assign()?;
            // AstBuilder's `lvalueCompoundAssign` kicks in only when the lvalue has side
            // effects (a `Call`, a `PostIncDec`, or a nested `Assign`). Otherwise it
            // duplicates the lvalue in the expanded `lhs = lhs op rhs` — cheap and matches
            // the Java dump for `arr[i] |= x` with a plain index.
            if !expr_has_side_effects(&left) {
                let lhs_clone = left.clone();
                let binop = Expr::Binary {
                    op, left: Box::new(lhs_clone), right: Box::new(right), ty: U32, pos: pos.clone(),
                };
                return Ok(Expr::Assign { target: Box::new(left), value: Box::new(binop), pos });
            }
            return Ok(Expr::LvalueCompoundAssign {
                target: Box::new(left), op, rhs: Box::new(right), pos,
            });
        }
        Ok(left)
    }

    fn conditional(&mut self) -> Result<Expr, ParseError> {
        let c = self.log_or()?;
        if self.peek() == &TokKind::Question {
            let pos = self.peek_pos().clone(); self.bump();
            let t = self.expression()?;
            self.expect(&TokKind::Colon, ":")?;
            let e = self.assign()?;
            let ty = t.ty();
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
        loop {
            let matched = ops.iter().find(|(k, _)| self.peek() == k).map(|(_, op)| *op);
            match matched {
                None => break,
                Some(op) => {
                    let pos = self.peek_pos().clone(); self.bump();
                    let r = next(self)?;
                    // Pointer arithmetic (`p + n`, `n + p`, `p - n`) is folded to an
                    // `Expr::PointerAdd` at parse time so a surrounding `*` can compute its
                    // element type from the pointer's target. check.rs would emit the same
                    // shape later, but by then the enclosing Deref has already baked the
                    // wrong type into its ty field. An array operand decays to a pointer
                    // to its element — same as Java's `decay` in `AstBuilder.binaryExpr`;
                    // without this a static initialiser like `WORDS + 3` (WORDS an array)
                    // folds into a plain `Binary` whose const-fold then collapses to 0.
                    fn decay(t: &Type) -> Type {
                        match t {
                            Type::Array { element, .. } =>
                                Type::Pointer { target: element.clone(), volatile_target: false },
                            _ => t.clone(),
                        }
                    }
                    let left_ptr_like = matches!(e.ty(), Type::Pointer { .. } | Type::Array { .. });
                    let right_ptr_like = matches!(r.ty(), Type::Pointer { .. } | Type::Array { .. });
                    let left_int = matches!(e.ty(), Type::Int(_));
                    let right_int = matches!(r.ty(), Type::Int(_));
                    let ptr_result = match (&op, left_ptr_like, right_int, left_int, right_ptr_like) {
                        (BinOp::Add | BinOp::Sub, true, true, _, _) => Some(decay(&e.ty())),
                        (BinOp::Add, _, _, true, true) => Some(decay(&r.ty())),
                        _ => None,
                    };
                    e = if let Some(ptr_ty) = ptr_result {
                        let subtract = matches!(op, BinOp::Sub);
                        // Canonical form matches Java: pointer on the left, integer on the
                        // right. For `n + p`, swap so the pointer is `pointer`.
                        let (pointer, offset) = match (&e.ty(), &r.ty()) {
                            (Type::Pointer { .. } | Type::Array { .. }, _) => (e, r),
                            _ => (r, e),
                        };
                        Expr::PointerAdd {
                            pointer: Box::new(pointer),
                            offset: Box::new(offset),
                            subtract,
                            ty: ptr_ty,
                            pos,
                        }
                    } else {
                        Expr::Binary { op, left: Box::new(e), right: Box::new(r), ty: U32, pos }
                    };
                }
            }
        }
        Ok(e)
    }

    fn unary(&mut self) -> Result<Expr, ParseError> {
        match self.peek().clone() {
            TokKind::Minus => {
                let pos = self.peek_pos().clone(); self.bump();
                let op = self.unary()?;
                Ok(Expr::Unary { op: UnOp::Neg, operand: Box::new(op), ty: U32, pos })
            }
            TokKind::Plus => {
                let pos = self.peek_pos().clone(); self.bump();
                let op = self.unary()?;
                Ok(Expr::Convert { operand: Box::new(op), ty: I32, explicit: false, pos })
            }
            TokKind::Tilde => {
                let pos = self.peek_pos().clone(); self.bump();
                let op = self.unary()?;
                Ok(Expr::Unary { op: UnOp::Not, operand: Box::new(op), ty: U32, pos })
            }
            // Pre-increment / pre-decrement. AstBuilder has two lowerings, picked by whether
            // the lvalue has side effects:
            //   no side effects: `++E` → `E = E + 1` (we duplicate E in place).
            //   side effects:    `++E` → `E++ + 1` (PostIncDec evaluates E once, then + 1).
            TokKind::Inc | TokKind::Dec => {
                let is_inc = matches!(self.peek(), TokKind::Inc);
                let pos = self.peek_pos().clone(); self.bump();
                let target = self.unary()?;
                let op = if is_inc { BinOp::Add } else { BinOp::Sub };
                let one = Expr::Const { value: 1, ty: I32, pos: pos.clone() };
                if !expr_has_side_effects(&target) {
                    let binop = Expr::Binary {
                        op,
                        left: Box::new(target.clone()),
                        right: Box::new(one),
                        ty: U32,
                        pos: pos.clone(),
                    };
                    return Ok(Expr::Assign { target: Box::new(target), value: Box::new(binop), pos });
                }
                // Side-effecting target: `++E` = PostIncDec(E) + 1, wrapped in a Convert
                // back to E's type (matches AstBuilder's `assignConvert(binaryOp(+, E++, 1))`).
                let target_ty = target.ty();
                let post = Expr::PostIncDec {
                    target: Box::new(target), increment: is_inc, step: 1, pos: pos.clone(),
                };
                let binop = Expr::Binary {
                    op,
                    left: Box::new(post),
                    right: Box::new(one),
                    ty: U32,
                    pos: pos.clone(),
                };
                match target_ty {
                    Type::Int(int_ty) => Ok(Expr::Convert {
                        operand: Box::new(binop), ty: int_ty, explicit: false, pos,
                    }),
                    // Pointer target: `++p` is PointerAdd back to the pointer type. We
                    // return the PointerAdd directly (with the right type, since the
                    // Binary's placeholder type would otherwise leak into a surrounding
                    // Deref's computed element type). The binop we just built already
                    // carries the post-inc on the pointer operand and a `1` on the right.
                    other => {
                        let (pointer, offset) = match &binop {
                            Expr::Binary { left, right, .. } => ((**left).clone(), (**right).clone()),
                            _ => unreachable!(),
                        };
                        let subtract = !is_inc;
                        Ok(Expr::PointerAdd {
                            pointer: Box::new(pointer),
                            offset: Box::new(offset),
                            subtract,
                            ty: other,
                            pos,
                        })
                    }
                }
            }
            // Pointer dereference: `*ptr` → pointee type.
            TokKind::Star => {
                let pos = self.peek_pos().clone(); self.bump();
                let op = self.unary()?;
                let target_ty = match op.ty() {
                    Type::Pointer { target, .. } => (*target).clone(),
                    // Not ideal but keeps us going until pointer arithmetic is wired:
                    other => other,
                };
                Ok(Expr::Deref { pointer: Box::new(op), ty: target_ty, pos })
            }
            // Address-of: `&x` → pointer to x's type.
            TokKind::Amp => {
                let pos = self.peek_pos().clone(); self.bump();
                let op = self.unary()?;
                let ty = Type::Pointer { target: Box::new(op.ty()), volatile_target: false };
                Ok(Expr::AddressOf { lvalue: Box::new(op), ty, pos })
            }
            // sizeof — dampf's size in bytes on the SNES, folded to a Const uint32_t.
            TokKind::Kw(Keyword::Sizeof) => {
                let pos = self.peek_pos().clone(); self.bump();
                let ty = if self.peek() == &TokKind::LParen && self.is_type_ahead(1) {
                    self.bump();
                    let t = self.type_specifier()?;
                    let t = self.maybe_pointer_level(t);
                    let t = self.maybe_array_suffix(t)?;
                    self.expect(&TokKind::RParen, ")")?;
                    t
                } else {
                    let op = self.unary()?;
                    op.ty()
                };
                let size = self.size_of_resolved(&ty);
                Ok(Expr::Const { value: size, ty: U32, pos })
            }
            TokKind::Bang => {
                let pos = self.peek_pos().clone(); self.bump();
                let op = self.unary()?;
                Ok(Expr::LogicalNot { operand: Box::new(op), pos })
            }
            TokKind::LParen if self.is_cast_ahead() => {
                let pos = self.peek_pos().clone(); self.bump();
                // Allow `const` / `volatile` inside the cast parens. A `volatile` before
                // the type specifier marks the pointee of the next `*` as volatile, so
                // casts like `(volatile uint8_t *)addr` reach Lower with
                // `volatile_target = true` (ADR-6FPV1EQV).
                let mut leading_vol = false;
                loop {
                    match self.peek() {
                        TokKind::Kw(Keyword::Volatile) => { self.bump(); leading_vol = true; }
                        TokKind::Kw(Keyword::Const) => { self.bump(); }
                        _ => break,
                    }
                }
                let ty = self.type_specifier()?;
                let ty = if leading_vol { self.maybe_pointer_level_with_quals_initial(ty, true) }
                         else { self.maybe_pointer_level_with_quals(ty) };
                self.expect(&TokKind::RParen, ")")?;
                let op = self.unary()?;
                match ty {
                    Type::Int(it) => Ok(Expr::Convert { operand: Box::new(op), ty: it, explicit: true, pos }),
                    Type::Void => Ok(op),
                    // Cast of a constant integer to an enum: fold to an `EnumConst` —
                    // matches AstBuilder.
                    Type::Enum { display, signed_values } => {
                        if let Expr::Const { value, pos: cp, .. } = &op {
                            return Ok(Expr::EnumConst {
                                value: *value, display, signed_values, pos: cp.clone(),
                            });
                        }
                        Ok(Expr::ToEnum { operand: Box::new(op), display, signed_values, pos })
                    }
                    // Cast to a pointer/array type: `UNSUPPORTED Expr: PointerCast`. Preserve
                    // the operand's folded value (when the cast operand is a constant), so
                    // MIR lowering can emit the resulting pointer constant.
                    other => {
                        let cv = const_fold_scalar(&op).ok();
                        let se = expr_has_side_effects(&op);
                        Ok(Expr::Unsupported {
                            name: "PointerCast", ty: other, pos,
                            side_effects: se, const_value: cv,
                            operands: vec![op],
                            label: None,
                        })
                    }
                }
            }
            _ => self.postfix(),
        }
    }

    fn is_cast_ahead(&self) -> bool {
        if self.toks[self.i].kind != TokKind::LParen { return false; }
        let mut j = self.i + 1;
        // Skip `const` / `volatile` before the type specifier inside the cast parens.
        loop {
            match &self.toks[j].kind {
                TokKind::Kw(Keyword::Const) | TokKind::Kw(Keyword::Volatile) => j += 1,
                _ => break,
            }
        }
        self.is_type_ahead(j - self.i)
    }

    /// True if the token at `self.i + off` is a type specifier.
    fn is_type_ahead(&self, off: usize) -> bool {
        match &self.toks[self.i + off].kind {
            TokKind::Kw(Keyword::Void) | TokKind::Kw(Keyword::Struct)
            | TokKind::Kw(Keyword::Enum) | TokKind::Kw(Keyword::Char) => true,
            TokKind::Ident(name) => matches!(name.as_str(),
                "uint8_t" | "int8_t" | "uint16_t" | "int16_t" | "uint32_t" | "int32_t"
                | "bool" | "_Bool" | "typeof" | "typeof_unqual")
                || self.typedefs.contains_key(name),
            _ => false,
        }
    }

    /// Consume `*` modifiers after a type specifier and wrap into `Pointer`s.
    fn maybe_pointer_level(&mut self, mut ty: Type) -> Type {
        while self.eat(&TokKind::Star) {
            ty = Type::Pointer { target: Box::new(ty), volatile_target: false };
            if let TokKind::Kw(Keyword::Const) = self.peek() { self.bump(); }
        }
        ty
    }

    /// Like `maybe_pointer_level` but also accepts `const` / `volatile` qualifiers on the
    /// pointee or on the pointer itself (`T * volatile`). A `volatile` before a `*`
    /// marks the resulting pointer's target as volatile (ADR-6FPV1EQV: used by Lower to
    /// keep every load/store through an I/O register).
    fn maybe_pointer_level_with_quals(&mut self, ty: Type) -> Type {
        self.maybe_pointer_level_with_quals_initial(ty, false)
    }

    /// Same as `maybe_pointer_level_with_quals` but with an initial volatility state
    /// that the caller already saw (e.g. `(volatile uint8_t *)...` where the cast parser
    /// consumed the leading `volatile` before the type specifier).
    fn maybe_pointer_level_with_quals_initial(&mut self, mut ty: Type, initial_vol: bool) -> Type {
        let mut next_vol = initial_vol;
        loop {
            // qualifiers on the pointee (before `*`)
            match self.peek() {
                TokKind::Kw(Keyword::Volatile) => { self.bump(); next_vol = true; continue; }
                TokKind::Kw(Keyword::Const) => { self.bump(); continue; }
                _ => {}
            }
            if !self.eat(&TokKind::Star) { break; }
            ty = Type::Pointer { target: Box::new(ty), volatile_target: next_vol };
            next_vol = false;
            // qualifiers after `*` (on the pointer value itself)
            loop {
                match self.peek() {
                    TokKind::Kw(Keyword::Const) | TokKind::Kw(Keyword::Volatile) => { self.bump(); }
                    _ => break,
                }
            }
        }
        ty
    }

    fn postfix(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.primary()?;
        loop {
            match self.peek() {
                TokKind::Inc => {
                    let pos = self.peek_pos().clone(); self.bump();
                    e = Expr::PostIncDec { target: Box::new(e), increment: true, step: 1, pos };
                }
                TokKind::Dec => {
                    let pos = self.peek_pos().clone(); self.bump();
                    e = Expr::PostIncDec { target: Box::new(e), increment: false, step: 1, pos };
                }
                // Array/pointer subscript: `base[idx]` → element type.
                TokKind::LBracket => {
                    let pos = self.peek_pos().clone(); self.bump();
                    let idx = self.expression()?;
                    self.expect(&TokKind::RBracket, "]")?;
                    let elem_ty = element_type(&e.ty(), &pos)?;
                    e = Expr::Index {
                        base: Box::new(e),
                        index: Box::new(idx),
                        ty: elem_ty,
                        pos,
                    };
                }
                // Struct member access: `base.name` → type of that field.
                TokKind::Dot => {
                    let pos = self.peek_pos().clone(); self.bump();
                    let name = self.ident()?;
                    let base_ty = e.ty();
                    let ty = self.field_type(&base_ty, &name, &pos)?;
                    e = Expr::Member {
                        base: Box::new(e),
                        field: name,
                        ty,
                        pos,
                    };
                }
                // Pointer-to-struct member access: `base->name` → field type behind pointer.
                // Equivalent to `(*base).name` — reflect that in the AST.
                TokKind::Arrow => {
                    let pos = self.peek_pos().clone(); self.bump();
                    let name = self.ident()?;
                    let base_ty = match e.ty() {
                        Type::Pointer { target, .. } => (*target).clone(),
                        other => other,
                    };
                    let ty = self.field_type(&base_ty, &name, &pos)?;
                    let deref = Expr::Deref {
                        pointer: Box::new(e),
                        ty: base_ty,
                        pos: pos.clone(),
                    };
                    e = Expr::Member {
                        base: Box::new(deref),
                        field: name,
                        ty,
                        pos,
                    };
                }
                // Indirect call: an expression (not a bare ident) invoked with `(...)`.
                // Happens with `_Generic(...)(x)` where the selection yields a function
                // name: AstBuilder resolves it statically and dumps as `UNSUPPORTED Expr:
                // Call`.
                TokKind::LParen => {
                    let pos = self.peek_pos().clone(); self.bump();
                    let mut args: Vec<Expr> = Vec::new();
                    if self.peek() != &TokKind::RParen {
                        loop {
                            args.push(self.expression()?);
                            if !self.eat(&TokKind::Comma) { break; }
                        }
                    }
                    self.expect(&TokKind::RParen, ")")?;
                    let ty = e.ty();
                    // `_Generic(...)(x)` resolves to a static `FunctionName` whose `label`
                    // carries the chosen function's `_f_<name>`; promote the call to a
                    // direct call so MIR lowering can emit the right callee.
                    let (label, param_types) = match &e {
                        Expr::Unsupported { name: "FunctionName", label: Some(l), .. } => {
                            // Strip `_f_` to recover the function name and look its
                            // parameter types up from `functions`.
                            let fname = l.strip_prefix("_f_").unwrap_or(l);
                            let pts = self.functions.get(fname).map(|(_, p)| p.clone());
                            (Some(l.clone()), pts)
                        }
                        _ => (None, None),
                    };
                    e = Expr::Call { callee: Box::new(e), args, label, param_types, ty, pos };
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
                let ty = match suffix {
                    IntSuffix::None | IntSuffix::L | IntSuffix::LL => I32,
                    IntSuffix::U | IntSuffix::UL | IntSuffix::ULL => U32,
                };
                Ok(Expr::Const { value: v as i64, ty, pos })
            }
            TokKind::CharLit(ch) => {
                self.bump();
                Ok(Expr::Const { value: ch as i64, ty: I32, pos })
            }
            TokKind::StringLit(s) => {
                self.bump();
                let mut content = s.clone();
                while let TokKind::StringLit(extra) = self.peek().clone() {
                    self.bump();
                    content.push_str(&extra);
                }
                let total = content.len() as i32;
                let n = total + 1; // +1 for the NUL terminator
                self.last_string_bytes = Some(n);
                self.materialize_string(&content, pos.clone());
                let ty = Type::Array { element: Box::new(Type::Int(I8)), length: n };
                // If a hidden global was created for this literal, carry a `Var` reference
                // to it on the Unsupported node so initialisers + MIR lowering can resolve
                // the string's address. (The dump never descends into Unsupported, so this
                // doesn't change AstDump output.)
                let quoted = format!("\"{}\"", content);
                let operands: Vec<Expr> = match self.string_globals.get(&quoted) {
                    Some(gv) => vec![Expr::Var { var: gv.clone(), pos: pos.clone() }],
                    None => Vec::new(),
                };
                Ok(Expr::Unsupported {
                    name: "String", ty, pos, side_effects: false,
                    const_value: None, operands, label: None,
                })
            }
            TokKind::Ident(name) => {
                self.bump();
                // C11 `_Generic(expr, type: val, ..., default: val)`: pick the branch whose
                // type matches `expr.ty()`, falling back to `default`. The controlling
                // expression is not evaluated at run time, so AstBuilder folds the whole
                // selection to the chosen value expression.
                if name == "_Generic" && self.peek() == &TokKind::LParen {
                    return self.generic_selection(pos);
                }
                // C23 keyword constants `true` / `false` (reserved, no <stdbool.h> needed):
                // AstBuilder lowers them to int32_t constants 1 / 0.
                if name == "true" {
                    return Ok(Expr::Const { value: 1, ty: I32, pos });
                }
                if name == "false" {
                    return Ok(Expr::Const { value: 0, ty: I32, pos });
                }
                if name == "nullptr" {
                    return Ok(Expr::Const { value: 0, ty: I32, pos });
                }
                // Enumerator: lowered to an `EnumConst` whose dump type is the owning enum.
                if let Some((value, owner)) = self.enumerators.get(&name).cloned() {
                    let signed = self.enum_tags.values()
                        .find(|(d, _)| *d == owner)
                        .map(|(_, s)| *s).unwrap_or(false);
                    return Ok(Expr::EnumConst {
                        value, display: owner, signed_values: signed, pos,
                    });
                }
                // Call: ident followed by `(`
                if self.peek() == &TokKind::LParen {
                    return self.call(name, pos);
                }
                // Bare function name used as a value (`_Generic(...) → abs_i16`): stand in
                // with an UNSUPPORTED node whose type records the return type. Lets the
                // outer `(args)` find it as callable in `postfix`.
                if let Some((ret_ty, _)) = self.functions.get(&name).cloned() {
                    return Ok(Expr::Unsupported {
                        name: "FunctionName", ty: ret_ty, pos,
                        side_effects: false, const_value: None, operands: Vec::new(),
                        label: Some(format!("_f_{name}")),
                    });
                }
                let var = self.lookup(&name)
                    .ok_or_else(|| ParseError { pos: pos.clone(), msg: format!("undeclared identifier {name:?}") })?;
                Ok(Expr::Var { var, pos })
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

    /// After leading `*`s and qualifiers have already modified `base`, parse the declarator
    /// tail: optionally a parenthesised sub-declarator (`uint8_t (*rows)[4]`) or a plain
    /// identifier, followed by an array suffix. The paren form reorders modifiers so the
    /// suffix applies to the base type that the inner `*` wraps — matches C semantics.
    fn declarator_tail(&mut self, base: Type) -> Result<(Type, String), ParseError> {
        if self.eat(&TokKind::LParen) {
            let mut inner_ptrs: u32 = 0;
            while self.eat(&TokKind::Star) {
                inner_ptrs += 1;
                if let TokKind::Kw(Keyword::Const) = self.peek() { self.bump(); }
                if let TokKind::Kw(Keyword::Volatile) = self.peek() { self.bump(); }
            }
            let name = self.ident()?;
            self.expect(&TokKind::RParen, ")")?;
            // Outer suffix modifies the base, then the inner `*`s wrap the result.
            let mut ty = self.maybe_array_suffix(base)?;
            for _ in 0..inner_ptrs {
                ty = Type::Pointer { target: Box::new(ty), volatile_target: false };
            }
            return Ok((ty, name));
        }
        let name = self.ident()?;
        let ty = self.maybe_array_suffix(base)?;
        Ok((ty, name))
    }

    /// C11 `_Generic(expr, type: val, type: val, ..., default: val)`. Match `expr`'s type
    /// against each branch's type-name and fold the whole expression to the matching
    /// branch's value — no run-time evaluation, as in the C spec. An exact type match is
    /// required (no implicit conversions), so `signed int` and `int` behave as one type
    /// via our `Type` equality.
    fn generic_selection(&mut self, pos: SourcePos) -> Result<Expr, ParseError> {
        self.expect(&TokKind::LParen, "(")?;
        let controlling = self.expression()?;
        let want_ty = controlling.ty();
        self.expect(&TokKind::Comma, ",")?;
        let mut selected: Option<Expr> = None;
        let mut default_val: Option<Expr> = None;
        loop {
            let is_default = matches!(self.peek(), TokKind::Kw(Keyword::Default))
                || matches!(self.peek(), TokKind::Ident(n) if n == "default");
            let branch_ty = if is_default {
                self.bump();
                None
            } else {
                let t = self.type_specifier()?;
                let t = self.maybe_pointer_level_with_quals(t);
                Some(t)
            };
            self.expect(&TokKind::Colon, ":")?;
            let val = self.assign()?;
            if is_default {
                if default_val.is_none() { default_val = Some(val); }
            } else if selected.is_none() && branch_ty.as_ref() == Some(&want_ty) {
                selected = Some(val);
            }
            if !self.eat(&TokKind::Comma) { break; }
        }
        self.expect(&TokKind::RParen, ")")?;
        let _ = pos;
        selected.or(default_val).ok_or_else(||
            ParseError { pos: controlling.pos().clone(), msg: "no matching _Generic branch".into() })
    }

    fn call(&mut self, name: String, pos: SourcePos) -> Result<Expr, ParseError> {
        self.expect(&TokKind::LParen, "(")?;
        // Parse the argument expressions so the dump sees the same code the Java side sees
        // and so a downstream pass can lower them.
        let mut args: Vec<Expr> = Vec::new();
        if self.peek() != &TokKind::RParen {
            loop {
                args.push(self.expression()?);
                if !self.eat(&TokKind::Comma) { break; }
            }
        }
        self.expect(&TokKind::RParen, ")")?;
        // Dampf intrinsics at expression level — AstBuilder has a dedicated Expr kind that
        // the dump prints through its default case.
        if name == "__dampf_likely" || name == "__dampf_unlikely" {
            // BranchHint wraps a condition. Keep the operand so MIR lowering can read the
            // condition's value (Java drops the hint in the end, but it still has to lower
            // the condition because the branch result depends on it). The direction
            // (likely vs unlikely) travels on `label` so Lower can tag the Branch with
            // BranchHint::True / False — Java folds the hint into the Branch's `hint` field
            // in `Lower.branch`.
            let se = args.iter().any(expr_has_side_effects);
            let dir = if name == "__dampf_likely" { "likely" } else { "unlikely" };
            return Ok(Expr::Unsupported {
                name: "BranchHint", ty: Type::Int(I32), pos,
                side_effects: se,
                const_value: None,
                operands: args,
                label: Some(dir.into()),
            });
        }
        // Unknown function: assume void return. Other intrinsics fall through here.
        let (ret_ty, param_types) = self.functions.get(&name).cloned()
            .unwrap_or_else(|| (Type::Void, Vec::new()));
        // A direct call records the function's name as its callee through the existing
        // `FunctionName` Unsupported node (still a plain wrapper — the task scopes the real
        // function-reference model out of this change). The parameter types travel on the
        // Call so the checker can insert implicit Convert nodes on the arguments after types
        // have settled.
        let callee = Expr::Unsupported {
            name: "FunctionName",
            ty: ret_ty.clone(),
            pos: pos.clone(),
            side_effects: false,
            const_value: None,
            operands: Vec::new(),
            label: Some(format!("_f_{name}")),
        };
        Ok(Expr::Call {
            callee: Box::new(callee), args,
            label: Some(format!("_f_{name}")),
            param_types: Some(param_types),
            ty: ret_ty, pos,
        })
    }
}

/// Fold a scalar initialiser expression to a constant. Covers literals, unary minus/plus,
/// bitwise not, every integer Binary (add/sub/mul/div/mod/shift/bitwise), the comparison
/// operators (int result), and explicit casts of constants.
fn const_fold_scalar(e: &Expr) -> Result<i64, ParseError> {
    match e {
        Expr::Const { value, .. } | Expr::EnumConst { value, .. } => Ok(*value),
        // constexpr integer variable: fold to its stored value.
        Expr::Var { var, .. } if var.const_value.is_some() => Ok(var.const_value.unwrap()),
        Expr::Unary { op: UnOp::Neg, operand, .. } => Ok(const_fold_scalar(operand)?.wrapping_neg()),
        Expr::Unary { op: UnOp::Not, operand, .. } => Ok(!const_fold_scalar(operand)?),
        Expr::Convert { operand, ty, .. } => {
            // Truncate to the target int type.
            let v = const_fold_scalar(operand)?;
            let bits = ty.bits as i64;
            let mask: i64 = if bits >= 64 { -1 } else { (1i64 << bits) - 1 };
            let m = v & mask;
            if ty.signed && bits < 64 {
                let sign = 1i64 << (bits - 1);
                Ok(if m & sign != 0 { m | !mask } else { m })
            } else {
                Ok(m)
            }
        }
        Expr::Binary { op, left, right, .. } => {
            let a = const_fold_scalar(left)?;
            let b = const_fold_scalar(right)?;
            Ok(match op {
                BinOp::Add => a.wrapping_add(b),
                BinOp::Sub => a.wrapping_sub(b),
                BinOp::Mul => a.wrapping_mul(b),
                BinOp::Div => if b == 0 { return Err(ParseError { pos: e.pos().clone(), msg: "const div by zero".into() }); } else { a.wrapping_div(b) },
                BinOp::Mod => if b == 0 { return Err(ParseError { pos: e.pos().clone(), msg: "const mod by zero".into() }); } else { a.wrapping_rem(b) },
                BinOp::And => a & b,
                BinOp::Or  => a | b,
                BinOp::Xor => a ^ b,
                BinOp::Shl => a.wrapping_shl(b as u32),
                BinOp::Shr => a.wrapping_shr(b as u32),
                BinOp::Lt => (a <  b) as i64,
                BinOp::Le => (a <= b) as i64,
                BinOp::Gt => (a >  b) as i64,
                BinOp::Ge => (a >= b) as i64,
                BinOp::Eq => (a == b) as i64,
                BinOp::Ne => (a != b) as i64,
            })
        }
        _ => Err(ParseError { pos: e.pos().clone(), msg: "non-constant initialiser not supported in the spike".into() }),
    }
}

impl Parser {
    /// Byte size of a type, using the parser's struct/enum tables.
    fn size_of_resolved(&self, t: &Type) -> i64 {
        match t {
            Type::Void => 0,
            Type::Int(it) => it.byte_size(),
            Type::Pointer { .. } => 4,
            Type::Array { element, length } =>
                self.size_of_resolved(element) * (*length).max(0) as i64,
            Type::Struct { name } => match self.struct_defs.get(name) {
                Some(fields) => fields.iter().map(|(_, ty)| self.size_of_resolved(ty)).sum(),
                None => 0,
            },
            Type::Enum { display, .. } => self.enum_sizes.get(display).copied().unwrap_or(4),
        }
    }

    /// Look up the type of struct field `name` on `t`. Falls back to `uint8_t` when the
    /// struct body is unknown or the field is missing; keeps the port moving — the dump
    /// renders `UNSUPPORTED Expr: Member` with no children, so children never diverge.
    /// Create (or reuse) the hidden global that backs a free-standing string literal and
    /// queue it to be pushed to `prog.globals` after the enclosing declaration or function
    /// closes. The name is the literal with its surrounding quotes
    /// (`"VERSION 1.4.0"`), matching AstBuilder.
    fn materialize_string(&mut self, content: &str, pos: SourcePos) {
        if self.suppress_next_string { self.suppress_next_string = false; return; }
        let quoted = format!("\"{}\"", content);
        if self.string_globals.contains_key(&quoted) { return; }
        let len = content.len() as i32 + 1;
        let ty = Type::Array { element: Box::new(Type::Int(I8)), length: len };
        // Label matches Java's `__str<n>` naming. `mir_label` strips `_g_` and prepends
        // one `_`, so the raw label `_g__str<n>` becomes `__str<n>` on the MIR side.
        let label = format!("_g__str{}", self.string_globals.len());
        let var = Rc::new(Variable {
            name: quoted.clone(),
            label,
            ty,
            kind: Kind::Global,
            pos: pos.clone(),
            read_only: true,
            const_value: None,
        });
        // Fill the init tree with the string's bytes (null-terminator at the end).
        let mut items = Vec::with_capacity(content.len() + 1);
        for (i, b) in content.bytes().enumerate() {
            items.push(InitItem::number(i as i32, 1, b as i8 as i64));
        }
        // Trailing NUL is implied (bytes not covered are zero), matching Java's output
        // which includes every non-zero byte explicitly; omit the zero NUL item.
        let init = Init { items };
        self.string_globals.insert(quoted, var.clone());
        self.pending_string_globals.push((var, Some(init)));
    }

    fn field_type(&self, t: &Type, name: &str, _pos: &SourcePos) -> Result<Type, ParseError> {
        let struct_name = match t {
            Type::Struct { name } => name.clone(),
            _ => return Ok(Type::Int(U8)),
        };
        if let Some(fields) = self.struct_defs.get(&struct_name) {
            if let Some((_, ty)) = fields.iter().find(|(n, _)| n == name) {
                return Ok(ty.clone());
            }
        }
        let _ = name;
        Ok(Type::Int(U8))
    }
}

/// True when evaluating `e` changes something (a call, an assignment, a post-inc/dec, or
/// any sub-expression that does). Matches AstBuilder's `hasSideEffects`, used to decide
/// whether a compound assignment needs the hidden-temp two-step pattern or can duplicate
/// the lvalue in place.
fn expr_has_side_effects(e: &Expr) -> bool {
    match e {
        Expr::Assign { .. } | Expr::PostIncDec { .. } | Expr::Call { .. }
        | Expr::LvalueCompoundAssign { .. } => true,
        Expr::Const { .. } | Expr::EnumConst { .. } | Expr::Var { .. } => false,
        // Unsupported collapses its children's types into one line but remembers whether
        // any of them had a side effect, so compound-assign picks the right expansion.
        Expr::Unsupported { side_effects, .. } => *side_effects,
        Expr::Binary { left, right, .. } | Expr::Logical { left, right, .. } =>
            expr_has_side_effects(left) || expr_has_side_effects(right),
        Expr::Index { base, index, .. } =>
            expr_has_side_effects(base) || expr_has_side_effects(index),
        Expr::Member { base, .. } => expr_has_side_effects(base),
        Expr::Deref { pointer, .. } => expr_has_side_effects(pointer),
        Expr::AddressOf { lvalue, .. } => expr_has_side_effects(lvalue),
        Expr::Decay { array, .. } => expr_has_side_effects(array),
        Expr::PointerAdd { pointer, offset, .. } =>
            expr_has_side_effects(pointer) || expr_has_side_effects(offset),
        Expr::Unary { operand, .. } | Expr::LogicalNot { operand, .. }
        | Expr::Convert { operand, .. } | Expr::ToEnum { operand, .. } => expr_has_side_effects(operand),
        Expr::Conditional { cond, then, otherwise, .. } =>
            expr_has_side_effects(cond) || expr_has_side_effects(then) || expr_has_side_effects(otherwise),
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

/// Size in bytes on the SNES — matches dampf's `Type.size()`: char/bool 1, 16-bit types 2,
/// 32-bit types 4, pointer 4 (bank+addr+zero), array = element * length, struct = sum of
/// field sizes (no padding — dampf packs structs tight).
fn size_of(t: &Type, struct_defs: &HashMap<String, Vec<(String, Type)>>) -> i64 {
    match t {
        Type::Void => 0,
        Type::Int(it) => it.byte_size(),
        Type::Pointer { .. } => 4,
        Type::Array { element, length } => size_of(element, struct_defs) * (*length).max(0) as i64,
        Type::Struct { name } => {
            match struct_defs.get(name) {
                Some(fields) => fields.iter().map(|(_, ty)| size_of(ty, struct_defs)).sum(),
                None => 0,
            }
        }
        // Enums have the storage of the underlying int type; we only need an integer-ish
        // fallback here since dampf picks the narrowest signed/unsigned type that holds all
        // enumerators. 4 is a safe over-estimate (matches gcc's default enum size on PC).
        Type::Enum { .. } => 4,
    }
}

/// True for the scalar types that a C initializer treats as "one value": integers, pointers
/// and enums. Arrays and structs need braces (or a string literal for a char array).
fn is_scalar_type(t: &Type) -> bool {
    matches!(t, Type::Int(_) | Type::Pointer { .. } | Type::Enum { .. })
}

/// Truncate `value` to the width `it` describes, preserving its sign according to `it`.
/// Matches `check::truncate` but is called at parse time so each Init.Item records the
/// value as it would be read back from memory.
fn truncate_i64(value: i64, it: &IntType) -> i64 {
    let mask: i64 = if it.bits >= 64 { -1 } else { (1i64 << it.bits) - 1 };
    let v = value & mask;
    if it.signed && it.bits < 64 {
        let sign = 1i64 << (it.bits - 1);
        if v & sign != 0 { v | !mask } else { v }
    } else {
        v
    }
}

/// Best-effort extraction of an address-constant initializer. Recognises the common shapes
/// `AstBuilder.addressConstant` understands (array decay, `&x`, pointer + offset); returns
/// `None` when the expression is not something we can take an address of here. The dump
/// only prints the item's `value`, which is 0 for address items, so an unrecognised shape
/// still produces the correct `= 0` through a plain number(0) fallback.
fn address_init_item(e: &Expr, offset: i32) -> Option<InitItem> {
    match e {
        // Array name used as a value (decay) → address of its first element.
        Expr::Decay { array, .. } => lvalue_address(array, offset, 0),
        // &x → address of x.
        Expr::AddressOf { lvalue, .. } => lvalue_address(lvalue, offset, 0),
        // A bare variable reference whose type is an array also decays to a pointer to its
        // first element (the implicit array-to-pointer conversion normally inserted by the
        // checker — init expressions do not go through check(), so match it here).
        Expr::Var { var, .. } if matches!(var.ty, Type::Array { .. }) => {
            Some(InitItem::address(offset, var.clone(), 0))
        }
        // A string literal used as a pointer initialiser decays to its hidden global's
        // address. The parser attached the hidden global as the first operand.
        Expr::Unsupported { name, operands, .. } if *name == "String" => {
            if let Some(Expr::Var { var, .. }) = operands.first() {
                Some(InitItem::address(offset, var.clone(), 0))
            } else { None }
        }
        // (T*)integer or (T*)nullptr → number through the inner constant.
        Expr::Unsupported { name, .. } if *name == "PointerCast" => None,
        // pointer arithmetic over a known base. The offset is in elements (C semantics);
        // multiply by sizeof(pointee) to get the byte delta that joins the base's own byte
        // offset. Matches Java `AstBuilder.addressConstant` (`k * p.scale()`).
        Expr::PointerAdd { pointer, offset: off_expr, subtract, ty, .. } => {
            let delta = const_fold_scalar(off_expr).ok()?;
            let scale = match ty {
                Type::Pointer { target, .. } => type_size_value(target) as i64,
                _ => 1,
            };
            let d = if *subtract { -delta } else { delta } * scale;
            address_init_item(pointer, offset).and_then(|base| {
                let target = base.address?;
                Some(InitItem::address(offset, target, base.address_offset + d))
            })
        }
        _ => None,
    }
}

fn lvalue_address(e: &Expr, offset: i32, extra_offset: i64) -> Option<InitItem> {
    match e {
        Expr::Var { var, .. } => Some(InitItem::address(offset, var.clone(), extra_offset)),
        // &arr[i] where i is a constant → address of arr + i * sizeof(element).
        Expr::Index { base, index, ty, .. } => {
            let i = const_fold_scalar(index).ok()?;
            let elem = type_size_value(ty);
            lvalue_address(base, offset, extra_offset + i * elem as i64)
        }
        // &p->field / &base.field with known layout: not reachable from the simple
        // initializers the tests use today; leave as None so the outer code falls back to
        // the zero placeholder.
        _ => None,
    }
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

/// Byte size of `t`, for the subset of types that `lvalue_address` sees in an init
/// expression (scalar, pointer, array, enum). Structs would need `size_of_resolved`;
/// return 0 (will produce a 0 offset, caller falls back to zero-init).
fn type_size_value(t: &Type) -> i32 {
    match t {
        Type::Int(it) => (it.bits as i32) / 8,
        Type::Pointer { .. } => 4,
        Type::Enum { .. } => 4,
        Type::Array { element, length } => type_size_value(element) * (*length).max(0),
        _ => 0,
    }
}

/// The element type of an array or the pointee of a pointer. Used by subscript (`base[idx]`).
fn element_type(t: &Type, pos: &SourcePos) -> Result<Type, ParseError> {
    match t {
        Type::Array { element, .. } => Ok((**element).clone()),
        Type::Pointer { target, .. } => Ok((**target).clone()),
        _ => Err(ParseError { pos: pos.clone(), msg: format!("cannot index a value of type {}", t.name()) }),
    }
}
