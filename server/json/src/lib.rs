//! The kit's JSON reader whose values know the line they start on, so that the converter's errors can name
//! the place: the Java of `superdevkit.Json`, rule for rule and message for message. Numbers keep their
//! text, as Java's BigDecimal keeps their exact value.

/// A value and the line it starts on (1-based).
#[derive(Debug, Clone, PartialEq)]
pub struct Value {
    pub v: V,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum V {
    /// the members in the file's order
    Object(Vec<(String, Value)>),
    Array(Vec<Value>),
    Str(String),
    /// the number as written, already checked to be one (see [`Number`])
    Number(Number),
    Bool(bool),
    Null,
}

impl Value {
    pub fn object(&self) -> Option<&[(String, Value)]> {
        if let V::Object(m) = &self.v { Some(m) } else { None }
    }

    pub fn array(&self) -> Option<&[Value]> {
        if let V::Array(a) = &self.v { Some(a) } else { None }
    }
}

/// The member `key` of an object.
pub fn get<'a>(object: &'a [(String, Value)], key: &str) -> Option<&'a Value> {
    object.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// A decimal number as `digits * 10^exp`, exactly, as BigDecimal holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct Number {
    negative: bool,
    /// the digits without leading zeros ("" for zero)
    digits: String,
    exp: i64,
}

impl Number {
    /// Parses what `new BigDecimal(text)` takes: a sign, digits with an optional point (at least one
    /// digit), an optional exponent.
    fn parse(text: &str) -> Option<Number> {
        let b = text.as_bytes();
        let mut i = 0;
        let mut negative = false;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            negative = b[i] == b'-';
            i += 1;
        }
        let mut digits = String::new();
        let mut seen_digit = false;
        let mut fraction = 0i64;
        let mut point = false;
        while i < b.len() {
            match b[i] {
                c @ b'0'..=b'9' => {
                    digits.push(c as char);
                    seen_digit = true;
                    if point {
                        fraction += 1;
                    }
                }
                b'.' if !point => point = true,
                _ => break,
            }
            i += 1;
        }
        if !seen_digit {
            return None;
        }
        let mut exp = 0i64;
        if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
            i += 1;
            let mut sign = 1;
            if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
                if b[i] == b'-' {
                    sign = -1;
                }
                i += 1;
            }
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                exp = exp.saturating_mul(10).saturating_add(i64::from(b[i] - b'0'));
                i += 1;
            }
            if start == i {
                return None;
            }
            exp *= sign;
        }
        if i != b.len() {
            return None;
        }
        let digits = digits.trim_start_matches('0').to_string();
        Some(Number { negative, digits, exp: exp - fraction })
    }

    /// The number times `factor` as a whole number, if it is one and fits into an i32 (Java's
    /// `stripTrailingZeros().scale() <= 0` and `intValueExact`).
    pub fn whole_times(&self, factor: i64) -> Option<i32> {
        if self.digits.is_empty() {
            return Some(0);
        }
        // the digits times the factor, then as many trailing zeros as the exponent takes away
        let mut value: i128 = self.digits.parse::<i128>().ok()?.checked_mul(i128::from(factor))?;
        let mut exp = self.exp;
        while exp < 0 {
            if value % 10 != 0 {
                return None;
            }
            value /= 10;
            exp += 1;
        }
        while exp > 0 {
            value = value.checked_mul(10)?;
            exp -= 1;
        }
        let value = if self.negative { -value } else { value };
        i32::try_from(value).ok()
    }

    /// The number as Java's `BigDecimal.toPlainString` writes it: no exponent, the digits after the
    /// point as written ("3.0" stays "3.0", "1e2" is "100"), no sign on a zero.
    pub fn plain(&self) -> String {
        let zero = self.digits.is_empty();
        let digits = if zero { "0" } else { self.digits.as_str() };
        let sign = if self.negative && !zero { "-" } else { "" };
        if self.exp.unsigned_abs() > 1_000_000 {
            return format!("{sign}{digits}E{}", self.exp); // past any file's numbers; no string of a million zeros
        }
        if self.exp >= 0 {
            return if self.exp == 0 {
                format!("{sign}{digits}")
            } else if zero {
                "0".to_string()
            } else {
                format!("{sign}{digits}{}", "0".repeat(self.exp as usize))
            };
        }
        let scale = self.exp.unsigned_abs() as usize;
        if digits.len() > scale {
            let (whole, part) = digits.split_at(digits.len() - scale);
            format!("{sign}{whole}.{part}")
        } else {
            format!("{sign}0.{}{digits}", "0".repeat(scale - digits.len()))
        }
    }
}

