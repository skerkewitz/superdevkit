//! Hand-written C lexer. Covers the subset the spike needs: integer and char literals,
//! identifiers, keywords from the subset, punctuators and operators.
//!
//! Not yet: string literals, floating literals, universal character names, wide/UTF literals.

use crate::source::SourcePos;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum TokKind {
    // Literals
    IntLit(u64, IntSuffix),
    CharLit(u32), // unicode scalar; char constants are int in C
    StringLit(String),
    // Identifiers and keywords
    Ident(String),
    Kw(Keyword),
    // Punctuators and operators
    LBrace,
    RBrace,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Semi,
    Comma,
    Dot,
    Arrow,
    Question,
    Colon,
    Ellipsis,
    // Assignment
    Assign,
    PlusAssign,
    MinusAssign,
    StarAssign,
    SlashAssign,
    PercentAssign,
    AmpAssign,
    PipeAssign,
    CaretAssign,
    ShlAssign,
    ShrAssign,
    // Arithmetic
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Inc,
    Dec,
    // Bitwise
    Amp,
    Pipe,
    Caret,
    Tilde,
    Shl,
    Shr,
    // Logical
    AndAnd,
    OrOr,
    Bang,
    // Comparison
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    // End of file
    Eof,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IntSuffix {
    None,
    U,
    L,
    UL,
    LL,
    ULL,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyword {
    Void,
    Char,
    Int,
    Short,
    Long,
    Signed,
    Unsigned,
    Const,
    Volatile,
    Static,
    Extern,
    Typedef,
    Struct,
    Union,
    Enum,
    If,
    Else,
    While,
    Do,
    For,
    Switch,
    Case,
    Default,
    Break,
    Continue,
    Return,
    Sizeof,
}

fn keyword(s: &str) -> Option<Keyword> {
    use Keyword::*;
    Some(match s {
        "void" => Void,
        "char" => Char,
        "int" => Int,
        "short" => Short,
        "long" => Long,
        "signed" => Signed,
        "unsigned" => Unsigned,
        "const" => Const,
        "volatile" => Volatile,
        "static" => Static,
        "extern" => Extern,
        "typedef" => Typedef,
        "struct" => Struct,
        "union" => Union,
        "enum" => Enum,
        "if" => If,
        "else" => Else,
        "while" => While,
        "do" => Do,
        "for" => For,
        "switch" => Switch,
        "case" => Case,
        "default" => Default,
        "break" => Break,
        "continue" => Continue,
        "return" => Return,
        "sizeof" => Sizeof,
        _ => return None,
    })
}

#[derive(Clone, Debug)]
pub struct Tok {
    pub kind: TokKind,
    pub pos: SourcePos,
}

#[derive(Debug)]
pub struct LexError {
    pub pos: SourcePos,
    pub msg: String,
}

pub fn lex(src: &str, file: Rc<String>) -> Result<Vec<Tok>, LexError> {
    // Macros are discovered during lex — `#define` adds, `#include` inlines a header's
    // tokens (and its #defines, carried in `macros`). An include-once set stops repeated
    // inclusions and lets standard `#ifndef X / #define X / #endif` guards work naturally:
    // on first inclusion X isn't defined yet, so the body runs and defines X; a later
    // `#include` of the same header is skipped outright. Positions of tokens from an
    // included header point to the header file; the main source's line/col numbers stay
    // faithful (they anchor anonymous-struct names).
    let mut macros: HashMap<String, Macro> = HashMap::new();
    macros.insert("__DAMPF__".into(), Macro {
        is_function_like: false, params: Vec::new(), body: "1".into(),
    });
    let mut included: std::collections::HashSet<String> = std::collections::HashSet::new();
    let source_file: String = (*file).clone();
    let mut out = Vec::new();
    lex_with_macros(src, file, &source_file, &mut macros, &mut included, &mut out, 0)?;
    Ok(out)
}

// Header macro collection and typedef pre-scanning are gone: `lex_with_macros` now inlines
// `#include`d header bodies directly, so typedefs and function definitions from headers
// become part of the token stream and macros accumulate in the shared `HashMap` as the
// lexer walks them.

/// Apply preprocessor `##` token pasting: wherever `##` appears (with optional whitespace
/// on either side), the two surrounding tokens are joined. Text-level approximation —
/// good enough for `f##n` style identifier construction.
fn apply_paste(s: &str) -> String {
    // Find every `##` and remove the surrounding whitespace, repeatedly.
    let mut out = s.to_string();
    while let Some(pos) = out.find("##") {
        // Trim whitespace to the left of `pos`.
        let mut l = pos;
        while l > 0 && out.as_bytes()[l - 1].is_ascii_whitespace() { l -= 1; }
        // Trim whitespace to the right of `pos + 2`.
        let mut r = pos + 2;
        while r < out.len() && out.as_bytes()[r].is_ascii_whitespace() { r += 1; }
        out.replace_range(l..r, "");
    }
    out
}

/// Evaluate a `#if` / `#elif` controlling expression against `map`'s current defines.
/// Returns `Some(value)` when evaluable, `None` otherwise. Supports integer literals in
/// decimal / hex / octal with optional `u`/`l` suffixes, `defined NAME` / `defined(NAME)`,
/// identifier lookup (undefined names are 0 per the standard), the full set of boolean
/// comparisons and bitwise/arithmetic operators, unary `! - ~ +`, parens and the ternary
/// `? :`.
fn eval_if_expr(src: &str, map: &HashMap<String, Macro>) -> Option<i64> {
    let toks = tokenize_pp_expr(src)?;
    let mut p = PpParser { toks, i: 0, map };
    let v = p.ternary()?;
    if p.i == p.toks.len() { Some(v) } else { None }
}

#[derive(Clone, Debug)]
enum PpTok {
    Num(i64),
    Ident(String),
    Op(&'static str),
    LParen,
    RParen,
}

fn tokenize_pp_expr(src: &str) -> Option<Vec<PpTok>> {
    let b = src.as_bytes();
    let mut i = 0;
    let mut out: Vec<PpTok> = Vec::new();
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() { i += 1; continue; }
        if c == b'(' { out.push(PpTok::LParen); i += 1; continue; }
        if c == b')' { out.push(PpTok::RParen); i += 1; continue; }
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') { i += 1; }
            out.push(PpTok::Ident(std::str::from_utf8(&b[start..i]).ok()?.to_string()));
            continue;
        }
        if c.is_ascii_digit() {
            let (radix, prefix) = if c == b'0' && i + 1 < b.len() && (b[i + 1] == b'x' || b[i + 1] == b'X') {
                (16, 2)
            } else if c == b'0' && i + 1 < b.len() && b[i + 1].is_ascii_digit() {
                (8, 1)
            } else { (10, 0) };
            i += prefix;
            let start = i;
            while i < b.len() && (b[i].is_ascii_hexdigit() || b[i] == b'\'') { i += 1; }
            let text = std::str::from_utf8(&b[start..i]).ok()?.replace('\'', "");
            while i < b.len() && (b[i] == b'u' || b[i] == b'U' || b[i] == b'l' || b[i] == b'L') { i += 1; }
            let v = if text.is_empty() { 0 } else { i64::from_str_radix(&text, radix).ok()? };
            out.push(PpTok::Num(v));
            continue;
        }
        // Multi-char operators first.
        let rest2 = if i + 1 < b.len() { &b[i..i + 2] } else { &[][..] };
        let two: Option<&'static str> = match rest2 {
            b"==" => Some("=="), b"!=" => Some("!="), b"<=" => Some("<="), b">=" => Some(">="),
            b"<<" => Some("<<"), b">>" => Some(">>"),
            b"&&" => Some("&&"), b"||" => Some("||"),
            _ => None,
        };
        if let Some(op) = two { out.push(PpTok::Op(op)); i += 2; continue; }
        let op: Option<&'static str> = match c {
            b'!' => Some("!"), b'~' => Some("~"),
            b'+' => Some("+"), b'-' => Some("-"), b'*' => Some("*"),
            b'/' => Some("/"), b'%' => Some("%"),
            b'<' => Some("<"), b'>' => Some(">"),
            b'&' => Some("&"), b'|' => Some("|"), b'^' => Some("^"),
            b'?' => Some("?"), b':' => Some(":"),
            _ => None,
        };
        if let Some(op) = op { out.push(PpTok::Op(op)); i += 1; continue; }
        return None;
    }
    Some(out)
}

