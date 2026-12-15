//! Splits a source file into preprocessing tokens (C99 5.1.1.2 phases 1 to 3, 6.4): a backslash at
//! the end of a line joins it with the next, a comment becomes white space, and every token keeps
//! the line and column where it starts in the file as written. A line ends in a [`Kind::Newline`]
//! token, unless the newline is inside a comment. Java: `dampf.frontend.pp.Lexer`.
//!
//! Not supported (dampf's preprocessor is a subset, ADR-6FD4GDN5): trigraphs and digraphs, and
//! universal character names in identifiers. A character that starts no token (such as `@`, or a
//! quote that is never closed on its line) is a token of its own, as gcc keeps it.

use super::token::{HideSet, Kind, Token};
use super::Error;
use std::sync::Arc;

/// The punctuators (C99 6.4.6) without the digraphs, longest first where one starts another.
pub const PUNCTUATORS: &[&str] = &[
    "...", "<<=", ">>=",
    "->", "++", "--", "<<", ">>", "<=", ">=", "==", "!=", "&&", "||", "*=", "/=", "%=", "+=", "-=",
    "&=", "^=", "|=", "##",
    "[", "]", "(", ")", "{", "}", ".", "&", "*", "+", "-", "~", "!", "/", "%", "<", ">", "^", "|",
    "?", ":", ";", "=", ",", "#",
];

struct Lexer {
    s: Vec<char>,
    /// Line and column of every character of `s`, and of its end.
    at: Vec<(u32, u32)>,
    file: Arc<str>,
    i: usize,
}

/// The tokens of a file; the last line ends in a `Newline` token even without a newline.
pub fn lex(text: &str, file: &Arc<str>) -> Result<Vec<Token>, Error> {
    Lexer::new(text, file).run()
}

/// The tokens of one line of text (a macro given on the command line, a pasted token), all at the
/// given place.
pub fn lex_line(text: &str, file: &Arc<str>, line: u32, col: u32) -> Result<Vec<Token>, Error> {
    let mut out = lex(text, file)?;
    out.retain(|t| t.kind != Kind::Newline);
    for t in &mut out {
        t.line = line;
        t.col = col;
    }
    Ok(out)
}

fn ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c == '$'
}

fn ident_part(c: char) -> bool {
    ident_start(c) || c.is_ascii_digit()
}

impl Lexer {
    fn new(text: &str, file: &Arc<str>) -> Lexer {
        // phase 2: a backslash right before a newline joins the two lines; every character that
        // stays keeps its place in the file as written
        let chars: Vec<char> = text.chars().collect();
        let is = |p: usize, c: char| chars.get(p) == Some(&c);
        let mut s = Vec::with_capacity(chars.len());
        let mut at = Vec::with_capacity(chars.len() + 1);
        let (mut line, mut col) = (1, 1);
        let mut p = 0;
        while p < chars.len() {
            let c = chars[p];
            p += 1;
            if c == '\\' && (is(p, '\n') || is(p, '\r') && is(p + 1, '\n')) {
                p += if is(p, '\r') { 2 } else { 1 };
                line += 1;
                col = 1;
                continue;
            }
            if c == '\r' && is(p, '\n') {
                continue; // CR LF is one newline
            }
            s.push(c);
            at.push((line, col));
            if c == '\n' {
                line += 1;
                col = 1;
            } else {
                col += c.len_utf16() as u32;
            }
        }
        at.push((line, col));
        Lexer { s, at, file: file.clone(), i: 0 }
    }

    /// The character at `p`, `'\0'` past the end.
    fn at(&self, p: usize) -> char {
        self.s.get(p).copied().unwrap_or('\0')
    }

    fn token(&self, kind: Kind, text: &str, space: bool, start: usize) -> Token {
        let (line, col) = self.at[start];
        Token { kind, text: text.into(), space, file: self.file.clone(), line, col, hide: HideSet::default(), expanded: false }
    }

    fn run(mut self) -> Result<Vec<Token>, Error> {
        let mut out: Vec<Token> = Vec::new();
        let mut space = false;
        while self.i < self.s.len() {
            let start = self.i;
            match self.s[start] {
                '\n' => {
                    out.push(self.token(Kind::Newline, "\n", space, start));
                    space = false;
                    self.i += 1;
                }
                ' ' | '\t' | '\x0c' | '\x0b' | '\r' => {
                    space = true;
                    self.i += 1;
                }
                '/' if self.at(start + 1) == '*' => {
                    let body = &self.s[start + 2..];
                    let Some(end) = body.windows(2).position(|w| w == ['*', '/']) else {
                        return Err(Error::at("unterminated comment", &self.token(Kind::Other, "/*", space, start)));
                    };
                    self.i = start + 2 + end + 2;
                    space = true;
                }
                '/' if self.at(start + 1) == '/' => {
                    while self.i < self.s.len() && self.s[self.i] != '\n' {
                        self.i += 1;
                    }
                    space = true;
                }
                _ => {
                    let kind = self.scan();
                    let text: String = self.s[start..self.i].iter().collect();
                    out.push(self.token(kind, &text, space, start));
                    space = false;
                }
            }
        }
        if out.last().is_none_or(|t| t.kind != Kind::Newline) {
            out.push(self.token(Kind::Newline, "\n", false, self.s.len()));
        }
        Ok(out)
    }

    /// Scans the token at `i`, leaves `i` after it and returns its kind.
    fn scan(&mut self) -> Kind {
        let c = self.s[self.i];
        // a prefixed string or character constant: L"x", u8"x", u'x', U"x"
        if matches!(c, 'L' | 'U' | 'u') {
            let save = self.i;
            let eight = c == 'u' && self.at(save + 1) == '8';
            let p = save + if eight { 2 } else { 1 };
            if self.at(p) == '"' || self.at(p) == '\'' && !eight {
                self.i = p;
                let k = self.quoted();
                if k != Kind::Other {
                    return k;
                }
                self.i = save;
            }
        }
        if ident_start(c) {
            while ident_part(self.at(self.i)) {
                self.i += 1;
            }
            return Kind::Ident;
        }
        if c.is_ascii_digit() || c == '.' && self.at(self.i + 1).is_ascii_digit() {
            // pp-number (6.4.8): digits, letters, _, ., and e+ e- E+ E- p+ p- P+ P-
            self.i += 1;
            loop {
                let d = self.at(self.i);
                let signed = matches!(d, '+' | '-') && matches!(self.s[self.i - 1], 'e' | 'E' | 'p' | 'P');
                if !(signed || ident_part(d) || d == '.') {
                    return Kind::Number;
                }
                self.i += 1;
            }
        }
        if c == '"' || c == '\'' {
            return self.quoted();
        }
        let rest = &self.s[self.i..];
        if let Some(p) = PUNCTUATORS.iter().find(|p| p.chars().enumerate().all(|(k, c)| rest.get(k) == Some(&c))) {
            self.i += p.len();
            return Kind::Punct;
        }
        self.i += 1;
        Kind::Other
    }

    /// A string or character constant from the quote at `i`; a quote never closed on its line is `Other`.
    fn quoted(&mut self) -> Kind {
        let q = self.s[self.i];
        let n = self.s.len();
        let mut p = self.i + 1;
        while p < n && self.s[p] != q && self.s[p] != '\n' {
            p += if self.s[p] == '\\' && p + 1 < n && self.s[p + 1] != '\n' { 2 } else { 1 };
        }
        if p >= n || self.s[p] != q {
            self.i += 1;
            return Kind::Other;
        }
        self.i = p + 1;
        if q == '"' { Kind::String } else { Kind::Char }
    }
}