/// A text that is not JSON: "line N: why".
#[derive(Debug, PartialEq)]
pub struct SyntaxError(pub String);

impl std::fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

struct Parser<'a> {
    s: &'a [char],
    i: usize,
    line: usize,
}

fn error(line: usize, message: impl Into<String>) -> SyntaxError {
    SyntaxError(format!("line {line}: {}", message.into()))
}

pub fn parse(text: &str) -> Result<Value, SyntaxError> {
    let chars: Vec<char> = text.chars().collect();
    let mut p = Parser { s: &chars, i: 0, line: 1 };
    p.space();
    let v = p.value()?;
    p.space();
    if p.i < p.s.len() {
        return Err(error(p.line, "text after the end of the JSON value"));
    }
    Ok(v)
}

impl Parser<'_> {
    fn space(&mut self) {
        while self.i < self.s.len() {
            let c = self.s[self.i];
            if c == '\n' {
                self.line += 1;
            } else if c != ' ' && c != '\t' && c != '\r' {
                return;
            }
            self.i += 1;
        }
    }

    fn starts_with(&self, word: &str) -> bool {
        word.chars().enumerate().all(|(k, c)| self.s.get(self.i + k) == Some(&c))
    }

    fn value(&mut self) -> Result<Value, SyntaxError> {
        if self.i >= self.s.len() {
            return Err(error(self.line, "the file ends where a value should be"));
        }
        let at = self.line;
        let c = self.s[self.i];
        if c == '{' {
            self.i += 1;
            let mut m: Vec<(String, Value)> = Vec::new();
            self.space();
            if self.peek('}') {
                return Ok(Value { v: V::Object(m), line: at });
            }
            loop {
                self.space();
                if self.i >= self.s.len() || self.s[self.i] != '"' {
                    return Err(error(self.line, "a member name in quotes expected"));
                }
                let key_line = self.line;
                let key = self.string()?;
                if m.iter().any(|(k, _)| *k == key) {
                    return Err(error(key_line, format!("\"{key}\" twice in one object")));
                }
                self.space();
                self.expect(':')?;
                self.space();
                let v = self.value()?;
                m.push((key, v));
                self.space();
                if self.peek('}') {
                    return Ok(Value { v: V::Object(m), line: at });
                }
                self.expect(',')?;
            }
        }
        if c == '[' {
            self.i += 1;
            let mut a = Vec::new();
            self.space();
            if self.peek(']') {
                return Ok(Value { v: V::Array(a), line: at });
            }
            loop {
                self.space();
                a.push(self.value()?);
                self.space();
                if self.peek(']') {
                    return Ok(Value { v: V::Array(a), line: at });
                }
                self.expect(',')?;
            }
        }
        if c == '"' {
            return Ok(Value { v: V::Str(self.string()?), line: at });
        }
        for (word, v) in [("true", V::Bool(true)), ("false", V::Bool(false)), ("null", V::Null)] {
            if self.starts_with(word) {
                self.i += word.len();
                return Ok(Value { v, line: at });
            }
        }
        let start = self.i;
        while self.i < self.s.len() && "+-0123456789.eE".contains(self.s[self.i]) {
            self.i += 1;
        }
        if start == self.i {
            return Err(error(self.line, format!("unexpected '{c}'")));
        }
        let text: String = self.s[start..self.i].iter().collect();
        match Number::parse(&text) {
            Some(n) => Ok(Value { v: V::Number(n), line: at }),
            None => Err(error(self.line, format!("not a number: {text}"))),
        }
    }

    fn peek(&mut self, c: char) -> bool {
        if self.i < self.s.len() && self.s[self.i] == c {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: char) -> Result<(), SyntaxError> {
        if self.peek(c) { Ok(()) } else { Err(error(self.line, format!("'{c}' expected"))) }
    }

    fn string(&mut self) -> Result<String, SyntaxError> {
        self.i += 1; // the opening quote
        // UTF-16 units, as Java's chars, so that \u escapes of surrogate pairs come out as Java has them
        let mut units: Vec<u16> = Vec::new();
        loop {
            if self.i >= self.s.len() || self.s[self.i] == '\n' {
                return Err(error(self.line, "a string is not closed"));
            }
            let c = self.s[self.i];
            self.i += 1;
            if c == '"' {
                return Ok(String::from_utf16_lossy(&units));
            }
            if c != '\\' {
                let mut buf = [0u16; 2];
                units.extend_from_slice(c.encode_utf16(&mut buf));
                continue;
            }
            if self.i >= self.s.len() {
                return Err(error(self.line, "a string is not closed"));
            }
            let e = self.s[self.i];
            self.i += 1;
            let unit = match e {
                '"' | '\\' | '/' => e as u16,
                'n' => 0x0A,
                't' => 0x09,
                'r' => 0x0D,
                'b' => 0x08,
                'f' => 0x0C,
                'u' => {
                    let hex: String = self.s.get(self.i..self.i + 4).map(|h| h.iter().collect()).unwrap_or_default();
                    let Ok(unit) = u16::from_str_radix(&hex, 16) else {
                        return Err(error(self.line, "\\u needs four hex digits"));
                    };
                    if hex.starts_with(['+', '-']) {
                        return Err(error(self.line, "\\u needs four hex digits"));
                    }
                    self.i += 4;
                    unit
                }
                _ => return Err(error(self.line, format!("unknown escape \\{e}"))),
            };
            units.push(unit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_know_their_lines() {
        let v = parse("{\n \"a\": 1,\n \"b\": [true,\n  \"x\"]\n}").unwrap();
        let o = v.object().unwrap();
        assert_eq!(v.line, 1);
        assert_eq!(get(o, "a").unwrap().line, 2);
        let b = get(o, "b").unwrap();
        assert_eq!(b.line, 3);
        assert_eq!(b.array().unwrap()[1].line, 4);
    }

    #[test]
    fn numbers_are_exact() {
        let n = |t: &str| match parse(t).unwrap().v {
            V::Number(n) => n,
            other => panic!("{other:?}"),
        };
        assert_eq!(n("16000").whole_times(1), Some(16000));
        assert_eq!(n("16000.0").whole_times(1), Some(16000));
        assert_eq!(n("1.6e4").whole_times(1), Some(16000));
        assert_eq!(n("2.5").whole_times(1), None);
        assert_eq!(n("2.5").whole_times(2), Some(5));
        assert_eq!(n("-3").whole_times(2), Some(-6));
        assert_eq!(n("0.25").whole_times(2), None);
        assert_eq!(n("1e400").whole_times(1), None);
        assert_eq!(n("0").whole_times(1), Some(0));
    }

    #[test]
    fn plain_is_javas_to_plain_string() {
        let plain = |t: &str| match parse(t).unwrap().v {
            V::Number(n) => n.plain(),
            other => panic!("{other:?}"),
        };
        for (text, java) in [
            ("3", "3"), ("3.0", "3.0"), ("0.5", "0.5"), ("-0.25", "-0.25"), ("1e2", "100"), ("1.5e1", "15"),
            ("2.50", "2.50"), ("0", "0"), ("-0", "0"), ("0.0", "0.0"), ("0e3", "0"), ("5e-3", "0.005"), ("-12.5E-1", "-1.25"),
        ] {
            assert_eq!(plain(text), java, "{text}");
        }
    }

    #[test]
    fn errors_are_javas() {
        assert_eq!(parse("{\"a\": 1, \"a\": 2}").unwrap_err().0, "line 1: \"a\" twice in one object");
        assert_eq!(parse("[1,\n2,]").unwrap_err().0, "line 2: unexpected ']'");
        assert_eq!(parse("{\"a\" 1}").unwrap_err().0, "line 1: ':' expected");
        assert_eq!(parse("\"abc").unwrap_err().0, "line 1: a string is not closed");
        assert_eq!(parse("1 2").unwrap_err().0, "line 1: text after the end of the JSON value");
        assert_eq!(parse("1.2.3").unwrap_err().0, "line 1: not a number: 1.2.3");
        assert_eq!(parse("").unwrap_err().0, "line 1: the file ends where a value should be");
        assert_eq!(parse("\"\\q\"").unwrap_err().0, "line 1: unknown escape \\q");
    }

    #[test]
    fn strings_unescape() {
        assert_eq!(parse(r#""a\nb\u00e9\"""#).unwrap().v, V::Str("a\nbé\"".into()));
        assert_eq!(parse(r#""\ud83d\ude00""#).unwrap().v, V::Str("😀".into()));
    }
}
