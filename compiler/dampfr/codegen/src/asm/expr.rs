//! An expression of ca65 source as dampf's assembler reads it. Ported from `dampf.asm.Expr`
//! (~296 Java LOC). Covers: hex `$`, binary `%`, decimal and `'c'` numbers; symbols with `::`
//! scopes, cheap-local `@x` and unnamed `:+`/`:-`; binary `+ - * / & | ^ << >>`; unary
//! `- < > ^ ~`; parentheses; the functions `.loword .hiword .bankbyte .lobyte .hibyte`.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    Num(i64),
    Sym(String),
    Unary(String, Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
}

impl Expr {
    pub fn num(v: i64) -> Self { Expr::Num(v) }
    pub fn sym(s: impl Into<String>) -> Self { Expr::Sym(s.into()) }
    pub fn unary(op: impl Into<String>, e: Expr) -> Self { Expr::Unary(op.into(), Box::new(e)) }
    pub fn binary(op: impl Into<String>, a: Expr, b: Expr) -> Self { Expr::Binary(op.into(), Box::new(a), Box::new(b)) }

    /// Evaluates with a lookup; `None` if any symbol is unknown.
    pub fn eval<F: FnMut(&str) -> Option<i64>>(&self, lookup: &mut F) -> Option<i64> {
        match self {
            Expr::Num(n) => Some(*n),
            Expr::Sym(s) => lookup(s),
            Expr::Unary(op, e) => {
                let v = e.eval(lookup)?;
                Some(match op.as_str() {
                    "-" => v.wrapping_neg(),
                    "~" => !v,
                    "<" | ".lobyte" => v & 0xFF,
                    ">" | ".hibyte" => (v >> 8) & 0xFF,
                    "^" | ".bankbyte" => (v >> 16) & 0xFF,
                    ".loword" => v & 0xFFFF,
                    ".hiword" => (v >> 16) & 0xFFFF,
                    _ => panic!("unknown unary op {op}"),
                })
            }
            Expr::Binary(op, a, b) => {
                let x = a.eval(lookup)?;
                let y = b.eval(lookup)?;
                Some(match op.as_str() {
                    "+" => x.wrapping_add(y),
                    "-" => x.wrapping_sub(y),
                    "*" => x.wrapping_mul(y),
                    "/" => x.checked_div(y)?,
                    "&" => x & y,
                    "|" => x | y,
                    "^" => x ^ y,
                    "<<" => x.wrapping_shl(y as u32),
                    ">>" => x.wrapping_shr(y as u32),
                    _ => panic!("unknown binary op {op}"),
                })
            }
        }
    }

    /// Applies `f` to every symbol name, replacing it with the returned expression.
    pub fn map_symbols<F: FnMut(&str) -> Expr>(self, f: &mut F) -> Expr {
        match self {
            Expr::Num(_) => self,
            Expr::Sym(ref s) => f(s),
            Expr::Unary(op, e) => Expr::Unary(op, Box::new(e.map_symbols(f))),
            Expr::Binary(op, a, b) => Expr::Binary(op, Box::new(a.map_symbols(f)), Box::new(b.map_symbols(f))),
        }
    }

    /// Whether the outermost function truncates the value (no range check at assembly time).
    pub fn truncates(&self) -> bool {
        matches!(self,
            Expr::Unary(op, _) if matches!(op.as_str(),
                "<" | ">" | "^" | ".lobyte" | ".hibyte" | ".bankbyte" | ".loword" | ".hiword"))
    }
}

/// Parse the whole string as an expression. An error says what is wrong, without the place (the
/// assembler adds the line).
pub fn parse(text: &str) -> Result<Expr, String> {
    let mut p = Parser { text, s: text.as_bytes(), pos: 0 };
    let e = p.or()?;
    p.skip();
    if p.pos != p.s.len() {
        return Err(format!("cannot read the expression '{text}' at {}", p.pos));
    }
    Ok(e)
}

