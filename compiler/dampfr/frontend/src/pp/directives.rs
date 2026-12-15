//! The directives, the files they include, and the text written out: C99's directives and macros
//! as far as the subset needs them, on one source file and the headers it includes.
//! Java: `dampf.frontend.pp.Preprocess`.
//!
//! Built: `#include "..."` and `<...>`, `#embed`, `#define` (object-like, function-like, variadic
//! with `__VA_ARGS__`), `#`, `##`, `#undef`, `#if`, `#ifdef`, `#ifndef`, `#elif`, `#else`,
//! `#endif`, `defined`, `#error`, `#pragma` (passed on; `#pragma once` is kept), `__FILE__`,
//! `__LINE__`, `__STDC__`, `__STDC_VERSION__`, `__STDC_HOSTED__`, `__DAMPF__`.
//! Rejected with an error: `#line`, `#include` of a macro, `#include_next`, `#warning` and gcc's
//! other directives, and the names in `expander::UNSUPPORTED`.
//!
//! An include is searched like gcc with `-nostdinc -I` does it: `"..."` in the directory of the
//! including file first, then both kinds in dampf's own headers and the given directories, in that
//! order. A file's name in the markers is the directory as given and the name, as gcc writes it.

use super::expander::{expand, quote};
use super::lexer::{lex, lex_line, PUNCTUATORS};
use super::token::{Kind, Macro, Macros, Token};
use super::{condition, Error, Options, HEADERS};
use crate::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

const MAX_DEPTH: u32 = 200;

pub struct Preprocess {
    headers_dir: String,
    /// `headers_dir`, then the given directories.
    search_dirs: Vec<String>,
    macros: Macros,
    /// The files with `#pragma once`.
    once: HashSet<PathBuf>,
    out: Emitter,
}

/// A group of an `#if`: whether its text is used, whether a branch was taken, whether `#else` came.
struct Cond {
    at: Token,
    parent_active: bool,
    active: bool,
    taken: bool,
    seen_else: bool,
}

impl Cond {
    fn new(at: &Token, parent_active: bool, active: bool) -> Cond {
        Cond { at: at.clone(), parent_active, active, taken: active || !parent_active, seen_else: false }
    }
}

fn is_active(conds: &[Cond]) -> bool {
    conds.last().is_none_or(|c| c.active)
}

impl Preprocess {
    pub fn new(options: &Options) -> Result<Preprocess, Error> {
        let headers_dir = path_text(&options.headers_dir);
        let mut search_dirs = vec![headers_dir.clone()];
        search_dirs.extend(options.include_dirs.iter().map(|d| path_text(d)));
        let mut p = Preprocess { headers_dir, search_dirs, macros: Macros::default(), once: HashSet::default(), out: Emitter::default() };
        for d in ["__STDC__ 1", "__STDC_VERSION__ 199901L", "__STDC_HOSTED__ 1", "__DAMPF__ 1"] {
            p.define_text(d, "<built-in>")?;
        }
        for d in &options.defines {
            let text = match d.split_once('=') {
                Some((name, value)) => format!("{name} {value}"),
                None => format!("{d} 1"),
            };
            p.define_text(&text, "<command-line>")?;
        }
        Ok(p)
    }

    fn define_text(&mut self, text: &str, origin: &str) -> Result<(), Error> {
        let file: Arc<str> = origin.into();
        // a "#define" at the same place, to report an empty definition at
        let directive = lex_line("define", &file, 1, 1)?.remove(0);
        self.define(&lex_line(text, &file, 1, 1)?, &directive)
    }

    pub fn run(mut self, source: &str) -> Result<String, Error> {
        self.file(&path_text(source), 0, "")?;
        Ok(self.out.text())
    }

