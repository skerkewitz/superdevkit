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
