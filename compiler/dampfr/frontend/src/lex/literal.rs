//! Constants and string literals: where one ends (the rules of Java's `CLexer.g4`), and what it is
//! (`AstBuilder.integerConstant`, `characterConstant` and `unescape`). One that Java's grammar takes
//! and dampf refuses becomes a [`TokKind::Refused`], so that the parser reports it where it is used.

use super::{IntSuffix, Text, TokKind};

fn refused(message: impl Into<String>) -> TokKind {
    TokKind::Refused { message: message.into(), subset: false }
}

fn outside_subset(message: impl Into<String>) -> TokKind {
    TokKind::Refused { message: message.into(), subset: true }
}

/// The length of the run of bytes at the start of `s` that `is` takes.
fn run(s: &str, is: impl Fn(&u8) -> bool) -> usize {
    s.bytes().take_while(is).count()
}

/// The same with C23's digit separators, a `'` between two digits.
fn digits(s: &str, is: impl Fn(&u8) -> bool) -> usize {
    let b = s.as_bytes();
    let mut n = run(s, &is);
    while n > 0 && b.get(n) == Some(&b'\'') && b.get(n + 1).is_some_and(&is) {
        n += 1 + run(&s[n + 1..], &is);
    }
    n
}

/// The number at the start of `s`, which begins with a digit or with `.` and a digit: its length and
/// its token.
pub(super) fn number(s: &str) -> (usize, TokKind) {
    if let Some(n) = floating(s) {
        return (n, outside_subset("not supported yet: this constant"));
    }
    let radix_prefix = |p: [&str; 2]| p.iter().any(|p| s.starts_with(p));
    if radix_prefix(["0b", "0B"]) {
        let n = digits(&s[2..], |b| matches!(b, b'0' | b'1'));
        if n > 0 {
            return (2 + n, integer(&s[..2 + n]));
        }
    }
    let hex = if radix_prefix(["0x", "0X"]) { digits(&s[2..], u8::is_ascii_hexdigit) } else { 0 };
    let n = if hex > 0 {
        2 + hex
    } else if s.starts_with('0') {
        let octal = digits(s, |b| matches!(b, b'0'..=b'7'));
        let all = run(s, u8::is_ascii_digit);
        if all > octal {
            return (all, integer(&s[..all])); // 08: a number that is not one
        }
        octal
    } else {
        digits(s, u8::is_ascii_digit)
    };
    let suffixes = ["ull", "uLL", "ul", "uL", "u", "llu", "LLu", "lu", "Lu", "ll", "LL", "l", "L"];
    let rest = &s[n..];
    let suffix = suffixes.iter().map(|x| x.len()).filter(|k| {
        rest.get(..*k).is_some_and(|r| suffixes.contains(&r.replace('U', "u").as_str()))
    }).max().unwrap_or(0);
    (n + suffix, integer(&s[..n + suffix]))
}

/// The length of a floating constant at the start of `s`.
fn floating(s: &str) -> Option<usize> {
    let hex = s.starts_with("0x") || s.starts_with("0X");
    let is_digit: fn(&u8) -> bool = if hex { u8::is_ascii_hexdigit } else { u8::is_ascii_digit };
    let start = if hex { 2 } else { 0 };
    let mut n = start + run(&s[start..], is_digit);
    let point = s[n..].starts_with('.');
    if point {
        n += 1 + run(&s[n + 1..], is_digit);
    }
    let marks = if hex { ['p', 'P'] } else { ['e', 'E'] };
    let exponent = s[n..].strip_prefix(marks).and_then(|r| {
        let sign = usize::from(r.starts_with(['+', '-']));
        let k = run(&r[sign..], u8::is_ascii_digit);
        (k > 0).then_some(1 + sign + k)
    });
    if exponent.is_none() && (hex || !point) {
        return None;
    }
    n += exponent.unwrap_or(0);
    Some(n + usize::from(s[n..].starts_with(['f', 'F', 'l', 'L'])))
}

/// An integer constant with its C type, as on x86-64 (C99 6.4.4.1).
fn integer(token: &str) -> TokKind {
    let text = token.to_ascii_lowercase().replace('\'', "");
    let number = text.trim_end_matches(['u', 'l']);
    if text[number.len()..].contains('l') {
        return outside_subset("the 'l' suffix is not supported: on the PC it makes a 64-bit long");
    }
    let unsigned = number.len() < text.len();
    let (radix, number) = match number.get(..2) {
        Some("0x") => (16, &number[2..]),
        Some("0b") => (2, &number[2..]),
        Some(_) if number.starts_with('0') => (8, &number[1..]),
        _ => (10, number),
    };
    let Ok(value) = i64::from_str_radix(number, radix) else {
        return refused(format!("integer constant '{token}' is too large"));
    };
    if !unsigned && value <= i32::MAX as i64 {
        TokKind::IntLit(value as u64, IntSuffix::None)
    } else if (unsigned || radix != 10) && value <= u32::MAX as i64 {
        TokKind::IntLit(value as u64, IntSuffix::U)
    } else {
        refused(format!("integer constant '{token}' does not fit in 32 bits (on the PC it would be a 64-bit long)"))
    }
}

