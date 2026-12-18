//! The kit's TOML reader (ADR-6F3CJZBY), for the subset superdevkit.toml uses: comments, `key = value` with
//! bare keys, `[table]` headers (one level), basic strings (`"..."`, with \\ \" \n \t \uXXXX) and literal
//! strings (`'...'`), integers (with a sign and underscores), booleans, arrays (over several lines, a comma
//! after the last value allowed) and inline tables (`{ key = value, ... }`). Tables keep the order of the
//! file. Anything else is an error with the line, as is a key given twice. The Java of
//! `superdevkit.project.Toml`, message for message.
//!
//! The values answer `get`, `as_str`, `as_array` and `as_table` as the `toml` crate's do, so that code
//! written for that crate reads the kit's files with few changes.

use std::fmt;
use std::ops::Index;

/// A value of the file.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    String(String),
    Integer(i64),
    Boolean(bool),
    Array(Vec<Value>),
    Table(Table),
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        if let Value::String(s) = self { Some(s) } else { None }
    }

    pub fn as_integer(&self) -> Option<i64> {
        if let Value::Integer(n) = self { Some(*n) } else { None }
    }

    pub fn as_bool(&self) -> Option<bool> {
        if let Value::Boolean(b) = self { Some(*b) } else { None }
    }

    pub fn as_array(&self) -> Option<&[Value]> {
        if let Value::Array(a) = self { Some(a) } else { None }
    }

    pub fn as_table(&self) -> Option<&Table> {
        if let Value::Table(t) = self { Some(t) } else { None }
    }

    /// The member `key` of a table; None for anything else.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.as_table()?.get(key)
    }
}

/// A table: its keys and values in the order of the file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Table(Vec<(String, Value)>);

impl Table {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.0.iter().map(|(k, _)| k)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.0.iter().map(|(k, v)| (k, v))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn put(&mut self, key: String, value: Value) {
        self.0.push((key, value));
    }
}

/// `table[key]`, as the `toml` crate's tables have it: the value, which must be there.
impl<Q: AsRef<str> + ?Sized> Index<&Q> for Table {
    type Output = Value;

    fn index(&self, key: &Q) -> &Value {
        let key = key.as_ref();
        self.get(key).unwrap_or_else(|| panic!("no key '{key}' in the table"))
    }
}

/// What the reader does not take, with the file and the line.
#[derive(Debug, Clone, PartialEq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Reads `text`; `name` (the file) goes into the error messages.
pub fn parse(name: &str, text: &str) -> Result<Table, Error> {
    Reader { name, text: text.chars().collect(), pos: 0, line: 1 }.document()
}

struct Reader<'a> {
    name: &'a str,
    text: Vec<char>,
    pos: usize,
    line: usize,
}