struct PpParser<'a> {
    toks: Vec<PpTok>,
    i: usize,
    map: &'a HashMap<String, Macro>,
}

impl<'a> PpParser<'a> {
    fn peek(&self) -> Option<&PpTok> { self.toks.get(self.i) }
    fn bump(&mut self) -> Option<PpTok> { let t = self.toks.get(self.i).cloned(); self.i += 1; t }
    fn eat_op(&mut self, op: &str) -> bool {
        if matches!(self.peek(), Some(PpTok::Op(o)) if *o == op) { self.i += 1; true } else { false }
    }
    fn ternary(&mut self) -> Option<i64> {
        let c = self.log_or()?;
        if self.eat_op("?") {
            let t = self.ternary()?;
            if !self.eat_op(":") { return None; }
            let e = self.ternary()?;
            Some(if c != 0 { t } else { e })
        } else { Some(c) }
    }
    fn log_or(&mut self) -> Option<i64> {
        let mut v = self.log_and()?;
        while self.eat_op("||") {
            let r = self.log_and()?;
            v = ((v != 0) || (r != 0)) as i64;
        }
        Some(v)
    }
    fn log_and(&mut self) -> Option<i64> {
        let mut v = self.bit_or()?;
        while self.eat_op("&&") {
            let r = self.bit_or()?;
            v = ((v != 0) && (r != 0)) as i64;
        }
        Some(v)
    }
    fn bit_or(&mut self)  -> Option<i64> { self.left(&[("|", |a, b| a | b)], Self::bit_xor) }
    fn bit_xor(&mut self) -> Option<i64> { self.left(&[("^", |a, b| a ^ b)], Self::bit_and) }
    fn bit_and(&mut self) -> Option<i64> { self.left(&[("&", |a, b| a & b)], Self::eq) }
    fn eq(&mut self) -> Option<i64> {
        self.left(&[("==", |a, b| (a == b) as i64), ("!=", |a, b| (a != b) as i64)], Self::rel)
    }
    fn rel(&mut self) -> Option<i64> {
        self.left(&[
            ("<=", |a, b| (a <= b) as i64), (">=", |a, b| (a >= b) as i64),
            ("<",  |a, b| (a <  b) as i64), (">",  |a, b| (a >  b) as i64),
        ], Self::shift)
    }
    fn shift(&mut self) -> Option<i64> {
        self.left(&[("<<", |a, b| a.wrapping_shl(b as u32)), (">>", |a, b| a.wrapping_shr(b as u32))], Self::add)
    }
    fn add(&mut self) -> Option<i64> {
        self.left(&[("+", |a, b| a.wrapping_add(b)), ("-", |a, b| a.wrapping_sub(b))], Self::mul)
    }
    fn mul(&mut self) -> Option<i64> {
        self.left(&[
            ("*", |a, b| a.wrapping_mul(b)),
            ("/", |a, b| if b == 0 { 0 } else { a.wrapping_div(b) }),
            ("%", |a, b| if b == 0 { 0 } else { a.wrapping_rem(b) }),
        ], Self::unary)
    }
    fn left(&mut self, ops: &[(&str, fn(i64, i64) -> i64)], next: fn(&mut Self) -> Option<i64>) -> Option<i64> {
        let mut v = next(self)?;
        loop {
            let matched = ops.iter().find(|(name, _)| matches!(self.peek(), Some(PpTok::Op(o)) if *o == *name)).map(|(_, f)| *f);
            match matched {
                None => return Some(v),
                Some(f) => { self.i += 1; let r = next(self)?; v = f(v, r); }
            }
        }
    }
    fn unary(&mut self) -> Option<i64> {
        if self.eat_op("!") { return Some((self.unary()? == 0) as i64); }
        if self.eat_op("~") { return Some(!self.unary()?); }
        if self.eat_op("-") { return Some(self.unary()?.wrapping_neg()); }
        if self.eat_op("+") { return self.unary(); }
        self.primary()
    }
    fn primary(&mut self) -> Option<i64> {
        match self.bump()? {
            PpTok::Num(n) => Some(n),
            PpTok::LParen => {
                let v = self.ternary()?;
                if matches!(self.bump(), Some(PpTok::RParen)) { Some(v) } else { None }
            }
            PpTok::Ident(name) if name == "defined" => {
                let want_paren = matches!(self.peek(), Some(PpTok::LParen));
                if want_paren { self.i += 1; }
                let name = match self.bump()? {
                    PpTok::Ident(n) => n,
                    _ => return None,
                };
                if want_paren && !matches!(self.bump(), Some(PpTok::RParen)) { return None; }
                Some(self.map.contains_key(&name) as i64)
            }
            PpTok::Ident(name) => {
                // Expand a macro whose body parses as an expression; otherwise an
                // undefined identifier is 0 per the standard.
                match self.map.get(&name) {
                    Some(m) if !m.is_function_like => {
                        eval_if_expr(&m.body, self.map).or(Some(0))
                    }
                    _ => Some(0),
                }
            }
            _ => None,
        }
    }
}