    /// The text of one of dampf's own headers, if that is what `path` names.
    fn own_header(&self, path: &str) -> Option<&'static str> {
        let name = path.strip_prefix(&*self.headers_dir)?.strip_prefix('/')?;
        HEADERS.iter().find(|(n, _)| *n == name).map(|(_, text)| *text)
    }

    fn file(&mut self, name: &str, depth: u32, flag: &str) -> Result<(), Error> {
        let path = absolute(name);
        if self.once.contains(&path) {
            return Ok(());
        }
        let file: Arc<str> = name.into();
        let tokens = match self.own_header(name) {
            Some(text) => lex(text, &file)?,
            None => lex(&String::from_utf8_lossy(&read(name)?), &file)?,
        };
        self.out.enter(&file, flag);
        let mut conds: Vec<Cond> = Vec::new();
        let mut pending: Vec<Token> = Vec::new();
        for line in tokens.split_inclusive(|t| t.kind == Kind::Newline) {
            // (the lexer ends every line in a Newline token)
            let Some((newline, text)) = line.split_last() else { continue };
            if text.first().is_some_and(|t| t.is("#")) {
                self.flush(&mut pending)?;
                self.directive(text, newline, &mut conds, &path, depth)?;
            } else if is_active(&conds) {
                pending.extend_from_slice(line);
            }
        }
        self.flush(&mut pending)?;
        match conds.last() {
            Some(c) => Err(Error::at(format!("unterminated #{}", c.at.text), &c.at)),
            None => Ok(()),
        }
    }

    fn flush(&mut self, pending: &mut Vec<Token>) -> Result<(), Error> {
        // a token from the file stands at its own line, also after an invocation or a comment over
        // several lines, as gcc writes it (clang keeps it on the line where that began)
        for t in expand(&self.macros, std::mem::take(pending))? {
            if t.kind != Kind::Newline {
                self.out.emit(t);
            }
        }
        Ok(())
    }

    fn directive(&mut self, line: &[Token], newline: &Token, conds: &mut Vec<Cond>, path: &Path, depth: u32) -> Result<(), Error> {
        let active = is_active(conds);
        let [hash, d, rest @ ..] = line else {
            return Ok(()); // the null directive
        };
        let name = if d.kind == Kind::Ident { &*d.text } else { "" };
        match name {
            "if" => {
                let value = active && self.condition(rest, d)?;
                conds.push(Cond::new(d, active, value));
                return Ok(());
            }
            "ifdef" | "ifndef" => {
                let value = active && self.macros.contains_key(&macro_name(rest, d)?.text) == (name == "ifdef");
                conds.push(Cond::new(d, active, value));
                return Ok(());
            }
            "elif" | "else" => {
                let Some(c) = conds.last_mut() else {
                    return Err(Error::at(format!("#{name} without #if"), d));
                };
                if c.seen_else {
                    return Err(Error::at(format!("#{name} after #else"), d));
                }
                c.active = c.parent_active && !c.taken && (name == "else" || self.condition(rest, d)?);
                c.taken |= c.active;
                c.seen_else = name == "else";
                return Ok(());
            }
            "endif" => {
                return match conds.pop() {
                    Some(_) => Ok(()),
                    None => Err(Error::at("#endif without #if", d)),
                };
            }
            _ => {}
        }
        if !active {
            return Ok(()); // other directives in a group that is skipped are not looked at
        }
        match name {
            "define" => self.define(rest, d)?,
            "undef" => {
                self.macros.remove(&macro_name(rest, d)?.text);
            }
            "include" => self.include(rest, d, newline, depth)?,
            "embed" => self.embed(rest, d)?,
            "error" => return Err(Error::at(format!("#error {}", spell(rest)), hash)),
            "pragma" => {
                if rest.first().is_some_and(|t| t.is_ident("once")) {
                    self.once.insert(path.to_path_buf());
                } else {
                    self.out.pragma(hash.line, &spell(rest));
                }
            }
            "line" | "include_next" | "warning" | "ident" | "sccs" | "assert" | "unassert" | "import" => {
                return Err(Error::at(format!("#{name} is not supported by dampf's preprocessor"), d));
            }
            _ => return Err(Error::at(format!("invalid preprocessing directive #{}", d.text), d)),
        }
        Ok(())
    }

    /// `#define`: the name, its parameters if a "(" follows it without white space, the body.
    fn define(&mut self, rest: &[Token], d: &Token) -> Result<(), Error> {
        let name = macro_name(rest, d)?;
        if &*name.text == "defined" {
            return Err(Error::at("\"defined\" cannot be used as a macro name", name));
        }
        let (params, variadic, body) = match rest.get(1) {
            Some(t) if t.is("(") && !t.space => {
                let (params, variadic, length) = parameters(&rest[2..], name)?;
                (Some(params), variadic, &rest[2 + length..])
            }
            _ => (None, false, &rest[1..]),
        };
        let mut body = body.to_vec();
        if let Some(first) = body.first_mut() {
            first.space = false;
        }
        for (b, t) in body.iter().enumerate() {
            if t.is_ident("__VA_OPT__") {
                return Err(Error::at("__VA_OPT__ is not supported by dampf's preprocessor", t));
            }
            if t.is_ident("__VA_ARGS__") && !variadic {
                return Err(Error::at("__VA_ARGS__ can only appear in the expansion of a variadic macro", t));
            }
            if t.is("##") && (b == 0 || b == body.len() - 1) {
                return Err(Error::at("'##' cannot appear at either end of a macro expansion", t));
            }
            if let Some(params) = &params
                && t.is("#")
                && !body.get(b + 1).is_some_and(|n| n.kind == Kind::Ident && params.contains(&n.text))
            {
                return Err(Error::at("'#' is not followed by a macro parameter", t));
            }
        }
        self.macros.insert(name.text.clone(), Arc::new(Macro { name: name.text.clone(), params, variadic, body }));
        Ok(())
    }

    /// The value of an `#if` or `#elif`: `defined` replaced, then the macros, then the expression.
    fn condition(&self, rest: &[Token], d: &Token) -> Result<bool, Error> {
        let ts = expand(&self.macros, self.defined(rest, d)?)?;
        condition::evaluate(&self.defined(&ts, d)?, d)
    }

    fn defined(&self, ts: &[Token], d: &Token) -> Result<Vec<Token>, Error> {
        let mut out = Vec::with_capacity(ts.len());
        let mut rest = ts;
        while let Some((t, after)) = rest.split_first() {
            rest = after;
            if !t.is_ident("defined") {
                out.push(t.clone());
                continue;
            }
            let name = match rest {
                [open, name, close, ..] if open.is("(") && close.is(")") => {
                    rest = &rest[3..];
                    name
                }
                [name, ..] => {
                    rest = &rest[1..];
                    name
                }
                [] => t,
            };
            if name.kind != Kind::Ident || std::ptr::eq(name, t) {
                return Err(Error::at("operator \"defined\" requires an identifier", d));
            }
            out.push(Token::new(Kind::Number, if self.macros.contains_key(&name.text) { "1" } else { "0" }, t.space, t));
        }
        Ok(out)
    }

    fn include(&mut self, rest: &[Token], d: &Token, newline: &Token, depth: u32) -> Result<(), Error> {
        if let Some(first) = rest.first().filter(|t| t.kind == Kind::Ident) {
            return Err(Error::at("#include of a macro is not supported by dampf's preprocessor", first));
        }
        let (header, quoted, _) = header_name(rest, d)?;
        if depth + 1 > MAX_DEPTH {
            return Err(Error::at(format!("#include nested depth {MAX_DEPTH} exceeds maximum"), d));
        }
        let found = self.find(&header, quoted, &rest[0])?;
        self.file(&found, depth + 1, " 1")?;
        self.out.resume(&d.file, newline.line + 1);
        Ok(())
    }

    /// C23 `#embed "file"`: reads the file as bytes and expands to a comma-separated list of
    /// integer constants, one per byte. Finds the file through the same path search as `#include`.
    /// The parameters `limit`, `prefix`, `suffix` and `if_empty` may follow the file name.
    fn embed(&mut self, rest: &[Token], d: &Token) -> Result<(), Error> {
        let (header, quoted, length) = header_name(rest, d)?;
        let mut limit: Option<usize> = None;
        let (mut prefix, mut suffix, mut if_empty): (&[Token], &[Token], &[Token]) = (&[], &[], &[]);
        let mut ts = &rest[length..];
        while let Some(name) = ts.first() {
            if name.kind != Kind::Ident {
                return Err(Error::at("expected an #embed parameter name", name));
            }
            let Some(open) = ts.get(1).filter(|t| t.is("(")) else {
                return Err(Error::at(format!("expected '(' after #embed parameter '{}'", name.text), name));
            };
            let Some(close) = matching_paren(ts, 1) else {
                return Err(Error::at(format!("missing ')' after #embed parameter '{}'", name.text), open));
            };
            let body = &ts[2..close];
            match &*name.text {
                "limit" => {
                    let [n] = body else { return Err(Error::at("limit(N) needs one integer constant", name)) };
                    if n.kind != Kind::Number {
                        return Err(Error::at("limit(N) needs one integer constant", name));
                    }
                    let Ok(value) = n.text.parse::<i64>() else {
                        return Err(Error::at("limit(N) needs a decimal integer", n));
                    };
                    limit = Some(value as usize); // (a number token has no sign)
                }
                "prefix" => prefix = body,
                "suffix" => suffix = body,
                "if_empty" => if_empty = body,
                other => return Err(Error::at(format!("unknown #embed parameter '{other}'"), name)),
            }
            ts = &ts[close + 1..];
        }
        let found = self.find(&header, quoted, &rest[0])?;
        let bytes = match self.own_header(&found) {
            Some(text) => text.as_bytes().to_vec(),
            None => read(&found)?,
        };
        let bytes = &bytes[..limit.unwrap_or(bytes.len()).min(bytes.len())];
        // Each byte is a Number token with a comma between, at line 0, so that the emitter does not
        // move forward: the tokens stand in the line of what came before the #embed (the array's
        // '{' on the line above, in the common pattern), as clang writes them.
        let here = Token { line: 0, col: 0, ..d.clone() };
        let inline = |t: &Token| Token::new(t.kind, &t.text, true, &here);
        if bytes.is_empty() {
            // C23: `if_empty(tokens)` replaces the entire embed when the file has zero bytes
            if_empty.iter().for_each(|t| self.out.emit(inline(t)));
            return Ok(());
        }
        prefix.iter().for_each(|t| self.out.emit(inline(t)));
        for (i, b) in bytes.iter().enumerate() {
            if i > 0 {
                self.out.emit(Token::new(Kind::Punct, ",", false, &here));
            }
            self.out.emit(Token::new(Kind::Number, &b.to_string(), i > 0 || !prefix.is_empty(), &here));
        }
        suffix.iter().for_each(|t| self.out.emit(inline(t)));
        Ok(())
    }

    /// Where an include is: its name as gcc writes it in the markers. `at` is the file name in the
    /// directive.
    fn find(&self, header: &str, quoted: bool, at: &Token) -> Result<String, Error> {
        let exists = |path: &String| self.own_header(path).is_some() || Path::new(path).is_file();
        let mut candidates = Vec::new();
        if Path::new(header).is_absolute() {
            candidates.push(header.to_string());
        } else {
            if quoted {
                let folder = at.file.rfind(['/', '\\']).map_or("", |slash| &at.file[..=slash]);
                candidates.push(format!("{folder}{header}"));
            }
            candidates.extend(self.search_dirs.iter().map(|dir| format!("{dir}/{header}")));
        }
        candidates.into_iter().find(exists)
            .ok_or_else(|| Error::at(format!("{header}: No such file or directory"), at))
    }
}