impl Reader<'_> {
    fn error(&self, message: impl fmt::Display) -> Error {
        Error(format!("{}:{}: {message}", self.name, self.line))
    }

    fn at(&self) -> Option<char> {
        self.text.get(self.pos).copied()
    }

    fn document(mut self) -> Result<Table, Error> {
        let mut root = Table::default();
        // the table the keys go into: None for the root, else the place of a table of the root
        let mut table: Option<usize> = None;
        loop {
            self.skip_blank_lines();
            let Some(c) = self.at() else {
                return Ok(root);
            };
            if c == '[' {
                self.pos += 1;
                self.skip_spaces();
                let key = self.key()?;
                self.skip_spaces();
                self.expect(']')?;
                if root.contains_key(&key) {
                    return Err(self.error(format!("the table [{key}] is there twice, or a key of that name")));
                }
                root.put(key, Value::Table(Table::default()));
                table = Some(root.len() - 1);
            } else {
                let key = self.key()?;
                self.skip_spaces();
                self.expect('=')?;
                self.skip_spaces();
                let value = self.value()?;
                let into = match table {
                    None => &mut root,
                    Some(i) => match &mut root.0[i].1 {
                        Value::Table(t) => t,
                        _ => unreachable!("a header makes a table"),
                    },
                };
                if into.contains_key(&key) {
                    return Err(self.error(format!("the key '{key}' is there twice")));
                }
                into.put(key, value);
            }
            self.end_of_line()?;
        }
    }

    fn skip_spaces(&mut self) {
        while matches!(self.at(), Some(' ' | '\t')) {
            self.pos += 1;
        }
    }

    /// Spaces, comments and line ends.
    fn skip_blank_lines(&mut self) {
        while let Some(c) = self.at() {
            match c {
                ' ' | '\t' | '\r' => self.pos += 1,
                '\n' => {
                    self.pos += 1;
                    self.line += 1;
                }
                '#' => self.skip_comment(),
                _ => return,
            }
        }
    }

    fn skip_comment(&mut self) {
        while self.at().is_some_and(|c| c != '\n') {
            self.pos += 1;
        }
    }

    fn end_of_line(&mut self) -> Result<(), Error> {
        self.skip_spaces();
        if self.at() == Some('#') {
            self.skip_comment();
        }
        if self.at() == Some('\r') {
            self.pos += 1;
        }
        if self.at().is_some_and(|c| c != '\n') {
            return Err(self.error(format!("more after the value: '{}'", self.rest())));
        }
        Ok(())
    }

    /// The rest of the line, without the white space Java's `strip` takes away.
    fn rest(&self) -> String {
        let end = self.text[self.pos..].iter().position(|&c| c == '\n').map_or(self.text.len(), |n| self.pos + n);
        let line: String = self.text[self.pos..end].iter().collect();
        line.trim_matches(java_whitespace).to_string()
    }

    fn expect(&mut self, c: char) -> Result<(), Error> {
        if self.at() != Some(c) {
            let place = if self.at().is_some() { format!(" at '{}'", self.rest()) } else { " at the end".into() };
            return Err(self.error(format!("expected '{c}'{place}")));
        }
        self.pos += 1;
        Ok(())
    }

    fn key(&mut self) -> Result<String, Error> {
        let start = self.pos;
        while self.at().is_some_and(|c| java_letter_or_digit(c) || c == '_' || c == '-') {
            self.pos += 1;
        }
        if start == self.pos {
            let place = if self.at().is_some() { format!(" at '{}'", self.rest()) } else { String::new() };
            return Err(self.error(format!("expected a key (letters, digits, _ and -){place}")));
        }
        Ok(self.text[start..self.pos].iter().collect())
    }

    fn value(&mut self) -> Result<Value, Error> {
        let Some(c) = self.at() else {
            return Err(self.error("a value is missing"));
        };
        match c {
            '"' => return self.basic_string().map(Value::String),
            '\'' => {
                let after = &self.text[self.pos + 1..];
                let end = after.iter().position(|&c| c == '\'');
                let nl = after.iter().position(|&c| c == '\n');
                let Some(end) = end.filter(|&e| nl.is_none_or(|n| n >= e)) else {
                    return Err(self.error("a string without its closing '"));
                };
                let s: String = after[..end].iter().collect();
                self.pos += end + 2;
                return Ok(Value::String(s));
            }
            '[' => {
                self.pos += 1;
                let mut list = Vec::new();
                loop {
                    self.skip_blank_lines();
                    if self.at() == Some(']') {
                        self.pos += 1;
                        return Ok(Value::Array(list));
                    }
                    list.push(self.value()?);
                    self.skip_blank_lines();
                    match self.at() {
                        Some(',') => self.pos += 1,
                        Some(']') => {
                            self.pos += 1;
                            return Ok(Value::Array(list));
                        }
                        other => {
                            let place = if other.is_some() { format!(" at '{}'", self.rest()) } else { String::new() };
                            return Err(self.error(format!("expected ',' or ']' in an array{place}")));
                        }
                    }
                }
            }
            '{' => {
                self.pos += 1;
                let mut table = Table::default();
                self.skip_spaces();
                if self.at() == Some('}') {
                    self.pos += 1;
                    return Ok(Value::Table(table));
                }
                loop {
                    self.skip_spaces();
                    let key = self.key()?;
                    self.skip_spaces();
                    self.expect('=')?;
                    self.skip_spaces();
                    let v = self.value()?;
                    if table.contains_key(&key) {
                        return Err(self.error(format!("the key '{key}' is there twice")));
                    }
                    table.put(key, v);
                    self.skip_spaces();
                    match self.at() {
                        Some(',') => self.pos += 1,
                        Some('}') => {
                            self.pos += 1;
                            return Ok(Value::Table(table));
                        }
                        _ => return Err(self.error("expected ',' or '}' in an inline table (on one line)")),
                    }
                }
            }
            _ => {}
        }
        let start = self.pos;
        while self.at().is_some_and(|c| !" \t\r\n,]}#".contains(c)) {
            self.pos += 1;
        }
        let word: String = self.text[start..self.pos].iter().collect();
        if word == "true" || word == "false" {
            return Ok(Value::Boolean(word == "true"));
        }
        if is_integer(&word) {
            return word
                .replace(['_', '+'], "")
                .parse::<i64>()
                .map(Value::Integer)
                .map_err(|_| self.error(format!("the number {word} is too large")));
        }
        Err(self.error(if word.is_empty() {
            "a value is missing".to_string()
        } else {
            format!(
                "'{word}' is no value superdevkit.toml takes (a string in quotes, a whole number, true or false, an array or an inline table)"
            )
        }))
    }

    fn basic_string(&mut self) -> Result<String, Error> {
        let mut s = String::new();
        self.pos += 1;
        loop {
            let c = match self.at() {
                None | Some('\n') => return Err(self.error("a string without its closing \"")),
                Some(c) => c,
            };
            self.pos += 1;
            if c == '"' {
                return Ok(s);
            }
            if c != '\\' {
                s.push(c);
                continue;
            }
            let Some(e) = self.at() else {
                return Err(self.error("a string without its closing \""));
            };
            self.pos += 1;
            match e {
                '\\' => s.push('\\'),
                '"' => s.push('"'),
                'n' => s.push('\n'),
                't' => s.push('\t'),
                'u' => {
                    let hex: String = self.text.get(self.pos..self.pos + 4).map(|h| h.iter().collect()).unwrap_or_default();
                    if hex.len() != 4 || !hex.chars().all(|h| h.is_ascii_hexdigit()) {
                        return Err(self.error("\\u needs four hex digits"));
                    }
                    let code = u32::from_str_radix(&hex, 16).unwrap_or(0);
                    // Java keeps half of a surrogate pair in its string; a Rust string cannot
                    s.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                    self.pos += 4;
                }
                _ => return Err(self.error(format!("the escape \\{e} (\\\\, \\\", \\n, \\t, \\uXXXX)"))),
            }
        }
    }
}

/// `[+-]?[0-9]+(_[0-9]+)*`
fn is_integer(word: &str) -> bool {
    let digits = word.strip_prefix(['+', '-']).unwrap_or(word);
    !digits.is_empty() && digits.split('_').all(|g| !g.is_empty() && g.bytes().all(|b| b.is_ascii_digit()))
}

/// Java's `Character.isLetterOrDigit` of a `char`, which is half of a pair past U+FFFF and so neither.
/// Within U+FFFF Rust's letters and numbers are taken; they differ from Java's in a few (marks that are
/// alphabetic, numbers that are no digits), which no key of superdevkit.toml has.
fn java_letter_or_digit(c: char) -> bool {
    (c as u32) < 0x10000 && c.is_alphanumeric()
}

/// Java's `Character.isWhitespace`, which `String.strip` takes away: the separators but the no-break
/// spaces, and the control characters of tabs, lines and files.
fn java_whitespace(c: char) -> bool {
    matches!(c, '\t'..='\r' | '\u{1C}'..='\u{1F}' | ' ' | '\u{1680}' | '\u{2028}' | '\u{2029}' | '\u{205F}' | '\u{3000}')
        || (('\u{2000}'..='\u{200A}').contains(&c) && c != '\u{2007}')
}