/// Replace every whole-word occurrence of `needle` in `s` with `replacement`. A whole word
/// is one bounded by non-identifier characters (or string edges). Simpler than full tokenisation
/// but good enough for the `#define F(a, b) body` substitutions in dampf's headers.
fn replace_whole_word(s: &str, needle: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let is_ident_start = b.is_ascii_alphabetic() || b == b'_';
        if is_ident_start {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') { i += 1; }
            let word = &s[start..i];
            if word == needle {
                out.push_str(replacement);
            } else {
                out.push_str(word);
            }
        } else {
            out.push(b as char);
            i += 1;
        }
    }
    out
}

/// Parse `#include` payload: `<name>` or `"name"`. Returns the bare header name.
fn parse_header_name(s: &str) -> Option<&str> {
    let s = s.trim();
    if let Some(r) = s.strip_prefix('<') { r.strip_suffix('>') }
    else if let Some(r) = s.strip_prefix('"') { r.strip_suffix('"') }
    else { None }
}

/// Find `name` on disk. Searches dampf's own include tree
/// (`compiler/src/main/resources/dampf/include/` or its `build/` copy) and sdevkit's game
/// headers in `lib/include/`, climbing out from `source_file`'s directory; falls back to a
/// path next to the source file. Returns None if none exists.
fn resolve_header(name: &str, source_file: &str) -> Option<std::path::PathBuf> {
    use std::path::{Path, PathBuf};
    let mut p = Path::new(source_file).parent();
    while let Some(dir) = p {
        for candidate in &[
            "compiler/src/main/resources/dampf/include",
            "compiler/build/resources/main/dampf/include",
            "lib/include",
        ] {
            let probe: PathBuf = dir.join(candidate).join(name);
            if probe.is_file() { return Some(probe); }
        }
        p = dir.parent();
    }
    if let Some(dir) = Path::new(source_file).parent() {
        let probe = dir.join(name);
        if probe.is_file() { return Some(probe); }
    }
    None
}

/// Parse the body of a `#define` line and store into `macros`. Handles both object-like
/// and function-like macros. First-definition-wins across `#if` guards.
fn parse_and_store_define(body: &str, macros: &mut HashMap<String, Macro>) {
    let body = body.trim_start();
    let name_end = body.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(body.len());
    if name_end == 0 { return; }
    let name = &body[..name_end];
    let rest = &body[name_end..];
    if rest.starts_with('(') {
        if let Some(close) = rest.find(')') {
            let params_str = &rest[1..close];
            let params: Vec<String> = if params_str.trim().is_empty() {
                Vec::new()
            } else {
                params_str.split(',').map(|s| s.trim().to_string()).collect()
            };
            let body = rest[close + 1..].trim().to_string();
            macros.entry(name.to_string())
                .or_insert(Macro { is_function_like: true, params, body });
        }
        return;
    }
    let value = rest.trim();
    if !value.is_empty() {
        macros.entry(name.to_string())
            .or_insert(Macro { is_function_like: false, params: Vec::new(), body: value.to_string() });
    }
}

/// Macro definition. `params` is empty for an object-like macro (`#define N 5`); non-empty
/// for a function-like macro (`#define F(a, b) ...`).
#[derive(Clone, Debug)]
pub struct Macro {
    pub is_function_like: bool,
    pub params: Vec<String>,
    pub body: String,
}

fn collect_macros(src: &str) -> HashMap<String, Macro> {
    let mut map: HashMap<String, Macro> = HashMap::new();
    collect_macros_into(src, &mut map);
    map
}