struct Parser<'a> {
    text: &'a str,
    s: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn skip(&mut self) {
        while self.pos < self.s.len() && self.s[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn starts_with(&self, t: &str) -> bool {
        self.s.len() >= self.pos + t.len() && &self.s[self.pos..self.pos + t.len()] == t.as_bytes()
    }

    fn eat(&mut self, t: &str) -> bool {
        self.skip();
        if self.starts_with(t) {
            self.pos += t.len();
            true
        } else {
            false
        }
    }

    fn or(&mut self) -> Result<Expr, String> {
        let mut e = self.xor()?;
        loop {
            self.skip();
            if self.starts_with("||") { return Err(format!("|| is not supported: {}", self.text)); }
            if self.eat("|") {
                e = Expr::binary("|", e, self.xor()?);
            } else {
                return Ok(e);
            }
        }
    }

    fn xor(&mut self) -> Result<Expr, String> {
        let mut e = self.and()?;
        while self.eat("^") {
            e = Expr::binary("^", e, self.and()?);
        }
        Ok(e)
    }

    fn and(&mut self) -> Result<Expr, String> {
        let mut e = self.shift()?;
        loop {
            self.skip();
            if self.starts_with("&&") { return Err(format!("&& is not supported: {}", self.text)); }
            if self.eat("&") {
                e = Expr::binary("&", e, self.shift()?);
            } else {
                return Ok(e);
            }
        }
    }

    fn shift(&mut self) -> Result<Expr, String> {
        let mut e = self.sum()?;
        loop {
            if self.eat("<<") {
                e = Expr::binary("<<", e, self.sum()?);
            } else if self.eat(">>") {
                e = Expr::binary(">>", e, self.sum()?);
            } else {
                return Ok(e);
            }
        }
    }

    fn sum(&mut self) -> Result<Expr, String> {
        let mut e = self.product()?;
        loop {
            self.skip();
            if self.pos < self.s.len() && self.s[self.pos] == b':' {
                return Ok(e);
            }
            if self.eat("+") {
                e = Expr::binary("+", e, self.product()?);
            } else if self.eat("-") {
                e = Expr::binary("-", e, self.product()?);
            } else {
                return Ok(e);
            }
        }
    }

    fn product(&mut self) -> Result<Expr, String> {
        let mut e = self.unary()?;
        loop {
            if self.eat("*") {
                e = Expr::binary("*", e, self.unary()?);
            } else if self.eat("/") {
                let by = self.unary()?;
                if by.eval(&mut |_| None) == Some(0) {
                    return Err("/ by zero".to_string());
                }
                e = Expr::binary("/", e, by);
            } else {
                return Ok(e);
            }
        }
    }

    fn unary(&mut self) -> Result<Expr, String> {
        self.skip();
        for op in ["-", "~", "<", ">", "^"] {
            if self.starts_with(op) && !self.starts_with("<<") && !self.starts_with(">>") {
                self.pos += op.len();
                return Ok(Expr::unary(op, self.unary()?));
            }
        }
        if self.starts_with("+") {
            self.pos += 1;
            return self.unary();
        }
        self.primary()
    }

    fn primary(&mut self) -> Result<Expr, String> {
        self.skip();
        if self.pos >= self.s.len() {
            return Err(format!("an expression ends early: {}", self.text));
        }
        let c = self.s[self.pos];
        if c == b'(' {
            self.pos += 1;
            let e = self.or()?;
            if !self.eat(")") { return Err(format!("missing ')': {}", self.text)); }
            return Ok(e);
        }
        if c == b'.' {
            let start = self.pos;
            self.pos += 1;
            while self.pos < self.s.len() && (self.s[self.pos] as char).is_ascii_alphabetic() {
                self.pos += 1;
            }
            let f = std::str::from_utf8(&self.s[start..self.pos]).unwrap().to_lowercase();
            if !self.eat("(") { return Err(format!("expected '(' after {f}: {}", self.text)); }
            let e = self.or()?;
            if !self.eat(")") { return Err(format!("missing ')': {}", self.text)); }
            return match f.as_str() {
                ".loword" | ".hiword" | ".bankbyte" | ".lobyte" | ".hibyte" => Ok(Expr::unary(f, e)),
                _ => Err(format!("the function {f} is not supported: {}", self.text)),
            };
        }
        if c == b'$' {
            self.pos += 1;
            let start = self.pos;
            while self.pos < self.s.len() && (self.s[self.pos] as char).is_ascii_hexdigit() {
                self.pos += 1;
            }
            return self.number(start, 16);
        }
        if c == b'%' {
            self.pos += 1;
            let start = self.pos;
            while self.pos < self.s.len() && (self.s[self.pos] == b'0' || self.s[self.pos] == b'1') {
                self.pos += 1;
            }
            return self.number(start, 2);
        }
        if c.is_ascii_digit() {
            let start = self.pos;
            while self.pos < self.s.len() && self.s[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            return self.number(start, 10);
        }
        if c == b'\'' {
            // one character between quotes, its value as in Java (a UTF-16 unit)
            let mut rest = self.text[self.pos + 1..].encode_utf16();
            let mut after = self.text[self.pos + 1..].char_indices().skip(1);
            if let (Some(v), Some((i, '\''))) = (rest.next(), after.next()) {
                self.pos += i + 2;
                return Ok(Expr::num(v as i64));
            }
        }
        if c == b':' {
            let start = self.pos;
            self.pos += 1;
            while self.pos < self.s.len() && (self.s[self.pos] == b'+' || self.s[self.pos] == b'-') {
                self.pos += 1;
            }
            if self.pos < self.s.len() && self.s[self.pos] == b':' {
                self.pos += 1;
                return Ok(Expr::sym(format!("::{}", self.read_name())));
            }
            return Ok(Expr::sym(std::str::from_utf8(&self.s[start..self.pos]).unwrap().to_string()));
        }
        if (c as char).is_ascii_alphabetic() || c == b'_' || c == b'@' {
            return Ok(Expr::sym(self.read_name()));
        }
        Err(format!("cannot read '{}' in {}", &self.text[self.pos..], self.text))
    }

    /// The digits from `start` to here as a number.
    fn number(&self, start: usize, radix: u32) -> Result<Expr, String> {
        let digits = &self.text[start..self.pos];
        i64::from_str_radix(digits, radix).map(Expr::num)
            .map_err(|_| format!("cannot read the number '{digits}' in {}", self.text))
    }

    fn read_name(&mut self) -> String {
        let start = self.pos;
        while self.pos < self.s.len() {
            let c = self.s[self.pos];
            if (c as char).is_ascii_alphanumeric() || c == b'_' || c == b'@' {
                self.pos += 1;
            } else if c == b':' && self.starts_with("::") && self.pos + 2 < self.s.len()
                && ((self.s[self.pos + 2] as char).is_ascii_alphabetic() || self.s[self.pos + 2] == b'_')
            {
                self.pos += 2;
            } else {
                break;
            }
        }
        std::str::from_utf8(&self.s[start..self.pos]).unwrap().to_string()
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Expr::Num(n) => write!(f, "{n}"),
            Expr::Sym(s) => f.write_str(s),
            Expr::Unary(op, e) => write!(f, "{op}({e})"),
            Expr::Binary(op, a, b) => write!(f, "({a} {op} {b})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        let mut none = |_: &str| None;
        assert_eq!(parse("$FF").unwrap().eval(&mut none), Some(0xFF));
        assert_eq!(parse("42").unwrap().eval(&mut none), Some(42));
        assert_eq!(parse("%1010").unwrap().eval(&mut none), Some(10));
        assert_eq!(parse("'A'").unwrap().eval(&mut none), Some(65));
    }

    #[test]
    fn arithmetic() {
        let mut none = |_: &str| None;
        assert_eq!(parse("$80 + 1").unwrap().eval(&mut none), Some(0x81));
        assert_eq!(parse("3 * 4 + 2").unwrap().eval(&mut none), Some(14));
        assert_eq!(parse("1 << 8").unwrap().eval(&mut none), Some(256));
    }

    #[test]
    fn unary_byte_ops() {
        let mut none = |_: &str| None;
        assert_eq!(parse("<$1234").unwrap().eval(&mut none), Some(0x34));
        assert_eq!(parse(">$1234").unwrap().eval(&mut none), Some(0x12));
        assert_eq!(parse("^$7F1234").unwrap().eval(&mut none), Some(0x7F));
        assert_eq!(parse(".loword($123456)").unwrap().eval(&mut none), Some(0x3456));
        assert_eq!(parse(".hiword($123456)").unwrap().eval(&mut none), Some(0x12));
    }

    #[test]
    fn symbols_and_lookup() {
        let e = parse("dampf_regs+2").unwrap();
        let v = e.eval(&mut |n| if n == "dampf_regs" { Some(0x10) } else { None });
        assert_eq!(v, Some(0x12));
    }

    #[test]
    fn malformed_expressions_are_errors() {
        for text in ["", "1 +", "(1", "$", "%2", "a b", "1 || 2", ".sizeof(x)", "'a", "#1", "1/0", "99999999999999999999"] {
            assert!(parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn truncates_marks_byte_funcs() {
        assert!(parse("<$ff").unwrap().truncates());
        assert!(parse(".loword(x)").unwrap().truncates());
        assert!(!parse("$ff").unwrap().truncates());
        assert!(!parse("a + b").unwrap().truncates());
    }
}
