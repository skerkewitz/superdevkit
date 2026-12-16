//! The rules for plain `char`, which is text: what a program may do with one, and the messages for the rest. The
//! cases are those of `dampf.frontend.PlainCharTest`.

mod support;

const HEAD: &str = r#"#include <stdint.h>
char c, d, buf[8];
const char *s = "TEXT";
uint8_t u, table[256];
int8_t i8;
int16_t i16;
uint16_t u16;
int32_t i32;
static char pass(char x) { return x; }
static void take16(int16_t v) { i16 = v; }
"#;

/// The front end on `top` and a `test_main` with this body: the first error's message, if any.
fn build(top: &str, body: &str) -> Option<String> {
    support::one("plain_char", &format!("{HEAD}{top}void test_main(void) {{\n{body}\n}}\n")).err().map(|e| e[0].msg.clone())
}

fn fails(body: &str) -> String { build("", body).unwrap_or_else(|| panic!("allowed: {body}")) }

#[test]
fn allowed() {
    for body in [
        // copying, also through parameters, results and arrays
        "d = c;", "buf[0] = c;", "buf[1] = *s;", "c = pass(d);", "c = s[2];", "char e = c; d = e;",
        // stored from a number: the same byte on every PC
        "c = 'a';", "c = (char)('0' + u % 10);", "c = 200;", "c = u;", "c = (char)i16;", "buf[2] = 0;",
        // converted to another 8-bit type
        "u = c;", "i8 = c;", "u = (uint8_t)c;", "i8 = (int8_t)*s;",
        // == and != against a char or a constant from 0 to 127
        "u = c == 'a';", "u = c != '\\0';", "u = c == 0;", "u = 'x' == c;", "u = c == d;", "u = *s != buf[0];",
        "u = c == 127;",
        // tests for zero
        "if (c) { u = 1; }", "while (*s) { s++; }", "u = !c;", "u = c && d;", "u = c || u;", "u = c ? 1 : 2;",
        "for (; *s != 0; s++) { }",
        // switch with case values from 0 to 127
        "switch (c) { case 'a': u = 1; break; case '\\n': u = 2; break; default: break; }",
        // the pointer, not the char
        "s = s + 1;", "u = (uint8_t)(s - (const char *)buf);", "s++;", "c = *(s + 2);",
        // the number through a cast to an 8-bit type
        "u = (uint8_t)((uint8_t)c - '0');", "i16 = (int16_t)(uint8_t)c;", "u = table[(uint8_t)c];",
        "u = (uint8_t)c >= '0' && (uint8_t)c <= '9';", "i16 = i8 = c;",
        // no value is read
        "u = sizeof c;", "u = sizeof(char);", "char *p = &c; *p = 'b';",
        // int8_t is a number, not text
        "i8 = (int8_t)(i8 + 1); u = (uint8_t)(i8 >> 1); i16 = i8;",
    ] {
        assert_eq!(build("", body), None, "{body}");
    }
}

#[test]
fn rejected() {
    for body in [
        // arithmetic
        "i16 = c + 1;", "u = (uint8_t)(c - '0');", "u = (uint8_t)(c - ' ');", "i16 = c * 2;", "i16 = c / 2;",
        "i16 = c % 10;", "i16 = 1 + c;", "i16 = -c;", "i16 = +c;",
        // shifts and bit operations
        "i16 = c << 1;", "i16 = c >> 1;", "u = (uint8_t)(c & 0x7f);", "i16 = c | 1;", "i16 = c ^ d;", "i16 = ~c;",
        // relational comparisons
        "u = c < 'a';", "u = c <= 'z';", "u = c > 0;", "u = c >= ' ';", "u = d < c;",
        // == and != against a number that is not a char or a constant from 0 to 127
        "u = c == -1;", "u = c == 200;", "u = c != u;", "u = i8 == c;",
        // changing a char in place
        "c++;", "++c;", "c--;", "--c;", "c += 1;", "c -= 'a';", "c |= 0x20;", "d = c++;",
        // as an index or a pointer offset
        "u = table[c];", "u = table[*s];", "s = s + c;",
        // conversions to a wider type
        "i16 = c;", "u16 = *s;", "i32 = c;", "take16(c);",
        // ?: with a char branch has the type int
        "c = u ? c : ' ';",
    ] {
        let msg = fails(body);
        assert!(msg.contains("plain char is text") && msg.contains("use uint8_t or int8_t"), "{body}: {msg}");
    }
}

#[test]
fn the_message_names_the_variable() {
    let msg = fails("i16 = d + 1;");
    assert!(msg.ends_with("cast the char: (uint8_t)d"), "{msg}");
}

#[test]
fn a_cast_to_a_wider_type_is_rejected() {
    for body in ["i16 = (int16_t)c;", "u16 = (uint16_t)*s;", "i32 = (int32_t)buf[0];", "s = (const char *)c;"] {
        let msg = fails(body);
        assert!(msg.contains("a cast of a plain char to") && msg.contains("cast to uint8_t or int8_t first"), "{body}: {msg}");
    }
}

#[test]
fn a_switch_on_a_char_needs_case_values_from_0_to_127() {
    let msg = fails("switch (c) { case 'a': break; case -1: break; }");
    assert!(msg.contains("case -1 on a plain char") && msg.contains("or switch on (uint8_t)"), "{msg}");
    let msg = fails("switch (*s) { case 200: break; }");
    assert!(msg.contains("case 200 on a plain char"), "{msg}");
    // the conversion of the controlling value is fine
    assert_eq!(build("", "switch ((uint8_t)c) { case 200: break; }"), None);
}

#[test]
fn a_typedef_of_char_is_text() {
    let msg = build("typedef char letter;\nletter l = 'a';\n", "i16 = l + 1;").expect("an error");
    assert!(msg.contains("plain char is text"), "{msg}");
}

#[test]
fn signed_and_unsigned_char_stay_rejected_in_game_code() {
    let msg = fails("unsigned char x = 1; u = x;");
    assert!(msg.contains("is not allowed: use uint8_t"), "{msg}");
    let msg = fails("signed char x = 1; i8 = x;");
    assert!(msg.contains("is not allowed: use int8_t"), "{msg}");
}
