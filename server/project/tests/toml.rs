//! TomlTest (cli/src/test/java/superdevkit/project/TomlTest.java), test for test, and what the gate's cases
//! cannot hold, being ASCII: letters past ASCII in keys and strings.

use superdevkit_project::toml::{Table, Value, parse};

fn s(v: &str) -> Value {
    Value::String(v.into())
}

#[test]
fn reads_the_subset() {
    let t = parse(
        "t.toml",
        r#"# a comment
name = "catchme"          # after a value
kit = '../..'
sram = 1_024
neg = -3
on = true
sources = ["src", "more"]
long = [
    "a",   # one
    "b",
]
empty = []
text = "tab\tquote\" back\\ \u00e4"

[graphics]
tiles = ["x.png", { png = "y.png", name = "y_gfx" }]
mode7 = [{ png = "m.png", first = 33 }]
"#,
    )
    .unwrap();
    assert_eq!(t.get("name"), Some(&s("catchme")));
    assert_eq!(t.get("kit"), Some(&s("../..")));
    assert_eq!(t.get("sram"), Some(&Value::Integer(1024)));
    assert_eq!(t.get("neg"), Some(&Value::Integer(-3)));
    assert_eq!(t.get("on"), Some(&Value::Boolean(true)));
    assert_eq!(t.get("sources"), Some(&Value::Array(vec![s("src"), s("more")])));
    assert_eq!(t.get("long"), Some(&Value::Array(vec![s("a"), s("b")])));
    assert_eq!(t.get("empty"), Some(&Value::Array(vec![])));
    assert_eq!(t.get("text"), Some(&s("tab\tquote\" back\\ ä")));
    let g = t.get("graphics").and_then(Value::as_table).unwrap();
    let tiles = g.get("tiles").and_then(Value::as_array).unwrap();
    assert_eq!(tiles[0], s("x.png"));
    assert_eq!(tiles[1].get("png"), Some(&s("y.png")));
    assert_eq!(tiles[1].get("name"), Some(&s("y_gfx")));
    assert_eq!(tiles[1].as_table().map(Table::len), Some(2));
    let mode7 = g.get("mode7").and_then(Value::as_array).unwrap();
    assert_eq!(mode7[0].get("first").and_then(Value::as_integer), Some(33));
    // the file's order
    assert_eq!(t.keys().map(String::as_str).collect::<Vec<_>>(), [
        "name", "kit", "sram", "neg", "on", "sources", "long", "empty", "text", "graphics"
    ]);
}

fn error(text: &str) -> String {
    parse("t.toml", text).unwrap_err().0
}

#[test]
fn names_the_line_of_an_error() {
    assert!(error("a = 1\nb = \"open\n").starts_with("t.toml:2:"), "{}", error("a = 1\nb = \"open\n"));
    assert!(error("a = 1\na = 2\n").contains("'a' is there twice"));
    assert!(error("a = 1.5\n").contains("'1.5' is no value"));
    assert!(error("a = [1 2]\n").contains("expected ',' or ']'"));
    assert!(error("a = 1 b\n").contains("more after the value"));
    assert!(error("[t]\n[t]\n").starts_with("t.toml:2:"));
    assert!(error("= 3\n").contains("expected a key"));
    assert!(error("a = { b = 1\n").contains("inline table"));
}

#[test]
fn keys_and_strings_past_ascii_are_as_java_reads_them() {
    // letters are a key's, as Character.isLetterOrDigit has them
    let t = parse("t.toml", "größe = \"ä\\u00df\\u20AC\"\n").unwrap();
    assert_eq!(t.get("größe"), Some(&s("äß€")));
    // a no-break space is no white space to Java's strip, an em space is
    assert_eq!(error("a = 1 \u{a0}b\n"), "t.toml:1: more after the value: '\u{a0}b'");
    assert_eq!(error("a = 1 b\u{2003}\n"), "t.toml:1: more after the value: 'b'");
    // half of a surrogate pair, which Java keeps, is the replacement character
    assert_eq!(parse("t.toml", "a = \"\\uD800\"\n").unwrap().get("a"), Some(&s("\u{FFFD}")));
}
