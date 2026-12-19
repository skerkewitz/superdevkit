//! The preprocessor on its own: the examples of C99 6.10.3.5, `#if`, `#embed`, the definitions of `-D`, the
//! places of the tokens and the errors. The cases are those of `dampf.frontend.pp.PreprocessTest`; `cases.txt` has
//! them too, and `preprocess_cases.rs` holds their text to dampf's byte for byte.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dampfr_frontend::lex::{self, TokKind};
use dampfr_frontend::pp::{self, Options};

/// A folder of its own for each call, emptied first: the tests run at once.
fn folder() -> PathBuf {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("preprocess").join(CALLS.fetch_add(1, Ordering::Relaxed).to_string());
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// The preprocessor on `t.c` in `dir` with this text, `dir/include` searched for `<...>`.
fn run_in(dir: &Path, source: &str, defines: &[&str]) -> Result<String, pp::Error> {
    let path = dir.join("t.c");
    std::fs::write(&path, source).unwrap();
    let options = Options {
        include_dirs: vec![dir.join("include").to_string_lossy().into_owned()],
        defines: defines.iter().map(|d| d.to_string()).collect(),
        ..Options::default()
    };
    pp::preprocess(&path.to_string_lossy(), &options)
}

fn run(source: &str, defines: &[&str]) -> Result<String, pp::Error> { run_in(&folder(), source, defines) }

/// The tokens of a text, without its line markers, as the C lexer reads them.
fn tokens(text: &str) -> Vec<TokKind> {
    lex::lex(text, Arc::new("x".into())).unwrap().into_iter().map(|t| t.kind).collect()
}

fn same(expected: &str, source: &str, defines: &[&str]) {
    let text = run(source, defines).unwrap();
    assert_eq!(tokens(&text), tokens(expected), "{text}");
}

/// The error of this text.
fn error(source: &str) -> pp::Error { run(source, &[]).expect_err(source) }

#[test]
fn the_standards_example_3() {
    same(r#"f(2 * (y+1)) + f(2 * (f(2 * (z[0])))) % f(2 * (0)) + t(1);
f(2 * (2+(3,4)-0,1)) | f(2 * (~ 5)) & f(2 * (0,1))^m(0,1);
int i[] = { 1, 23, 4, 5, };
char c[2][6] = { "hello", "" };
"#, r#"#define x 3
#define f(a) f(x * (a))
#undef x
#define x 2
#define g f
#define z z[0]
#define h g(~
#define m(a) a(w)
#define w 0,1
#define t(a) a
#define p() int
#define q(x) x
#define r(x,y) x ## y
#define str(x) # x
f(y+1) + f(f(z)) % t(t(g)(0) + t)(1);
g(x+(3,4)-w) | h 5) & m
(f)^m(m);
p() i[q()] = { q(1), r(2,3), r(4,), r(,5), r(,) };
char c[2][6] = { str(hello), str() };
"#, &[]);
}

#[test]
fn the_standards_example_4() {
    same(r##"printf("x" "1" "= %d, x" "2" "= %s", x1, x2);
fputs("strncmp(\"abc\\0d\", \"abc\", '\\4') == 0" ": @\n", s);
"hello";
"hello" ", world"
"##, r##"#define str(s) # s
#define xstr(s) str(s)
#define debug(s, t) printf("x" # s "= %d, x" # t "= %s", \
 x ## s, x ## t)
#define glue(a, b) a ## b
#define xglue(a, b) glue(a, b)
#define HIGHLOW "hello"
#define LOW LOW ", world"
debug(1, 2);
fputs(str(strncmp("abc\0d", "abc", '\4') // this goes away
 == 0) str(: @\n), s);
glue(HIGH, LOW);
xglue(HIGH, LOW)
"##, &[]);
}

#[test]
fn the_standards_example_5_placemarkers() {
    same("int j[] = { 123, 45, 67, 89, 10, 11, 12, };", "#define t(x,y,z) x ## y ## z
int j[] = { t(1,2,3), t(,4,5), t(6,,7), t(8,9,),
 t(10,,), t(,11,), t(,,12), t(,,) };
", &[]);
}

#[test]
fn the_standards_example_7_variadic() {
    same(r#"fprintf(stderr, "Flag" );
fprintf(stderr, "X = %d\n", x );
puts( "The first, second, and third items." );
((x>y)?puts("x>y"): printf("x is %d but y is %d", x, y));
"#, r#"#define debug(...) fprintf(stderr, __VA_ARGS__)
#define showlist(...) puts(#__VA_ARGS__)
#define report(test, ...) ((test)?puts(#test): printf(__VA_ARGS__))
debug("Flag");
debug("X = %d\n", x);
showlist(The first, second, and third items.);
report(x>y, "x is %d but y is %d", x, y);
"#, &[]);
}

#[test]
fn a_macro_does_not_expand_itself_again() {
    same("x + 1 ; a b a ; f ( 2 )", "#define x x + 1
#define a b a
#define b a b
#define f(n) f(n)
x; a; f(2)
", &[]);
}

#[test]
fn an_empty_argument_leaves_its_white_space_as_gcc_and_clang_do() {
    // found by RandomMacrosTest, seed 2714: the white space before a parameter that gets an empty argument goes
    // to the next token, also after the end of the replacement
    same(r#""( , a)" "(a , a)" "(, a)" "[a b]" "[ b]" 1"#, "#define S(x) #x
#define T(x) S(x)
#define f13(p0) p0 ## p0 p0
#define h(p0) a p0
#define k(p0)  p0
T((f13(), a)) T((h(), a)) T((k(), a)) T([h()b]) T([f13()b])
#if f13() 1
1
#endif
", &[]);
}

#[test]
fn conditions_with_the_arithmetic_of_intmax() {
    same("yes1 yes2 yes3 yes4 yes5 yes6 yes7", r"#define A 3
#if A * 2 == 6 && defined A && !defined(B)
yes1
#endif
#if -1 < 0u
no
#else
yes2
#endif
#if 0 && (1 / 0)
no
#elif 1 ? 2 : (1 / 0)
yes3
#endif
#if UNDEFINED_NAME == 0 && 0x10 == 16 && 010 == 8 && 'a' == 97 && '\xff' < 0
yes4
#endif
#ifdef A
# ifndef A
no
# elif 1
yes5
# endif
#endif
#if (1 << 62) > 0 && (-8 >> 1) == -4 && 18446744073709551615 == -1
yes6
#endif
#if 0
#if 1
no
#else
no
#endif
#elif 2 > 1
yes7
#endif
", &[]);
}

#[test]
fn defines_from_the_command_line_and_predefined_macros() {
    same("1 7 199901L 1", "__DAMPF__ N __STDC_VERSION__ F(3)\n", &["N=7", "F(x)=1"]);
}

#[test]
fn every_token_maps_back_to_its_file_line_and_column() {
    let dir = folder();
    std::fs::create_dir_all(dir.join("include")).unwrap();
    std::fs::write(dir.join("include/h.h"), "#pragma once\nint in_h;\n").unwrap();
    let text = run_in(&dir, "#include <h.h>
#include \"include/h.h\"
#define TWO 2
  int a = TWO;  /* a comment
over two lines */ int b;
int c = \\
  3;





int d;
", &[]).unwrap();
    let toks = lex::lex(&text, Arc::new("t.c".into())).unwrap();
    let place = |kind: TokKind| {
        let t = toks.iter().find(|t| t.kind == kind).unwrap_or_else(|| panic!("no {kind:?} in {text}"));
        let file = Path::new(t.pos.file.as_str());
        let parent = file.parent().and_then(Path::file_name).map(|p| p.to_string_lossy().into_owned());
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        (if parent.as_deref() == Some("include") { format!("include/{name}") } else { name }, t.pos.line, t.pos.col)
    };
    let ident = |name: &str| place(TokKind::Ident(name.into()));
    assert_eq!(ident("in_h").0, "include/h.h");
    assert_eq!(ident("in_h").1, 2);
    assert_eq!((ident("a").0, ident("a").1), ("t.c".to_string(), 4));
    assert_eq!((ident("b").0, ident("b").1), ("t.c".to_string(), 5));
    let three = toks.iter().find(|t| matches!(t.kind, TokKind::IntLit(3, _))).expect("3");
    assert_eq!(three.pos.line, 7);
    assert_eq!((ident("d").0, ident("d").1), ("t.c".to_string(), 13));
    assert_eq!(text.matches("in_h").count(), 1, "#pragma once: h.h is read once\n{text}");
    // a token not out of a macro is in its column
    assert_eq!(ident("a").2, 7);
}

#[test]
fn features_outside_the_subset_are_rejected() {
    for src in ["#line 3\n", "#include_next <x.h>\n", "#warning x\n", "#define M <x.h>\n#include M\n",
        "#define v(...) __VA_OPT__(,)\n", "__COUNTER__\n", "#if __has_include(<x.h>)\n#endif\n", "#define n(a...) a\n"] {
        let e = error(src);
        assert!(e.msg.contains("not supported by dampf's preprocessor"), "{src}: {}", e.msg);
    }
}

/// The tokens of `t.c` with this text, `data` written to `name` next to it.
fn embedded(name: &str, data: &[u8], source: &str) -> Vec<TokKind> {
    let dir = folder();
    std::fs::write(dir.join(name), data).unwrap();
    tokens(&run_in(&dir, source, &[]).unwrap())
}

#[test]
fn embed_directive_expands_a_file_to_comma_separated_bytes() {
    let got = embedded("data.bin", &[1, 2, 0xFF, 42], "const uint8_t d[] = {\n#embed \"data.bin\"\n};\n");
    assert_eq!(got, tokens("const uint8_t d [ ] = { 1 , 2 , 255 , 42 } ;"));
}

#[test]
fn embed_directive_of_an_empty_file_expands_to_no_tokens() {
    let got = embedded("empty.bin", &[], "const uint8_t d[] = { 0,\n#embed \"empty.bin\"\n};\n");
    assert_eq!(got, tokens("const uint8_t d [ ] = { 0 , } ;"));
}

#[test]
fn embed_directive_reports_a_missing_file() {
    let e = error("#embed \"no-such-file.bin\"\n");
    assert!(e.msg.contains("No such file or directory"), "{}", e.msg);
}

#[test]
fn embed_limit_caps_the_number_of_bytes() {
    let got = embedded("data.bin", &[1, 2, 3, 4, 5], "const uint8_t d[] = {\n#embed \"data.bin\" limit(3)\n};\n");
    assert_eq!(got, tokens("const uint8_t d [ ] = { 1 , 2 , 3 } ;"));
}

#[test]
fn embed_limit_larger_than_the_file_reads_the_whole_file() {
    let got = embedded("data.bin", &[1, 2], "const uint8_t d[] = {\n#embed \"data.bin\" limit(10)\n};\n");
    assert_eq!(got, tokens("const uint8_t d [ ] = { 1 , 2 } ;"));
}

#[test]
fn embed_prefix_and_suffix_wrap_the_bytes() {
    let got = embedded("data.bin", &[1, 2], "const uint8_t d[] = {\n#embed \"data.bin\" prefix(0xAA,) suffix(, 0xBB)\n};\n");
    assert_eq!(got, tokens("const uint8_t d [ ] = { 0xAA , 1 , 2 , 0xBB } ;"));
}

#[test]
fn embed_if_empty_replaces_the_expansion_when_the_file_is_empty() {
    let got = embedded("empty.bin", &[], "const uint8_t d[] = {\n#embed \"empty.bin\" if_empty(0)\n};\n");
    assert_eq!(got, tokens("const uint8_t d [ ] = { 0 } ;"));
}

#[test]
fn embed_if_empty_is_silent_when_the_file_has_bytes() {
    let got = embedded("data.bin", &[7], "const uint8_t d[] = {\n#embed \"data.bin\" if_empty(0xFF)\n};\n");
    assert_eq!(got, tokens("const uint8_t d [ ] = { 7 } ;"));
}

#[test]
fn embed_unknown_parameter_is_an_error() {
    let e = error("#embed \"x.bin\" wigwam(4)\n");
    assert!(e.msg.contains("unknown #embed parameter 'wigwam'"), "{}", e.msg);
}

#[test]
fn embed_limit_needs_an_integer_constant() {
    let e = error("#embed \"x.bin\" limit(x)\n");
    assert!(e.msg.contains("limit(N) needs"), "{}", e.msg);
}

#[test]
fn errors_name_their_place() {
    let line = |e: &pp::Error| e.pos.as_ref().map(|p| p.line);
    let e = error("int x;\n#if 1\n");
    assert_eq!(e.msg, "unterminated #if");
    assert_eq!(line(&e), Some(2));
    assert_eq!(error("#define f(a, b) a\nf(1)\n").msg, "macro \"f\" passed 1 arguments, but takes 2");
    let e = error("\n#error stop here\n");
    assert_eq!(e.msg, "#error stop here");
    assert_eq!(line(&e), Some(2));
    assert_eq!(error("#if 1 / 0\n#endif\n").msg, "division by zero in #if");
}