fn read(path: &str) -> Result<Vec<u8>, Error> {
    std::fs::read(path).map_err(|e| Error { pos: None, msg: format!("cannot read {path}: {e}") })
}

/// A path as Java's `Path.toString` gives it, which the markers show: one slash between two names,
/// none at the end.
fn path_text(path: &str) -> String {
    let names: Vec<&str> = path.split('/').filter(|n| !n.is_empty()).collect();
    format!("{}{}", if path.starts_with('/') { "/" } else { "" }, names.join("/"))
}

/// The absolute path without `.` and `..`, the same for every way to write it.
fn absolute(path: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for c in std::env::current_dir().unwrap_or_default().join(path).components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

fn macro_name<'a>(rest: &'a [Token], d: &Token) -> Result<&'a Token, Error> {
    match rest.first() {
        None => Err(Error::at(format!("no macro name given in #{} directive", d.text), d)),
        Some(m) if m.kind != Kind::Ident => Err(Error::at("macro names must be identifiers", m)),
        Some(m) => Ok(m),
    }
}

/// The tokens as text, one space where there was white space.
fn spell(ts: &[Token]) -> String {
    let mut s = String::new();
    for t in ts {
        if t.space && !s.is_empty() {
            s.push(' ');
        }
        s.push_str(&t.text);
    }
    s
}

