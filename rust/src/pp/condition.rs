//! The value of the expression of an `#if` or `#elif` (C99 6.10.1), after `defined` and the macros
//! are replaced and every name left is 0. The arithmetic is that of `intmax_t` and `uintmax_t`
//! (64 bits): an operation with an unsigned operand is unsigned, as in C.
//! Java: `dampf.frontend.pp.Condition`.

use super::token::{Kind, Token};
use super::Error;

/// A value and whether it is unsigned.
#[derive(Clone, Copy)]
struct Value {
    v: i64,
    unsigned: bool,
}

impl Value {
    fn is_true(self) -> bool {
        self.v != 0
    }

    fn truth(b: bool) -> Value {
        Value { v: b as i64, unsigned: false }
    }
}

struct Condition<'a> {
    ts: &'a [Token],
    at: &'a Token,
    p: usize,
}

/// Whether the expression is true; `at` (the directive) is where an error is reported.
pub fn evaluate(ts: &[Token], at: &Token) -> Result<bool, Error> {
    if ts.is_empty() {
        return Err(Error::at(format!("#{} with no expression", at.text), at));
    }
    let mut c = Condition { ts, at, p: 0 };
    let v = c.conditional(true)?;
    if let Some(t) = c.peek() {
        return Err(c.error(format!("missing binary operator before token \"{}\"", t.text)));
    }
    Ok(v.is_true())
}

const LEVELS: [&[&str]; 10] = [
    &["||"], &["&&"], &["|"], &["^"], &["&"], &["==", "!="],
    &["<", ">", "<=", ">="], &["<<", ">>"], &["+", "-"], &["*", "/", "%"],
];

impl<'a> Condition<'a> {
    fn error(&self, msg: impl Into<String>) -> Error {
        Error::at(msg, self.at)
    }