fn collect_macros_into(src: &str, map: &mut HashMap<String, Macro>) {
    // Join lines spliced with `\<newline>` so a multi-line #define reads as one.
    let joined: String = {
        let mut out = String::with_capacity(src.len());
        let b = src.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'\\' && i + 1 < b.len() && (b[i + 1] == b'\n' || b[i + 1] == b'\r') {
                i += 1;
                if b[i] == b'\r' && i + 1 < b.len() && b[i + 1] == b'\n' { i += 1; }
                i += 1;
                out.push(' ');
                continue;
            }
            out.push(b[i] as char);
            i += 1;
        }
        out
    };
    // Lightweight #if/#ifdef/#ifndef/#else/#elif/#endif tracker. `skip_stack` records, for
    // each nested conditional, whether we are currently inside a branch whose condition was
    // false (and so lines inside it should be skipped). Conditions we cannot evaluate
    // without a real preprocessor (`#if <expr>`) are treated as unknown — we still process
    // the first branch only, matching the first-definition-wins behaviour.
    let mut skip_stack: Vec<bool> = Vec::new();
    let mut taken_stack: Vec<bool> = Vec::new();
    for line in joined.lines() {
        let s = line.trim_start();
        if !s.starts_with("#") { continue; }
        let rest = s[1..].trim_start();
        // Conditional directives that change `skip_stack`.
        if let Some(name) = rest.strip_prefix("ifdef").map(str::trim_start) {
            let cond = map.contains_key(name.trim());
            let outer_skipping = *skip_stack.last().unwrap_or(&false);
            skip_stack.push(outer_skipping || !cond);
            taken_stack.push(!outer_skipping && cond);
            continue;
        }
        if let Some(name) = rest.strip_prefix("ifndef").map(str::trim_start) {
            let cond = !map.contains_key(name.trim());
            let outer_skipping = *skip_stack.last().unwrap_or(&false);
            skip_stack.push(outer_skipping || !cond);
            taken_stack.push(!outer_skipping && cond);
            continue;
        }
        if let Some(expr) = rest.strip_prefix("if ").or_else(|| if rest == "if" { Some("") } else { None }) {
            let outer_skipping = *skip_stack.last().unwrap_or(&false);
            let cond = eval_if_expr(expr, map).unwrap_or(0) != 0;
            skip_stack.push(outer_skipping || !cond);
            taken_stack.push(!outer_skipping && cond);
            continue;
        }
        if rest.starts_with("else") {
            let outer_skipping = if skip_stack.len() >= 2 { skip_stack[skip_stack.len() - 2] } else { false };
            if let Some(&taken_prev) = taken_stack.last() {
                let new_skip = outer_skipping || taken_prev;
                if let Some(skip) = skip_stack.last_mut() { *skip = new_skip; }
                if let Some(taken) = taken_stack.last_mut() { *taken = *taken || !new_skip; }
            }
            continue;
        }
        if let Some(expr) = rest.strip_prefix("elif") {
            // Evaluate the condition only if no previous branch has been taken; otherwise
            // leave the arm skipped.
            let outer_skipping = if skip_stack.len() >= 2 { skip_stack[skip_stack.len() - 2] } else { false };
            let taken_prev = *taken_stack.last().unwrap_or(&false);
            let cond = if !taken_prev && !outer_skipping {
                eval_if_expr(expr, map).unwrap_or(0) != 0
            } else { false };
            if let Some(skip) = skip_stack.last_mut() { *skip = outer_skipping || taken_prev || !cond; }
            if let Some(taken) = taken_stack.last_mut() { *taken = *taken || cond; }
            continue;
        }
        if rest.starts_with("endif") {
            skip_stack.pop();
            taken_stack.pop();
            continue;
        }
        if *skip_stack.last().unwrap_or(&false) { continue; }
        if let Some(body) = rest.strip_prefix("define") {
            let body = body.trim_start();
            let name_end = body.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(body.len());
            if name_end == 0 { continue; }
            let name = &body[..name_end];
            let rest = &body[name_end..];
            // Function-like: `#define F(a, b, c) body`. The `(` must touch the name (no
            // space); otherwise it's an object-like macro whose body starts with a `(`.
            if rest.starts_with('(') {
                if let Some(close) = rest.find(')') {
                    let params_str = &rest[1..close];
                    let params: Vec<String> = if params_str.trim().is_empty() {
                        Vec::new()
                    } else {
                        params_str.split(',').map(|s| s.trim().to_string()).collect()
                    };
                    let body = rest[close + 1..].trim().to_string();
                    // First definition wins — dampf's headers redefine macros under `#if`
                    // guards that we do not interpret.
                    map.entry(name.to_string()).or_insert(Macro {
                        is_function_like: true, params, body,
                    });
                }
                continue;
            }
            let value = rest.trim();
            if !value.is_empty() {
                map.entry(name.to_string())
                    .or_insert(Macro {
                        is_function_like: false,
                        params: Vec::new(),
                        body: value.to_string(),
                    });
            }
        }
    }
}

/// Track `#if`/`#elif` state during the main lex pass so code inside a branch whose
/// condition is false (or skipped because a prior branch was taken) is not tokenised.
#[derive(Default)]
struct CondState {
    /// For each nesting level, true when the current branch's body should be skipped.
    skip_stack: Vec<bool>,
    /// For each nesting level, true when some arm of this `#if`-chain has already been
    /// taken; a later `#elif` or `#else` then gets skipped.
    taken_stack: Vec<bool>,
}

impl CondState {
    fn skipping(&self) -> bool { *self.skip_stack.last().unwrap_or(&false) }

    fn on_if(&mut self, cond: bool) {
        let outer = self.skipping();
        self.skip_stack.push(outer || !cond);
        self.taken_stack.push(!outer && cond);
    }

    fn on_else(&mut self) {
        let outer = if self.skip_stack.len() >= 2 { self.skip_stack[self.skip_stack.len() - 2] } else { false };
        if let Some(&taken_prev) = self.taken_stack.last() {
            let new_skip = outer || taken_prev;
            if let Some(s) = self.skip_stack.last_mut() { *s = new_skip; }
            if let Some(t) = self.taken_stack.last_mut() { *t = *t || !new_skip; }
        }
    }