/// The parameters of a macro from the token after its "(" on: their names, whether the macro is
/// variadic, and how many tokens they take with the ")".
fn parameters(ts: &[Token], name: &Token) -> Result<(Vec<Arc<str>>, bool, usize), Error> {
    let mut params: Vec<Arc<str>> = Vec::new();
    let is = |k: usize, punct: &str| ts.get(k).is_some_and(|t: &Token| t.is(punct));
    if is(0, ")") {
        return Ok((params, false, 1));
    }
    let mut k = 0;
    loop {
        let Some(p) = ts.get(k) else {
            return Err(Error::at("missing ')' in macro parameter list", name));
        };
        k += 1;
        if p.is("...") {
            params.push("__VA_ARGS__".into());
            return if is(k, ")") { Ok((params, true, k + 1)) } else { Err(Error::at("missing ')' after \"...\"", p)) };
        }
        if p.kind != Kind::Ident || &*p.text == "__VA_ARGS__" {
            return Err(Error::at(format!("expected parameter name, found \"{}\"", p.text), p));
        }
        if params.contains(&p.text) {
            return Err(Error::at(format!("duplicate macro parameter \"{}\"", p.text), p));
        }
        params.push(p.text.clone());
        match ts.get(k) {
            Some(t) if t.is(",") => k += 1,
            Some(t) if t.is(")") => return Ok((params, false, k + 1)),
            Some(t) if t.is("...") => return Err(Error::at("named variadic macros are not supported by dampf's preprocessor", t)),
            _ => return Err(Error::at("expected ',' or ')' in macro parameter list", name)),
        }
    }
}