    fn peek(&self) -> Option<&'a Token> {
        self.ts.get(self.p)
    }

    fn accept(&mut self, punct: &str) -> bool {
        let found = self.peek().is_some_and(|t| t.is(punct));
        self.p += found as usize;
        found
    }

    fn expect(&mut self, punct: &str) -> Result<(), Error> {
        if self.accept(punct) { Ok(()) } else { Err(self.error(format!("expected '{punct}' in #if expression"))) }
    }

    // live: whether the value is used; a division by zero in a branch that is not taken is no error
    fn conditional(&mut self, live: bool) -> Result<Value, Error> {
        let c = self.binary(0, live)?;
        if !self.accept("?") {
            return Ok(c);
        }
        let a = self.conditional(live && c.is_true())?;
        self.expect(":")?;
        let b = self.conditional(live && !c.is_true())?;
        Ok(Value { v: if c.is_true() { a.v } else { b.v }, unsigned: a.unsigned || b.unsigned })
    }

    fn binary(&mut self, level: usize, live: bool) -> Result<Value, Error> {
        if level == LEVELS.len() {
            return self.unary(live);
        }
        let mut a = self.binary(level + 1, live)?;
        while let Some(t) = self.peek().filter(|t| t.kind == Kind::Punct && LEVELS[level].contains(&&*t.text)) {
            self.p += 1;
            a = match &*t.text {
                "||" => {
                    let b = self.binary(level + 1, live && !a.is_true())?;
                    Value::truth(a.is_true() || b.is_true())
                }
                "&&" => {
                    let b = self.binary(level + 1, live && a.is_true())?;
                    Value::truth(a.is_true() && b.is_true())
                }
                op => {
                    let b = self.binary(level + 1, live)?;
                    self.apply(op, a, b, live)?
                }
            };
        }
        Ok(a)
    }

    fn apply(&self, op: &str, a: Value, b: Value, live: bool) -> Result<Value, Error> {
        let unsigned = a.unsigned || b.unsigned;
        let (x, y) = (a.v, b.v);
        let less = |x: i64, y: i64| if unsigned { (x as u64) < y as u64 } else { x < y };
        let value = |v: i64| Value { v, unsigned };
        Ok(match op {
            "|" => value(x | y),
            "^" => value(x ^ y),
            "&" => value(x & y),
            "==" => Value::truth(x == y),
            "!=" => Value::truth(x != y),
            "<" => Value::truth(less(x, y)),
            ">" => Value::truth(less(y, x)),
            "<=" => Value::truth(!less(y, x)),
            ">=" => Value::truth(!less(x, y)),
            // the type of a shift is that of its left operand
            "<<" => Value { v: if (0..64).contains(&y) { x << y } else { 0 }, unsigned: a.unsigned },
            ">>" => {
                let v = match (a.unsigned, (0..64).contains(&y)) {
                    (true, true) => (x as u64 >> y) as i64,
                    (true, false) => 0,
                    (false, true) => x >> y,
                    (false, false) => x >> 63,
                };
                Value { v, unsigned: a.unsigned }
            }
            "+" => value(x.wrapping_add(y)),
            "-" => value(x.wrapping_sub(y)),
            "*" => value(x.wrapping_mul(y)),
            _ if y == 0 => {
                if live {
                    return Err(self.error("division by zero in #if"));
                }
                value(0)
            }
            "/" => value(if unsigned { (x as u64 / y as u64) as i64 } else { x.wrapping_div(y) }),
            _ => value(if unsigned { (x as u64 % y as u64) as i64 } else { x.wrapping_rem(y) }),
        })
    }

    fn unary(&mut self, live: bool) -> Result<Value, Error> {
        let Some(t) = self.peek() else {
            return Err(self.error("#if expression ends early"));
        };
        self.p += 1;
        match (t.kind, &*t.text) {
            (Kind::Punct, "+") => self.unary(live),
            (Kind::Punct, "-") => self.unary(live).map(|v| Value { v: v.v.wrapping_neg(), ..v }),
            (Kind::Punct, "~") => self.unary(live).map(|v| Value { v: !v.v, ..v }),
            (Kind::Punct, "!") => self.unary(live).map(|v| Value::truth(!v.is_true())),
            (Kind::Punct, "(") => {
                let v = self.conditional(live)?;
                self.expect(")")?;
                Ok(v)
            }
            (Kind::Number, text) => self.number(text),
            (Kind::Char, text) => self.character(text),
            (Kind::Ident, _) => Ok(Value { v: 0, unsigned: false }), // a name that is no macro (6.10.1p4)
            (_, text) => Err(self.error(format!("token \"{text}\" is not valid in #if expressions"))),
        }
    }

    /// An integer constant with its suffixes; one that does not fit `intmax_t` is unsigned, as in gcc.
    fn number(&self, text: &str) -> Result<Value, Error> {
        let digits = text.trim_end_matches(['u', 'U', 'l', 'L']);
        let unsigned = text[digits.len()..].contains(['u', 'U']);
        let (digits, radix) = match digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
            Some(hex) => (hex, 16),
            None if digits.len() > 1 && digits.starts_with('0') => (&digits[1..], 8),
            None => (digits, 10),
        };
        match u64::from_str_radix(digits, radix) {
            Ok(v) => Ok(Value { v: v as i64, unsigned: unsigned || (v as i64) < 0 }),
            Err(_) => Err(self.error(format!("invalid integer constant \"{text}\" in #if"))),
        }
    }

    /// A character constant: its value as an int, plain char signed as on x86-64.
    fn character(&self, text: &str) -> Result<Value, Error> {
        let Some(s) = text.strip_prefix('\'') else {
            return Err(self.error(format!("wide character constants are not supported in #if: {text}")));
        };
        let s = &s[..s.len() - 1];
        let mut chars = s.chars();
        let first = chars.next();
        let v = if let (Some('\\'), Some(c)) = (first, chars.next()) {
            match c {
                'n' => 10,
                't' => 9,
                'r' => 13,
                'a' => 7,
                'b' => 8,
                'f' => 12,
                'v' => 11,
                // (digits that are missing or wrong crash Java's preprocessor; an error here)
                'x' | '0'..='7' => {
                    let parsed = if c == 'x' { i64::from_str_radix(&s[2..], 16) } else { i64::from_str_radix(&s[1..], 8) };
                    parsed.map_err(|_| self.error(format!("invalid character constant {text} in #if")))?
                }
                _ => c as i64,
            }
        } else if let Some(c) = first.filter(|c| s.len() == c.len_utf8() && c.len_utf16() == 1) {
            c as i64
        } else {
            return Err(self.error(format!("multi-character constants are not supported in #if: {text}")));
        };
        Ok(Value { v: v as i8 as i64, unsigned: false })
    }
}