    fn on_elif(&mut self, cond: bool) {
        let outer = if self.skip_stack.len() >= 2 { self.skip_stack[self.skip_stack.len() - 2] } else { false };
        let taken_prev = *self.taken_stack.last().unwrap_or(&false);
        let take = cond && !taken_prev && !outer;
        if let Some(s) = self.skip_stack.last_mut() { *s = outer || taken_prev || !cond; }
        if let Some(t) = self.taken_stack.last_mut() { *t = *t || take; }
    }

    fn on_endif(&mut self) {
        self.skip_stack.pop();
        self.taken_stack.pop();
    }
}

fn lex_with_macros(
    src: &str,
    file: Rc<String>,
    source_file: &str,
    macros: &mut HashMap<String, Macro>,
    included: &mut std::collections::HashSet<String>,
    out: &mut Vec<Tok>,
    depth: u32,
) -> Result<(), LexError> {
    if depth > 16 {
        return Err(LexError {
            pos: SourcePos::new(file, 0, 0),
            msg: "macro expansion depth limit".into(),
        });
    }
    let bytes = src.as_bytes();
    let mut i = 0;
    let mut line: u32 = 1;
    let mut col: u32 = 1;

    let step = |i: &mut usize, line: &mut u32, col: &mut u32| {
        if bytes[*i] == b'\n' {
            *line += 1;
            *col = 1;
        } else {
            *col += 1;
        }
        *i += 1;
    };

    let mut cond = CondState::default();
    while i < bytes.len() {
        let c = bytes[i];
        // whitespace
        if c == b' ' || c == b'\t' || c == b'\r' || c == b'\n' {
            step(&mut i, &mut line, &mut col);
            continue;
        }
        // Line continuation: `\` followed by a newline joins the next line. Standard C
        // translation phase 2.
        if c == b'\\' && i + 1 < bytes.len() && (bytes[i + 1] == b'\n' || bytes[i + 1] == b'\r') {
            step(&mut i, &mut line, &mut col);
            if i < bytes.len() && bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                step(&mut i, &mut line, &mut col);
            }
            if i < bytes.len() { step(&mut i, &mut line, &mut col); }
            continue;
        }
        // line comment
        if c == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                step(&mut i, &mut line, &mut col);
            }
            continue;
        }
        // block comment
        if c == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            let start = SourcePos::new(file.clone(), line, col);
            step(&mut i, &mut line, &mut col);
            step(&mut i, &mut line, &mut col);
            loop {
                if i + 1 >= bytes.len() {
                    return Err(LexError { pos: start, msg: "unterminated /* comment".into() });
                }
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    step(&mut i, &mut line, &mut col);
                    step(&mut i, &mut line, &mut col);
                    break;
                }
                step(&mut i, &mut line, &mut col);
            }
            continue;
        }
        // Preprocessor directive line: capture the content (following `\<newline>`
        // splices), update `#if`/`#elif`/`#else`/`#endif` state so later code in a
        // non-taken branch is skipped, then discard the line.
        if c == b'#' && col == 1 {
            let mut line_text = String::new();
            step(&mut i, &mut line, &mut col); // consume '#'
            while i < bytes.len() && bytes[i] != b'\n' {
                if bytes[i] == b'\\' && i + 1 < bytes.len() && (bytes[i + 1] == b'\n' || bytes[i + 1] == b'\r') {
                    step(&mut i, &mut line, &mut col);
                    if i < bytes.len() && bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                        step(&mut i, &mut line, &mut col);
                    }
                    if i < bytes.len() { step(&mut i, &mut line, &mut col); }
                    line_text.push(' ');
                    continue;
                }
                line_text.push(bytes[i] as char);
                step(&mut i, &mut line, &mut col);
            }
            let rest = line_text.trim_start();
            if let Some(name) = rest.strip_prefix("ifdef").map(str::trim) {
                cond.on_if(macros.contains_key(name));
            } else if let Some(name) = rest.strip_prefix("ifndef").map(str::trim) {
                cond.on_if(!macros.contains_key(name));
            } else if let Some(expr) = rest.strip_prefix("if ").or_else(|| if rest == "if" { Some("") } else { None }) {
                cond.on_if(eval_if_expr(expr, macros).unwrap_or(0) != 0);
            } else if let Some(expr) = rest.strip_prefix("elif") {
                cond.on_elif(eval_if_expr(expr, macros).unwrap_or(0) != 0);
            } else if rest.starts_with("else") {
                cond.on_else();
            } else if rest.starts_with("endif") {
                cond.on_endif();
            } else if !cond.skipping() {
                // Non-conditional directives are honoured only in a taken branch.
                if let Some(body) = rest.strip_prefix("define") {
                    parse_and_store_define(body, macros);
                } else if let Some(hdr) = rest.strip_prefix("include").map(str::trim) {
                    if let Some(name) = parse_header_name(hdr) {
                        if let Some(path) = resolve_header(name, source_file) {
                            let key = path.to_string_lossy().into_owned();
                            if !included.contains(&key) {
                                included.insert(key.clone());
                                if let Ok(content) = std::fs::read_to_string(&path) {
                                    let header_file = Rc::new(key.clone());
                                    lex_with_macros(&content, header_file, source_file, macros, included, out, depth + 1)?;
                                }
                            }
                        }
                    }
                } else if let Some(hdr) = rest.strip_prefix("embed").map(str::trim) {
                    // C23 `#embed "file"`: read the file's bytes and emit a
                    // comma-separated list of integer-constant tokens. File lookup
                    // uses the same search path as #include. Parameters (limit,
                    // prefix, suffix, if_empty) are not handled yet — the one
                    // test in the kit only uses the bare form.
                    if let Some(name) = parse_header_name(hdr) {
                        if let Some(path) = resolve_header(name, source_file) {
                            if let Ok(bytes) = std::fs::read(&path) {
                                let pos = SourcePos::new(file.clone(), line, col);
                                for (i, b) in bytes.iter().enumerate() {
                                    if i > 0 {
                                        out.push(Tok { kind: TokKind::Comma, pos: pos.clone() });
                                    }
                                    out.push(Tok {
                                        kind: TokKind::IntLit(*b as u64, IntSuffix::None),
                                        pos: pos.clone(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
            continue;
        }
        if cond.skipping() {
            step(&mut i, &mut line, &mut col);
            continue;
        }

        let pos = SourcePos::new(file.clone(), line, col);

        // identifier or keyword
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                step(&mut i, &mut line, &mut col);
            }
            let word = std::str::from_utf8(&bytes[start..i]).unwrap().to_string();
            let kind = match keyword(&word) {
                Some(kw) => TokKind::Kw(kw),
                None => {
                    // Clone the macro definition (if any) so we can mutably borrow `macros`
                    // for the recursive expansion call below.
                    let macro_def: Option<Macro> = macros.get(&word).cloned();
                    if let Some(m) = macro_def {
                        if m.is_function_like {
                            // Skip optional whitespace before `(`.
                            let saved_i = i;
                            let saved_line = line;
                            let saved_col = col;
                            while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
                                step(&mut i, &mut line, &mut col);
                            }
                            if i < bytes.len() && bytes[i] == b'(' {
                                step(&mut i, &mut line, &mut col);
                                // Collect args at paren depth 0; nested parens count.
                                let mut args: Vec<String> = Vec::new();
                                let mut cur = String::new();
                                let mut depth_p: i32 = 1;
                                while i < bytes.len() && depth_p > 0 {
                                    let ch = bytes[i];
                                    match ch {
                                        b'(' => { depth_p += 1; cur.push(ch as char); }
                                        b')' => {
                                            depth_p -= 1;
                                            if depth_p == 0 { break; }
                                            cur.push(ch as char);
                                        }
                                        b',' if depth_p == 1 => {
                                            args.push(cur.trim().to_string());
                                            cur.clear();
                                        }
                                        _ => { cur.push(ch as char); }
                                    }
                                    step(&mut i, &mut line, &mut col);
                                }
                                if i < bytes.len() { step(&mut i, &mut line, &mut col); }
                                if !cur.trim().is_empty() || !args.is_empty() {
                                    args.push(cur.trim().to_string());
                                }
                                // Substitute params with args in body (naive token-level
                                // substitution: replace whole-word matches). Afterwards,
                                // apply `##` token pasting: strip the `##` and the
                                // surrounding whitespace so the two tokens form one.
                                let mut body = m.body.clone();
                                for (p, a) in m.params.iter().zip(args.iter()) {
                                    body = replace_whole_word(&body, p, a);
                                }
                                body = apply_paste(&body);
                                let mut expanded: Vec<Tok> = Vec::new();
                                lex_with_macros(&body, file.clone(), source_file, macros, included, &mut expanded, depth + 1)?;
                                for t in expanded.into_iter() {
                                    out.push(Tok { kind: t.kind, pos: pos.clone() });
                                }
                                continue;
                            } else {
                                // No `(` followed the name: not an invocation, restore state
                                // and keep the Ident as-is.
                                i = saved_i;
                                line = saved_line;
                                col = saved_col;
                            }
                        } else {
                            // Object-like macro.
                            let body = m.body.clone();
                            let mut expanded: Vec<Tok> = Vec::new();
                            lex_with_macros(&body, file.clone(), source_file, macros, included, &mut expanded, depth + 1)?;
                            for t in expanded.into_iter() {
                                out.push(Tok { kind: t.kind, pos: pos.clone() });
                            }
                            continue;
                        }
                    }
                    TokKind::Ident(word)
                }
            };
            out.push(Tok { kind, pos });
            continue;
        }

        // integer literal
        if c.is_ascii_digit() {
            let start = i;
            let (radix, prefix_len) = if c == b'0' && i + 1 < bytes.len() && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X') {
                (16u32, 2)
            } else if c == b'0' && i + 1 < bytes.len() && (bytes[i + 1] == b'b' || bytes[i + 1] == b'B') {
                (2u32, 2)
            } else if c == b'0' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
                (8u32, 1)
            } else {
                (10u32, 0)
            };
            for _ in 0..prefix_len {
                step(&mut i, &mut line, &mut col);
            }
            let digits_start = i;
            while i < bytes.len() && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'\'') {
                // reject digits outside the radix
                let d = bytes[i];
                if d == b'\'' {
                    // C23 digit separator — just skip
                    step(&mut i, &mut line, &mut col);
                    continue;
                }
                let v = match d {
                    b'0'..=b'9' => (d - b'0') as u32,
                    b'a'..=b'f' => (d - b'a' + 10) as u32,
                    b'A'..=b'F' => (d - b'A' + 10) as u32,
                    _ => break,
                };
                if v >= radix {
                    if radix == 10 {
                        break;
                    }
                    return Err(LexError { pos, msg: format!("digit {} out of range for radix {}", d as char, radix) });
                }
                step(&mut i, &mut line, &mut col);
            }
            let text = std::str::from_utf8(&bytes[digits_start..i]).unwrap().replace('\'', "");
            let value = if text.is_empty() {
                // 0 alone
                0
            } else {
                u64::from_str_radix(&text, radix).map_err(|e| LexError { pos: pos.clone(), msg: format!("bad integer literal: {e}") })?
            };
            // suffix
            let suf_start = i;
            while i < bytes.len() && matches!(bytes[i], b'u' | b'U' | b'l' | b'L') {
                step(&mut i, &mut line, &mut col);
            }
            let suffix = {
                let s = std::str::from_utf8(&bytes[suf_start..i]).unwrap().to_ascii_uppercase();
                match s.as_str() {
                    "" => IntSuffix::None,
                    "U" => IntSuffix::U,
                    "L" => IntSuffix::L,
                    "UL" | "LU" => IntSuffix::UL,
                    "LL" => IntSuffix::LL,
                    "ULL" | "LLU" => IntSuffix::ULL,
                    _ => return Err(LexError { pos, msg: format!("bad integer suffix {s:?}") }),
                }
            };
            // guard: an underscore/letter after the suffix is not an integer continuation
            let _ = start;
            out.push(Tok { kind: TokKind::IntLit(value, suffix), pos });
            continue;
        }

        // string literal: `"..."` with simple escapes. Adjacent string literals are joined
        // into a single StringLit — a cheap version of translation-phase-6 concatenation.
        if c == b'"' {
            step(&mut i, &mut line, &mut col);
            let mut s = String::new();
            loop {
                if i >= bytes.len() {
                    return Err(LexError { pos, msg: "unterminated string literal".into() });
                }
                let ch = bytes[i];
                if ch == b'"' {
                    step(&mut i, &mut line, &mut col);
                    break;
                }
                if ch == b'\\' {
                    step(&mut i, &mut line, &mut col);
                    if i >= bytes.len() {
                        return Err(LexError { pos, msg: "unterminated string escape".into() });
                    }
                    let esc = bytes[i];
                    step(&mut i, &mut line, &mut col);
                    let v: u8 = match esc {
                        b'n' => b'\n',
                        b't' => b'\t',
                        b'r' => b'\r',
                        b'0' => 0,
                        b'\\' => b'\\',
                        b'\'' => b'\'',
                        b'"' => b'"',
                        b'a' => 7,
                        b'b' => 8,
                        b'f' => 12,
                        b'v' => 11,
                        b'x' => {
                            // read up to 2 hex digits
                            let mut v: u32 = 0;
                            while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
                                let d = bytes[i];
                                let n = match d {
                                    b'0'..=b'9' => (d - b'0') as u32,
                                    b'a'..=b'f' => (d - b'a' + 10) as u32,
                                    b'A'..=b'F' => (d - b'A' + 10) as u32,
                                    _ => 0,
                                };
                                v = v * 16 + n;
                                step(&mut i, &mut line, &mut col);
                            }
                            (v & 0xFF) as u8
                        }
                        _ => esc,
                    };
                    s.push(v as char);
                    continue;
                }
                s.push(ch as char);
                step(&mut i, &mut line, &mut col);
            }
            // Join adjacent string literals (optional whitespace between).
            loop {
                let mut j = i;
                while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t' || bytes[j] == b'\n' || bytes[j] == b'\r') {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'"' {
                    // advance to the next `"` via the main loop by resetting i and continuing
                    while i < j { step(&mut i, &mut line, &mut col); }
                    // Consume the leading `"` then collect until the closing one (reusing
                    // the inline string-body loop would be cleaner; this duplicates it).
                    step(&mut i, &mut line, &mut col);
                    loop {
                        if i >= bytes.len() { return Err(LexError { pos: pos.clone(), msg: "unterminated string literal".into() }); }
                        let ch = bytes[i];
                        if ch == b'"' { step(&mut i, &mut line, &mut col); break; }
                        if ch == b'\\' {
                            step(&mut i, &mut line, &mut col);
                            if i >= bytes.len() { return Err(LexError { pos: pos.clone(), msg: "unterminated string escape".into() }); }
                            let esc = bytes[i];
                            step(&mut i, &mut line, &mut col);
                            let v: u8 = match esc {
                                b'n' => b'\n', b't' => b'\t', b'r' => b'\r', b'0' => 0,
                                b'\\' => b'\\', b'\'' => b'\'', b'"' => b'"',
                                b'a' => 7, b'b' => 8, b'f' => 12, b'v' => 11,
                                _ => esc,
                            };
                            s.push(v as char);
                            continue;
                        }
                        s.push(ch as char);
                        step(&mut i, &mut line, &mut col);
                    }
                } else {
                    break;
                }
            }
            out.push(Tok { kind: TokKind::StringLit(s), pos });
            continue;
        }
        // char literal
        if c == b'\'' {
            step(&mut i, &mut line, &mut col);
            if i >= bytes.len() {
                return Err(LexError { pos, msg: "unterminated char literal".into() });
            }
            let ch = if bytes[i] == b'\\' {
                step(&mut i, &mut line, &mut col);
                if i >= bytes.len() {
                    return Err(LexError { pos, msg: "unterminated char escape".into() });
                }
                let esc = bytes[i];
                step(&mut i, &mut line, &mut col);
                match esc {
                    b'n' => b'\n' as u32,
                    b't' => b'\t' as u32,
                    b'r' => b'\r' as u32,
                    b'0' => 0,
                    b'\\' => b'\\' as u32,
                    b'\'' => b'\'' as u32,
                    b'"' => b'"' as u32,
                    _ => return Err(LexError { pos, msg: format!("unknown escape \\{}", esc as char) }),
                }
            } else {
                let v = bytes[i] as u32;
                step(&mut i, &mut line, &mut col);
                v
            };
            if i >= bytes.len() || bytes[i] != b'\'' {
                return Err(LexError { pos, msg: "unterminated char literal".into() });
            }
            step(&mut i, &mut line, &mut col);
            out.push(Tok { kind: TokKind::CharLit(ch), pos });
            continue;
        }

        // punctuators & operators (longest match first)
        let b1 = c;
        let b2 = bytes.get(i + 1).copied();
        let b3 = bytes.get(i + 2).copied();

        macro_rules! advance {
            ($n:expr, $k:expr) => {{
                for _ in 0..$n {
                    step(&mut i, &mut line, &mut col);
                }
                out.push(Tok { kind: $k, pos });
                continue;
            }};
        }

        // 3-char
        if b1 == b'.' && b2 == Some(b'.') && b3 == Some(b'.') {
            advance!(3, TokKind::Ellipsis);
        }
        if b1 == b'<' && b2 == Some(b'<') && b3 == Some(b'=') {
            advance!(3, TokKind::ShlAssign);
        }
        if b1 == b'>' && b2 == Some(b'>') && b3 == Some(b'=') {
            advance!(3, TokKind::ShrAssign);
        }

        // 2-char
        match (b1, b2) {
            (b'-', Some(b'>')) => advance!(2, TokKind::Arrow),
            (b'+', Some(b'+')) => advance!(2, TokKind::Inc),
            (b'-', Some(b'-')) => advance!(2, TokKind::Dec),
            (b'<', Some(b'<')) => advance!(2, TokKind::Shl),
            (b'>', Some(b'>')) => advance!(2, TokKind::Shr),
            (b'&', Some(b'&')) => advance!(2, TokKind::AndAnd),
            (b'|', Some(b'|')) => advance!(2, TokKind::OrOr),
            (b'<', Some(b'=')) => advance!(2, TokKind::Le),
            (b'>', Some(b'=')) => advance!(2, TokKind::Ge),
            (b'=', Some(b'=')) => advance!(2, TokKind::Eq),
            (b'!', Some(b'=')) => advance!(2, TokKind::Ne),
            (b'+', Some(b'=')) => advance!(2, TokKind::PlusAssign),
            (b'-', Some(b'=')) => advance!(2, TokKind::MinusAssign),
            (b'*', Some(b'=')) => advance!(2, TokKind::StarAssign),
            (b'/', Some(b'=')) => advance!(2, TokKind::SlashAssign),
            (b'%', Some(b'=')) => advance!(2, TokKind::PercentAssign),
            (b'&', Some(b'=')) => advance!(2, TokKind::AmpAssign),
            (b'|', Some(b'=')) => advance!(2, TokKind::PipeAssign),
            (b'^', Some(b'=')) => advance!(2, TokKind::CaretAssign),
            _ => {}
        }

        // 1-char
        let kind = match b1 {
            b'{' => TokKind::LBrace,
            b'}' => TokKind::RBrace,
            b'(' => TokKind::LParen,
            b')' => TokKind::RParen,
            b'[' => TokKind::LBracket,
            b']' => TokKind::RBracket,
            b';' => TokKind::Semi,
            b',' => TokKind::Comma,
            b'.' => TokKind::Dot,
            b'?' => TokKind::Question,
            b':' => TokKind::Colon,
            b'=' => TokKind::Assign,
            b'+' => TokKind::Plus,
            b'-' => TokKind::Minus,
            b'*' => TokKind::Star,
            b'/' => TokKind::Slash,
            b'%' => TokKind::Percent,
            b'&' => TokKind::Amp,
            b'|' => TokKind::Pipe,
            b'^' => TokKind::Caret,
            b'~' => TokKind::Tilde,
            b'<' => TokKind::Lt,
            b'>' => TokKind::Gt,
            b'!' => TokKind::Bang,
            _ => return Err(LexError { pos, msg: format!("unexpected byte {:?}", c as char) }),
        };
        step(&mut i, &mut line, &mut col);
        out.push(Tok { kind, pos });
    }

    // Only the top-level invocation emits Eof; recursive calls (for macro expansion or an
    // included header) must not — otherwise the parser would see a stray Eof in the middle
    // of the main source.
    if depth == 0 {
        out.push(Tok { kind: TokKind::Eof, pos: SourcePos::new(file, line, col) });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<TokKind> {
        let toks = lex(src, Rc::new("<test>".into())).expect("lex ok");
        toks.into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn basic_arith() {
        assert_eq!(
            kinds("a = b + 7;"),
            vec![
                TokKind::Ident("a".into()),
                TokKind::Assign,
                TokKind::Ident("b".into()),
                TokKind::Plus,
                TokKind::IntLit(7, IntSuffix::None),
                TokKind::Semi,
                TokKind::Eof,
            ]
        );
    }

    #[test]
    fn hex_and_suffix() {
        assert_eq!(
            kinds("0xFF00u + 4000000000u"),
            vec![
                TokKind::IntLit(0xFF00, IntSuffix::U),
                TokKind::Plus,
                TokKind::IntLit(4000000000, IntSuffix::U),
                TokKind::Eof,
            ]
        );
    }

    #[test]
    fn char_lit() {
        assert_eq!(kinds("'A'"), vec![TokKind::CharLit(65), TokKind::Eof]);
        assert_eq!(kinds("'\\n'"), vec![TokKind::CharLit(10), TokKind::Eof]);
    }

    #[test]
    fn compound_assigns_and_shifts() {
        assert_eq!(
            kinds("x <<= 1; y >>= 2; z ^= 3;"),
            vec![
                TokKind::Ident("x".into()), TokKind::ShlAssign, TokKind::IntLit(1, IntSuffix::None), TokKind::Semi,
                TokKind::Ident("y".into()), TokKind::ShrAssign, TokKind::IntLit(2, IntSuffix::None), TokKind::Semi,
                TokKind::Ident("z".into()), TokKind::CaretAssign, TokKind::IntLit(3, IntSuffix::None), TokKind::Semi,
                TokKind::Eof,
            ]
        );
    }

    #[test]
    fn comments_and_keywords() {
        let toks = kinds("/* hi */ void f(void) { return 0; } // end");
        assert_eq!(
            toks,
            vec![
                TokKind::Kw(Keyword::Void),
                TokKind::Ident("f".into()),
                TokKind::LParen,
                TokKind::Kw(Keyword::Void),
                TokKind::RParen,
                TokKind::LBrace,
                TokKind::Kw(Keyword::Return),
                TokKind::IntLit(0, IntSuffix::None),
                TokKind::Semi,
                TokKind::RBrace,
                TokKind::Eof,
            ]
        );
    }
}