/// The file name after `#include` or `#embed` (the directive `d`), whether it is in quotes, and how
/// many tokens it takes.
fn header_name(rest: &[Token], d: &Token) -> Result<(String, bool, usize), Error> {
    let expects = |at| Error::at(format!("#{} expects \"FILENAME\" or <FILENAME>", d.text), at);
    let first = rest.first().ok_or_else(|| expects(d))?;
    if first.kind == Kind::String && first.text.starts_with('"') {
        return Ok((first.text[1..first.text.len() - 1].to_string(), true, 1));
    }
    if !first.is("<") {
        return Err(expects(first));
    }
    match rest.iter().position(|t| t.is(">")) {
        Some(close) => Ok((spell(&rest[1..close]), false, close + 1)),
        None => Err(Error::at("missing terminating > character", first)),
    }
}

/// The index of the ")" that closes the "(" at `open`.
fn matching_paren(ts: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, t) in ts.iter().enumerate().skip(open) {
        if t.is("(") {
            depth += 1;
        } else if t.is(")") {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

/// The text written out: every token on the line it came from (a token out of a macro on the line
/// of the invocation), a token that did not come out of a macro in its column, and a line marker
/// where the file changes or more than 8 lines are left out.
#[derive(Default)]
struct Emitter {
    s: String,
    file: String,
    line: u32,
    /// The column after the text so far, in UTF-16 units as Java counts.
    col: u32,
    prev: Option<Token>,
}

impl Emitter {
    fn enter(&mut self, name: &str, flag: &str) {
        self.marker(name, 1, flag);
    }

    fn resume(&mut self, name: &str, at: u32) {
        self.marker(name, at, " 2");
    }

    fn marker(&mut self, name: &str, at: u32, flag: &str) {
        self.end_line();
        self.s.push_str(&format!("# {at} {}{flag}\n", quote(name)));
        self.file = name.to_string();
        self.line = at;
        self.col = 1;
        self.prev = None;
    }

    fn end_line(&mut self) {
        if self.col > 1 {
            self.s.push('\n');
            self.line += 1;
            self.col = 1;
        }
    }

    fn move_to(&mut self, target: u32) {
        if target <= self.line {
            return;
        }
        if target - self.line <= 8 {
            self.s.extend((self.line..target).map(|_| '\n'));
        } else {
            if self.col > 1 {
                self.s.push('\n');
            }
            self.s.push_str(&format!("# {target} {}\n", quote(&self.file)));
        }
        self.line = target;
        self.col = 1;
        self.prev = None;
    }

    fn emit(&mut self, t: Token) {
        self.move_to(t.line);
        if self.col < t.col && (self.prev.is_none() || !t.expanded) {
            self.s.extend((self.col..t.col).map(|_| ' '));
            self.col = t.col;
        } else if self.prev.as_ref().is_some_and(|prev| t.space || needs_space(prev, &t)) {
            self.s.push(' ');
            self.col += 1;
        }
        self.s.push_str(&t.text);
        self.col += t.text.encode_utf16().count() as u32;
        self.prev = Some(t);
    }

    fn pragma(&mut self, at: u32, text: &str) {
        self.move_to(at);
        self.end_line();
        self.s.push_str(&format!("#pragma {text}\n"));
        self.line += 1;
        self.prev = None;
    }

    fn text(mut self) -> String {
        self.end_line();
        self.s
    }
}

/// Whether two tokens written next to each other would read as other tokens.
fn needs_space(a: &Token, b: &Token) -> bool {
    let (x, y) = (&*a.text, &*b.text);
    let (Some(last), Some(first)) = (x.chars().next_back(), y.chars().next()) else {
        return false;
    };
    // (Java asks for a letter or digit of the basic plane; a character outside ASCII starts no
    // token of C, so it only matters in a program that does not compile)
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$' || !c.is_ascii() && c.len_utf16() == 1 && c.is_alphabetic();
    if word(last) && word(first) {
        return true;
    }
    if a.kind == Kind::Number && (first == '.' || matches!(first, '+' | '-') && matches!(last, 'e' | 'E' | 'p' | 'P')) {
        return true;
    }
    if first == '.' && y[1..].starts_with(|c: char| c.is_ascii_digit()) && word(last) {
        return true;
    }
    if a.kind != Kind::Punct && a.kind != Kind::Other {
        return false;
    }
    if x == "/" && matches!(first, '/' | '*') || x == "." && first.is_ascii_digit() {
        return true;
    }
    let joined: String = x.chars().chain(y.chars().take(2)).collect();
    let one = joined.len() - y.chars().nth(1).map_or(0, char::len_utf8);
    PUNCTUATORS.contains(&&joined[..one]) || PUNCTUATORS.contains(&&*joined) || x == ".." || x == "." && y.starts_with("..")
}