/// The length of what stands between two `quote`s at the start of `s`, with the second one; an error
/// where the line or the file ends first, or at an escape C does not have.
fn quoted(s: &str, quote: u8) -> Result<usize, String> {
    let b = s.as_bytes();
    let unterminated = || Err(format!("unterminated {}", if quote == b'"' { "string literal" } else { "char literal" }));
    let mut n = 0;
    loop {
        match b.get(n) {
            Some(q) if *q == quote => return Ok(n + 1),
            Some(b'\\') => {
                let e = b.get(n + 1).copied().unwrap_or(0);
                let known = matches!(e, b'\'' | b'"' | b'?' | b'a' | b'b' | b'f' | b'n' | b'r' | b't' | b'v' | b'\\' | b'0'..=b'7' | b'u' | b'U')
                    || e == b'x' && b.get(n + 2).is_some_and(u8::is_ascii_hexdigit)
                    || quote == b'"' && e == b'\n';
                if !known {
                    return Err(format!("unknown escape \\{}", e as char));
                }
                n += 2;
            }
            None | Some(b'\n' | b'\r') => return unterminated(),
            Some(_) => n += 1,
        }
    }
}

/// The character constant at the start of `s`, which may have a prefix (`L'a'`).
pub(super) fn character(s: &str) -> Result<(usize, TokKind), String> {
    let open = s.find('\'').unwrap_or(0) + 1;
    let n = open + quoted(&s[open..], b'\'')?;
    let body = &s[open..n - 1];
    if body.is_empty() {
        return Err("an empty character constant".to_string());
    }
    if open > 1 {
        return Ok((n, outside_subset("wide character constants are not supported")));
    }
    let value = match body {
        "\\n" => 10,
        "\\t" => 9,
        "\\r" => 13,
        "\\0" => 0,
        "\\\\" | "\\'" | "\\\"" => body.as_bytes()[1] as u32,
        _ if body.starts_with("\\x") && body[2..].bytes().all(|b| b.is_ascii_hexdigit()) =>
            u32::from_str_radix(&body[2..], 16).unwrap_or(u32::MAX),
        _ if body.starts_with('\\') =>
            return Ok((n, outside_subset(format!("character constant {} is not supported", &s[..n])))),
        _ if body.encode_utf16().count() == 1 => body.chars().next().map_or(0, |c| c as u32),
        _ => return Ok((n, outside_subset("multi-character constants are not supported"))),
    };
    Ok((n, if value > 127 {
        outside_subset("character constants above 127 are not supported (their value depends on the signedness of char)")
    } else {
        TokKind::CharLit(value)
    }))
}

/// Whether a string literal starts here, with or without a prefix (`u8"a"`).
pub(super) fn at_string(s: &str) -> bool {
    ["\"", "u8\"", "u\"", "U\"", "L\""].iter().any(|p| s.starts_with(p))
}

/// The string literal at the start of `s`, with the ones that only white space separates from it.
pub(super) fn string(s: &str) -> Result<(usize, TokKind), String> {
    let mut n = 0;
    let mut pieces = Vec::new();
    while at_string(s[n..].trim_start_matches([' ', '\t', '\n', '\r'])) {
        n = s.len() - s[n..].trim_start_matches([' ', '\t', '\n', '\r']).len();
        let open = n + s[n..].find('"').unwrap_or(0) + 1;
        let end = open + quoted(&s[open..], b'"')?;
        pieces.push((open == n + 1).then_some(&s[open..end - 1]));
        n = end;
    }
    let mut content = Text::default();
    for piece in pieces {
        let Some(piece) = piece else {
            return Ok((n, refused(format!("wide and unicode string literals are not supported: {}", &s[..n]))));
        };
        if let Err(message) = unescape(piece, &mut content) {
            return Ok((n, refused(message)));
        }
    }
    Ok((n, TokKind::StringLit(content)))
}

/// Adds what a string stands for; the error is why dampf does not take it.
fn unescape(s: &str, out: &mut Text) -> Result<(), String> {
    // a number with so many digits, which gcc would cut off and clang refuses
    let number = |digits: &str, radix, prefix| match u32::from_str_radix(digits.trim_start_matches('0'), radix) {
        Ok(value) if value <= 0xFF => Ok(value as u8),
        Err(_) if digits.bytes().all(|b| b == b'0') => Ok(0),
        _ => Err(format!("escape \\{prefix}{digits} does not fit in a byte")),
    };
    let mut rest = s.chars();
    while let Some(c) = rest.next() {
        if c == char::REPLACEMENT_CHARACTER { // what the preprocessor reads where a file is not UTF-8
            return Err("a character of the string is not UTF-8 (save the file as UTF-8)".to_string());
        }
        if c != '\\' {
            out.shown.push(c);
            out.bytes.extend(c.encode_utf8(&mut [0; 4]).as_bytes());
            continue;
        }
        let after = rest.as_str();
        let byte = match rest.next().unwrap_or('\\') {
            'n' => b'\n',
            't' => b'\t',
            'r' => b'\r',
            '0'..='7' => { // one to three octal digits (C99 6.4.4.4)
                let n = run(after, |b| matches!(b, b'0'..=b'7')).min(3);
                rest = after[n..].chars();
                number(&after[..n], 8, "")?
            }
            same @ ('\\' | '\'' | '"') => same as u8,
            'x' => {
                let hex = rest.as_str();
                let n = run(hex, u8::is_ascii_hexdigit);
                rest = hex[n..].chars();
                number(&hex[..n], 16, "x")?
            }
            other => return Err(format!("escape \\{other} is not supported")),
        };
        out.shown.push(byte as char);
        out.bytes.push(byte);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int(v: u64) -> TokKind { TokKind::IntLit(v, IntSuffix::None) }

    #[test]
    fn a_number_ends_where_javas_grammar_ends_it() {
        for (text, length, kind) in [
            ("1'000'000;", 9, int(1_000_000)), ("0xFF'FF u", 7, int(0xFFFF)), ("0b1010'1010", 11, int(0xAA)),
            ("0'7'7'7", 7, int(0o777)), ("0b2", 1, int(0)), ("0x;", 1, int(0)), ("1uu", 2, TokKind::IntLit(1, IntSuffix::U)),
            ("0x80000000", 10, TokKind::IntLit(0x8000_0000, IntSuffix::U)), ("1x", 1, int(1)),
        ] {
            assert_eq!(number(text), (length, kind), "{text}");
        }
        for text in ["1.5", ".5", "1e3", "1.5f", "1.", "0x1p3"] {
            assert_eq!(number(text), (text.len(), outside_subset("not supported yet: this constant")), "{text}");
        }
    }

    #[test]
    fn strings_are_joined_and_unescaped() {
        for (literal, shown, bytes) in [
            ("\"a\\x41\" \n \"\\0012\"", "aA\x012", &b"aA\x012"[..]), ("\"\\0\"", "\0", b"\0"), ("\"\\08\"", "\x008", b"\x008"),
            ("\"\\1\"", "\x01", b"\x01"), ("\"\\012x\"", "\nx", b"\nx"), ("\"\\1011\"", "A1", b"A1"),
            ("\"\\0\" \"12\"", "\x0012", b"\x0012"), ("\"\\x41\" \"1\"", "A1", b"A1"),
            ("\"\\377\\x00ff\\x0\"", "\u{ff}\u{ff}\0", b"\xff\xff\0"),
            ("\"a\u{e4}\u{20ac}\u{1f600}\\xe4\"", "a\u{e4}\u{20ac}\u{1f600}\u{e4}", b"a\xc3\xa4\xe2\x82\xac\xf0\x9f\x98\x80\xe4"),
        ] {
            let text = Text { shown: shown.to_string(), bytes: bytes.to_vec() };
            assert_eq!(string(literal), Ok((literal.len(), TokKind::StringLit(text))), "{literal}");
        }
        for (literal, message) in [
            ("\"\\400\"", "escape \\400 does not fit in a byte"), ("\"\\x141\"", "escape \\x141 does not fit in a byte"),
            ("\"\\x1234567890\"", "escape \\x1234567890 does not fit in a byte"), ("\"\\a\"", "escape \\a is not supported"),
            ("\"\u{fffd}\"", "a character of the string is not UTF-8 (save the file as UTF-8)"),
        ] {
            assert_eq!(string(literal), Ok((literal.len(), refused(message))), "{literal}");
        }
        assert!(string("\"a\\q\"").is_err());
        assert!(matches!(string("\"a\" L\"b\""), Ok((8, TokKind::Refused { message, .. })) if message.ends_with("\"a\" L\"b\"")));
    }
}
