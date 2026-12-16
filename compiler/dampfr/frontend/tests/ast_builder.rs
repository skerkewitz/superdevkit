//! What the front end builds and what it refuses: dampf's subset of C, the types of `stdint.h`, constants,
//! literals, `sizeof`, enums, `static_assert`, `_Generic`, `typeof`, C23's attributes and `nullptr`. The cases are
//! those of `dampf.frontend.AstBuilderTest`.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dampfr_frontend::ast::{self, Program, Type};
use dampfr_frontend::front_end::{self, Error, Source};
use dampfr_frontend::lex::{self, TokKind};
use dampfr_frontend::pp;

/// A folder of its own for each call, emptied first: the tests run at once.
fn folder() -> PathBuf {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ast_builder").join(CALLS.fetch_add(1, Ordering::Relaxed).to_string());
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// The program of these files, `f0.c`, `f1.c` ..., in a folder with these other files, which `-I` searches.
fn files_with(others: &[(&str, &str)], codes: &[&str]) -> Result<Program, Vec<Error>> {
    let dir = folder();
    for (name, text) in others {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let options = pp::Options { include_dirs: vec![dir.to_string_lossy().into_owned()], ..pp::Options::default() };
    let sources: Vec<Source> = codes.iter().enumerate().map(|(i, code)| {
        let path = dir.join(format!("f{i}.c"));
        std::fs::write(&path, code).unwrap();
        Source { path: path.to_string_lossy().into_owned(), options: options.clone() }
    }).collect();
    front_end::program(&sources).map(|checked| checked.program)
}

fn build(code: &str) -> Program {
    files_with(&[], &[code]).unwrap_or_else(|errors| panic!("{code}\n{}", shown(&errors)))
}

fn shown(errors: &[Error]) -> String { errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n") }

/// The errors of this program; it must have some.
fn fails(code: &str) -> Vec<Error> {
    match files_with(&[], &[code]) {
        Ok(_) => panic!("no error in\n{code}"),
        Err(errors) => errors,
    }
}

/// The first error's message.
fn first(code: &str) -> String { fails(code)[0].msg.clone() }

/// The first error's line.
fn line(code: &str) -> u32 { fails(code)[0].pos.as_ref().expect("a place").line }

/// Every error, as dampf prints them.
fn all(code: &str) -> String { shown(&fails(code)) }

fn global<'a>(p: &'a Program, name: &str) -> &'a Arc<ast::Variable> {
    p.globals.iter().find(|v| v.name == name).unwrap_or_else(|| panic!("no global {name}"))
}

/// The initial value of a scalar global.
fn initial(p: &Program, name: &str) -> i64 {
    p.initial_values.iter().find(|(v, _)| v.name == name).map_or(0, |(_, init)| init.items[0].value)
}

fn check(cond: bool, msg: &str) { assert!(cond, "{msg}"); }

#[test]
fn range_hints_are_checked_when_they_are_read() {
    let head = "#include <stdint.h>\n#include <dampf.h>\nuint8_t g;\n";
    for (body, want) in [
        ("void f(void) { DAMPF_RANGE(g, 0, 3); }\n", "DAMPF_RANGE needs a local variable or parameter of an integer type"),
        ("void f(uint8_t a) { DAMPF_RANGE(a, 0, g); }\n", "the bounds of DAMPF_RANGE must be constants"),
        ("void f(uint8_t a) { DAMPF_RANGE(a, 5, 3); }\n", "the lowest value is above the highest"),
        ("void f(uint8_t a) { DAMPF_RANGE(a, 0, 300); }\n", "300 is outside the range of uint8_t"),
    ] {
        let msg = first(&format!("{head}{body}"));
        check(msg.contains(want), &msg);
    }
}

#[test]
fn typedef_may_have_the_name_of_its_struct_tag() {
    let p = build("#include <stdint.h>
typedef struct Bubble { int16_t x; } Bubble;
typedef struct Pair Pair;
struct Pair { Bubble a, b; };
Bubble one; Pair two; struct Bubble three;
");
    assert_eq!(p.globals.len(), 3);
}

#[test]
fn a_global_defined_in_two_files_is_an_error() {
    let errors = files_with(&[], &["#include <stdint.h>\nuint8_t phase;\n", "#include <stdint.h>\nuint8_t phase;\n"]).expect_err("an error");
    check(errors[0].msg.contains("redefinition of 'phase' (first defined at"), &errors[0].msg);
    // the same through a header both files include
    let g = [("g.h", "#include <stdint.h>\nuint8_t shared;\n")];
    assert!(files_with(&g, &["#include \"g.h\"\n", "#include \"g.h\"\n"]).is_err());
    // fine: repeated in one file, extern in the other, static in both
    let fine = files_with(&[], &["#include <stdint.h>\nuint8_t a; uint8_t a = 1; static uint8_t s;\n",
        "#include <stdint.h>\nextern uint8_t a; static uint8_t s;\n"]);
    assert!(fine.is_ok(), "{}", shown(&fine.err().unwrap()));
}

#[test]
fn stdint_types_mean_what_they_mean_on_the_pc() {
    let p = build("#include <stdint.h>\nint8_t a; uint8_t b; int16_t c; uint16_t d;\n");
    let types: Vec<Type> = p.globals.iter().map(|v| v.ty.clone()).collect();
    assert_eq!(types, [Type::Int(ast::I8), Type::Int(ast::U8), Type::Int(ast::I16), Type::Int(ast::U16)]);
}

#[test]
fn rejects_plain_int_with_the_fixed_width_replacement() {
    let msg = first("unsigned short x;\n");
    check(msg.contains("'unsigned short' is not allowed: use uint16_t"), &msg);
    assert_eq!(line("unsigned short x;\n"), 1);
}

#[test]
fn rejects_long() {
    let msg = all("long x;\n");
    check(msg.contains("64 bit on the PC"), &msg);
}

#[test]
fn rejects_large_decimal_constants_that_are_long_on_the_pc() {
    let msg = all("#include <stdint.h>\nuint16_t x = 3000000000;\n");
    check(msg.contains("64-bit long"), &msg);
}

#[test]
fn names_the_cycle_of_a_recursion() {
    let msg = all("#include <stdint.h>
static void pop_chain(void);
static void update_bubble(void) { pop_chain(); }
static void pop_chain(void) { update_bubble(); }
void test_main(void) { update_bubble(); }
");
    check(msg.contains("recursion is not supported: pop_chain → update_bubble → pop_chain"), &msg);
}

#[test]
fn reports_calls_to_functions_that_are_never_defined() {
    let code = "void missing(void);\nvoid test_main(void) { missing(); }\n";
    let msg = all(code);
    check(msg.contains("'missing' is called but never defined"), &msg);
    assert_eq!(line(code), 2);
}

#[test]
fn constants_get_their_c_types() {
    // 0xFFFFFFFF is unsigned int, 2147483647 is int, -1 converted to uint16_t is 65535
    let p = build("#include <stdint.h>
uint16_t a = 0xFFFFFFFF;
uint16_t b = -1;
int8_t c = 200;
uint8_t d = 'A';
");
    assert_eq!([initial(&p, "a"), initial(&p, "b"), initial(&p, "c"), initial(&p, "d")], [65535, 65535, -56, 65]);
}

/// The text and the bytes of a string literal as the lexer reads it.
fn literal(text: &str) -> (String, Vec<u8>) {
    let toks = lex::lex(text, Arc::new("t.c".into())).unwrap();
    assert!(toks.len() == 2 && toks[1].kind == TokKind::Eof, "{text}: {toks:?}");
    match &toks[0].kind {
        TokKind::StringLit(t) => (t.shown.clone(), t.bytes.clone()),
        other => panic!("{text}: {other:?}"),
    }
}

#[test]
fn adjacent_string_literals_are_joined() {
    // the lexer makes one token of adjacent literals; the pieces must be joined, not kept with quotes
    assert_eq!(literal("\"VERSION \" \"1.4.0\"").0, "VERSION 1.4.0");
    assert_eq!(literal("\"A\\\"\"\n   \"B\\n\"").0, "A\"B\n");
    assert_eq!(literal("\"\\x41\"").0, "A");
}

#[test]
fn an_octal_escape_has_up_to_three_digits() {
    for (text, want) in [("\"\\0\"", "\0"), ("\"\\08\"", "\x008"), ("\"\\0012\"", "\x012"), ("\"\\012x\"", "\nx"),
        ("\"\\1011\"", "A1"), ("\"\\0\" \"12\"", "\x0012"), ("\"\\377\\x00ff\"", "\u{ff}\u{ff}")] {
        assert_eq!(literal(text).0, want, "{text}");
    }
}

#[test]
fn a_character_is_its_utf8_bytes_and_an_escape_is_one() {
    let (shown, bytes) = literal("\"a\u{e4}\u{20ac}\u{1f600}\\xe4\"");
    assert_eq!(shown, "a\u{e4}\u{20ac}\u{1f600}\u{e4}");
    assert_eq!(bytes.iter().map(|b| format!("{b:02x}")).collect::<String>(), "61c3a4e282acf09f9880e4");
    for code in ["const char s[] = \"\u{FFFD}\";", "const char *s = \"\u{FFFD}\";"] {
        let msg = all(&format!("{code}\n"));
        check(msg.contains("a character of the string is not UTF-8"), &format!("{code}: {msg}"));
    }
}

#[test]
fn an_escape_that_is_no_byte_is_an_error_at_its_place() {
    for escape in ["\\400", "\\x141", "\\x1234567890"] {
        for code in ["const char s[] = \"%s\";", "const char *s = \"%s\";", "const char s[1][2] = { \"%s\" };", "static_assert(1, \"%s\");"] {
            let msg = all(&format!("{}\n", code.replace("%s", escape)));
            check(msg.contains(&format!("escape {escape} does not fit in a byte")), &format!("{code}: {msg}"));
        }
    }
}

#[test]
fn unsupported_constructs_say_so() {
    let msg = all("#include <stdint.h>\nunion u { uint8_t a; };\n");
    check(msg.contains("unions are not supported"), &msg);
    let msg = all("#include <stdint.h>\nvoid f(uint8_t x) { again: goto again; }\n");
    check(msg.contains("not supported yet: labels and goto"), &msg);
}

// sizeof must give the PC's value (gcc on x86-64): pointers are 8 bytes there, structs padded

#[test]
fn sizeof_of_a_pointer_is_rejected() {
    let code = "#include <stdint.h>\nuint32_t s;\nvoid test_main(void) { s = sizeof(uint8_t *); }\n";
    let msg = first(code);
    check(msg.contains("is 4 in dampf but 8 on the PC"), &msg);
    assert_eq!(line(code), 3);
}

#[test]
fn sizeof_of_a_padded_struct_is_rejected() {
    let msg = first("#include <stdint.h>
typedef struct { uint8_t a; int16_t b; } Pair;
Pair p;
uint32_t s;
void test_main(void) { s = sizeof p; }
");
    check(msg.contains("is 3 in dampf but 4 on the PC"), &msg);
}

#[test]
fn the_element_count_of_pointers_and_padded_structs_is_allowed() {
    let p = build(r#"#include <stdint.h>
typedef struct { uint8_t a; int16_t b; } Pair;
Pair pairs[5];
const char *names[3] = { "a", "b", "c" };
uint32_t n1;
uint32_t n2;
void test_main(void) { n1 = sizeof names / sizeof names[0]; n2 = sizeof(pairs) / sizeof(Pair); }
"#);
    assert!(p.functions.iter().any(|f| f.name == "test_main" && f.body.is_some()));
    // anything else with such a sizeof is still rejected
    assert_eq!(line(r#"#include <stdint.h>
const char *names[3] = { "a", "b", "c" };
uint32_t n;
void test_main(void) { n = sizeof names / 2; }
"#), 4);
}

#[test]
fn sizeof_of_a_struct_without_padding_is_allowed() {
    build("#include <stdint.h>
typedef struct { uint8_t a; uint8_t b; int16_t c; } Quad;
uint32_t s;
void test_main(void) { s = sizeof(Quad); }
");
}

// enum objects take the width that holds their enumerators (ADR-6FKZFDJ3)

const ENUMS: &str = "#include <stdint.h>
typedef enum { M_IDLE, M_WALK, M_JUMP } Mode;
enum Turn { T_LEFT = -1, T_NONE, T_RIGHT };
enum Other { O_A, O_B };
Mode mode;
enum Turn turn;
uint8_t u;
";

/// The size of an object of this type.
fn size(p: &Program, ty: &Type) -> i32 {
    match ty {
        Type::Int(i) => i.bits as i32 / 8,
        Type::Enum { display, .. } => p.enum_sizes.get(display).copied().unwrap_or(4),
        Type::Struct { name } => p.struct_sizes[name],
        Type::Array { element, length } => size(p, element) * length,
        Type::Pointer { .. } => 4,
        Type::Void => 0,
    }
}

#[test]
fn enum_objects_take_the_width_of_their_enumerators() {
    let p = build("#include <stdint.h>
enum Small { S_A, S_B = 255 } small;
enum Word { W_A, W_B = 256 } word;
enum Negative { N_A = -128, N_B = 127 } negative;
enum NegativeWord { NW_A = -129, NW_B } negativeWord;
enum Long { L_A, L_B = 65536 } wide;
enum NegativeLong { NL_A = -40000, NL_B } negativeWide;
typedef struct { uint8_t a; enum Small s; enum Word w; } Packed;
Packed packed;
enum Small list[3];
");
    let widths: Vec<String> = p.globals.iter().take(6).map(|v| match &v.ty {
        Type::Enum { signed_values, .. } => format!("{}{}", size(&p, &v.ty) * 8, if *signed_values { "s" } else { "u" }),
        other => panic!("{other:?}"),
    }).collect();
    assert_eq!(widths, ["8u", "16u", "8s", "16s", "32u", "32s"]);
    assert_eq!(size(&p, &global(&p, "packed").ty), 4);
    assert_eq!(size(&p, &global(&p, "list").ty), 3);
    // the value is still the PC's: unsigned int, or int with a negative enumerator
    assert!(matches!(global(&p, "small").ty, Type::Enum { signed_values: false, .. }));
    assert!(matches!(global(&p, "negative").ty, Type::Enum { signed_values: true, .. }));
}

#[test]
fn enum_objects_take_enumerators_and_values_of_their_enum() {
    build(&format!("{ENUMS}static Mode next(Mode m) {{ return m == M_IDLE ? M_WALK : M_IDLE; }}
static void set(enum Turn *t, enum Turn v) {{ *t = v; }}
typedef struct {{ Mode mode; enum Turn turn; }} Actor;
Actor actors[2] = {{ {{ M_WALK, T_LEFT }}, {{ M_JUMP, T_RIGHT }} }};
const Mode table[2] = {{ M_JUMP, M_IDLE }};
void test_main(void) {{
    Mode m = M_JUMP;
    mode = m;
    mode = next(mode);
    mode = u ? M_WALK : mode;
    mode = table[u & 1];
    mode = actors[1].mode;
    actors[0] = actors[1];
    actors[0].turn = turn = T_RIGHT;
    set(&turn, T_NONE);
    turn = (enum Turn)-1;
    turn = (enum Turn)turn;
    u = mode;
    u = (uint8_t)(turn + 1);
    switch (mode) {{ case M_IDLE: u = 1; break; default: break; }}
}}
"));
}

/// The first error of `test_main` with this body after ENUMS, which is on line 9.
fn enum_error(body: &str) -> String {
    let code = format!("{ENUMS}void test_main(void) {{\n{body}\n}}\n");
    let errors = fails(&code);
    assert_eq!(errors[0].pos.as_ref().map(|p| p.line), Some(9), "{body}: {}", shown(&errors));
    errors[0].msg.clone()
}

#[test]
fn enum_objects_reject_other_values() {
    for (body, want) in [
        ("mode = 1;", "an object of type Mode takes only its enumerators and values of Mode, not the constant 1"),
        ("turn = O_B;", "not a value of enum Other"),
        ("mode = u;", "not a value of type uint8_t"),
        ("mode = M_IDLE + 1;", "not the constant 1"),
        ("mode = mode + 1;", "not a value of type uint32_t"),
        ("mode += 1;", "takes only its enumerators"),
        ("mode = u ? M_WALK : 2;", "takes only its enumerators"),
        ("mode = (uint8_t)mode;", "not a value of type uint8_t"),
        ("mode++;", "'++' cannot be used on an object of type Mode"),
        ("--turn;", "'--' cannot be used on an object of type enum Turn"),
        // a cast only from a value of the enum or a constant that is one of its enumerators
        ("mode = (Mode)u;", "a cast to Mode needs a value of that type or a constant"),
        ("turn = (enum Turn)2;", "not the constant 2"),
        ("turn = (enum Turn)mode;", "not a value of Mode"),
        // a pointer to an enum object only to the same enum, or void
        ("uint8_t *p = (uint8_t *)&mode; *p = 7;", "a pointer to Mode cannot become a pointer to uint8_t"),
        ("Mode *p = &u;", "a pointer to uint8_t cannot become a pointer to Mode"),
    ] {
        let msg = enum_error(body);
        check(msg.contains(want), &format!("{body}: {msg}"));
    }
}

#[test]
fn enum_parameters_initializers_and_returns_are_checked() {
    assert_eq!(line(&format!("{ENUMS}Mode bad = 2;\n")), 8);
    for (code, want) in [
        ("Mode f(void) { return 0; }\n", "not the constant 0"),
        ("void f(Mode m) { (void)m; }\nvoid test_main(void) { f(u); }\n", "not a value of type uint8_t"),
        ("typedef struct { Mode m; } S;\nS s = { 5 };\n", "not the constant 5"),
    ] {
        let msg = all(&format!("{ENUMS}{code}"));
        check(msg.contains(want), &format!("{code}: {msg}"));
    }
}

#[test]
fn sizeof_of_an_enum_object_is_rejected_but_its_element_count_is_not() {
    let msg = first(&format!("{ENUMS}uint32_t s;\nvoid test_main(void) {{ s = sizeof mode; }}\n"));
    check(msg.contains("sizeof Mode is 1 in dampf but 4 on the PC"), &msg);
    build(&format!("{ENUMS}Mode list[6];\nuint32_t s;\nvoid test_main(void) {{ s = sizeof list / sizeof list[0]; }}\n"));
}

#[test]
fn the_same_enum_from_a_header_is_one_type_in_every_file() {
    let header = [("e.h", "typedef enum { A, B } State;\nextern State state;\nState get(void);\n")];
    let p = files_with(&header, &["#include \"e.h\"\nState state = B;\nState get(void) { return state; }\n",
        "#include \"e.h\"\nvoid test_main(void) { state = get(); }\n"]);
    assert!(p.is_ok(), "{}", shown(&p.err().unwrap()));
}

#[test]
fn static_assert_fails_with_the_given_message() {
    let msg = first("#include <stdint.h>\nstatic_assert(sizeof(uint8_t) == 2, \"byte should be 1\");\n");
    check(msg.contains("static assertion failed: byte should be 1"), &msg);
}

#[test]
fn static_assert_fails_without_a_message_in_c23() {
    let msg = first("#include <stdint.h>\nstatic_assert(1 == 0);\n");
    check(msg.contains("static assertion failed") && !msg.contains(": "), &msg);
}

#[test]
fn c11_static_assert_spelling_still_works() {
    build("#include <stdint.h>\n_Static_assert(sizeof(uint8_t) == 1, \"ok\");\nvoid test_main(void) { }\n");
}

#[test]
fn static_assert_inside_a_function_body_both_spellings() {
    build(r#"#include <stdint.h>
void test_main(void) {
    static_assert(sizeof(uint16_t) == 2, "u16");
    _Static_assert(sizeof(int32_t) == 4);
    static_assert(1 + 1 == 2);
}
"#);
}

#[test]
fn static_assert_needs_a_constant_condition() {
    let msg = first("#include <stdint.h>\nuint8_t v = 3;\nstatic_assert(v == 3, \"v is 3\");\n");
    check(msg.contains("compile-time constant"), &msg);
}

/// The first error of `test_main` that assigns this `_Generic` to `r`, with `x` of type `ty`.
fn generic(ty: &str, value: &str, expr: &str) -> String {
    first(&format!("#include <stdint.h>
uint8_t r;
void test_main(void) {{
    {ty} x = {value};
    r = {expr};
}}
"))
}

#[test]
fn generic_with_no_matching_type_and_no_default_fails() {
    let msg = generic("int32_t", "0", "_Generic((x), uint8_t: (uint8_t)1, uint16_t: (uint8_t)2)");
    check(msg.contains("no association for type") && msg.contains("int32_t"), &msg);
}

#[test]
fn generic_with_two_associations_for_the_same_type_fails() {
    let msg = generic("uint8_t", "0", "_Generic((x), uint8_t: (uint8_t)1, uint8_t: (uint8_t)2)");
    check(msg.contains("two associations for type"), &msg);
}

#[test]
fn generic_with_two_defaults_fails() {
    let msg = generic("uint8_t", "0", "_Generic((x), default: (uint8_t)1, default: (uint8_t)2)");
    check(msg.contains("more than one default"), &msg);
}

#[test]
fn generic_in_a_call_position_resolves_to_the_chosen_function() {
    // _Generic(x, T: f_T)(x) picks the matching function at compile time; dampf makes a direct call to it
    // without ever forming a function pointer.
    build("#include <stdint.h>
static uint8_t f8(uint8_t x) { return x; }
static uint16_t f16(uint16_t x) { return x; }
#define F(x) _Generic((x), uint8_t: f8, uint16_t: f16)(x)
uint8_t  a; uint16_t b;
void test_main(void) { a = F((uint8_t)1); b = F((uint16_t)2); }
");
}

#[test]
fn generic_branch_in_a_call_position_must_be_a_function_name() {
    let msg = generic("uint8_t", "0", "_Generic((x), uint8_t: 42)(x)");
    check(msg.contains("_Generic branch in a call position must be a plain function name"), &msg);
}

#[test]
fn enum_with_fixed_underlying_type_has_that_storage() {
    let p = build("#include <stdint.h>\nenum Wide : uint16_t { W_A = 1, W_B = 2 };\nenum Wide w;\n");
    let ty = &p.globals[0].ty;
    assert_eq!(size(&p, ty), 2, "{ty:?}");
    assert!(matches!(ty, Type::Enum { signed_values: false, .. }), "{ty:?}");
}

#[test]
fn enum_rejects_value_outside_fixed_underlying_type() {
    let msg = first("#include <stdint.h>\nenum Narrow : uint8_t { OK = 100, OVERFLOW = 300 };\n");
    check(msg.contains("'OVERFLOW'") && msg.contains("uint8_t"), &msg);
}

#[test]
fn enum_underlying_type_must_be_an_integer_type() {
    let msg = first("#include <stdint.h>\nenum Bad : void { X };\n");
    check(msg.contains("underlying type must be an integer type"), &msg);
}

#[test]
fn typeof_on_an_expression_gives_its_type() {
    let p = build("#include <stdint.h>\nuint16_t ref;\ntypeof(ref) copy;\n");
    assert_eq!(global(&p, "copy").ty, Type::Int(ast::U16));
}

#[test]
fn typeof_on_a_type_name_gives_that_type() {
    let p = build("#include <stdint.h>\ntypeof(int16_t) copy;\n");
    assert_eq!(global(&p, "copy").ty, Type::Int(ast::I16));
}

#[test]
fn typeof_unqual_is_also_accepted() {
    let p = build("#include <stdint.h>\nuint16_t ref;\ntypeof_unqual(uint16_t) a;\ntypeof_unqual(ref) b;\n");
    assert_eq!(global(&p, "a").ty, Type::Int(ast::U16));
    assert_eq!(global(&p, "b").ty, Type::Int(ast::U16));
}

#[test]
fn empty_parentheses_mean_void_in_c23() {
    // f() is the same as f(void) in C23: no parameters
    build("#include <stdint.h>
static uint8_t f() { return 7; }
void test_main(void) { uint8_t x = f(); (void)x; }
");
}

#[test]
fn an_empty_paren_prototype_matches_an_empty_paren_definition() {
    build("#include <stdint.h>
static uint8_t f();
static uint8_t f() { return 11; }
void test_main(void) { uint8_t x = f(); (void)x; }
");
}

#[test]
fn digit_separators_are_ignored_in_integer_constants() {
    let p = build("#include <stdint.h>
uint32_t a = 1'000'000;
uint32_t b = 0xFF'FF'FF'FF;
uint8_t  c = 0b1010'1010;
uint16_t d = 0'7'7'7;
");
    assert_eq!([initial(&p, "a"), initial(&p, "b"), initial(&p, "c"), initial(&p, "d")], [1_000_000, 0xFFFF_FFFF, 0b1010_1010, 0o777]);
}

#[test]
fn unreachable_compiles_inside_a_function() {
    build("#include <stdint.h>
#include <dampf.h>
static uint8_t pick(uint8_t k) {
    switch (k) { case 0: return 1; case 1: return 2; }
    unreachable();
}
void test_main(void) { uint8_t x = pick(0); (void)x; }
");
}

#[test]
fn unreachable_with_the_direct_builtin_name_rejects_arguments() {
    // the macro takes 0 arguments (the preprocessor catches extras); the check guards direct calls to the
    // builtin's own name
    let msg = first("#include <stdint.h>\nvoid test_main(void) { __dampf_unreachable(1); }\n");
    check(msg.contains("unreachable() takes no arguments"), &msg);
}

#[test]
fn nodiscard_rejects_a_discarded_call() {
    let msg = first("#include <stdint.h>
[[nodiscard]] static uint8_t get(void) { return 1; }
void test_main(void) { get(); }
");
    check(msg.contains("marked [[nodiscard]]"), &msg);
}

#[test]
fn nodiscard_accepts_an_explicit_void_cast() {
    // (void)call() is C's way to discard the result of a [[nodiscard]] function on purpose
    build("#include <stdint.h>
[[nodiscard]] static uint8_t get(void) { return 1; }
void test_main(void) { (void)get(); }
");
}

#[test]
fn implicit_fallthrough_is_an_error() {
    let msg = first("#include <stdint.h>
uint8_t r;
void test_main(void) { uint8_t k = 1;
    switch (k) { case 1: r = 1; case 2: r = 2; break; }
}
");
    check(msg.contains("implicit fallthrough into case 2"), &msg);
}

#[test]
fn fallthrough_silences_the_fallthrough_error() {
    build("#include <stdint.h>
uint8_t r;
void test_main(void) { uint8_t k = 1;
    switch (k) { case 1: r = 1; [[fallthrough]]; case 2: r = 2; break; }
}
");
}

#[test]
fn an_unused_parameter_is_an_error() {
    let msg = first("#include <stdint.h>
static uint8_t f(uint8_t x) { return 7; }
void test_main(void) { uint8_t y = f(0); (void)y; }
");
    check(msg.contains("unused parameter 'x'"), &msg);
}

#[test]
fn assigned_but_never_read_is_an_error() {
    let msg = first("#include <stdint.h>\nvoid test_main(void) { uint8_t x; x = 5; }\n");
    check(msg.contains("variable 'x' is assigned but never read"), &msg);
}

#[test]
fn taking_the_address_counts_as_a_read() {
    build("#include <stdint.h>
static void in(uint8_t *p) { (void)p; }
void test_main(void) { uint8_t x = 5; in(&x); }
");
}

#[test]
fn maybe_unused_silences_the_unused_error() {
    build("#include <stdint.h>
static uint8_t f([[maybe_unused]] uint8_t x) { return 7; }
void test_main(void) {
    [[maybe_unused]] uint8_t local = 3;
    uint8_t y = f(0); (void)y;
}
");
}

#[test]
fn an_unknown_c23_attribute_is_an_error() {
    let msg = first("#include <stdint.h>
[[nontheless]] static uint8_t f(void) { return 1; }
void test_main(void) { (void)f(); }
");
    check(msg.contains("'nontheless'"), &msg);
}

#[test]
fn anonymous_struct_members_are_flattened() {
    let p = build("#include <stdint.h>
struct R {
    uint8_t tag;
    struct { uint16_t x; uint16_t y; };
    uint8_t flags;
};
struct R r;
");
    let Type::Struct { name } = &global(&p, "r").ty else { panic!("{:?}", global(&p, "r").ty) };
    let fields: Vec<(&str, i32)> = p.struct_fields[name].iter().map(|(n, _, offset)| (n.as_str(), *offset)).collect();
    assert_eq!(fields, [("tag", 0), ("x", 1), ("y", 3), ("flags", 5)]);
}

#[test]
fn a_duplicate_name_from_an_anonymous_struct_is_an_error() {
    let msg = first("#include <stdint.h>
struct B {
    uint8_t x;
    struct { uint8_t x; };
};
");
    check(msg.contains("duplicate field 'x'"), &msg);
}

#[test]
fn an_anonymous_union_is_still_rejected() {
    let msg = first("#include <stdint.h>\nstruct B { uint8_t t; union { uint16_t a; uint16_t b; }; };\n");
    check(msg.contains("unions are not supported"), &msg);
}

#[test]
fn nullptr_cannot_be_assigned_to_an_integer() {
    // C23: nullptr is nullptr_t; converting it to an integer (other than bool) is ill-formed
    let msg = first("#include <stdint.h>\nuint16_t x = nullptr;\n");
    check(msg.contains("'nullptr' can only be converted to a pointer"), &msg);
}

#[test]
fn nullptr_can_be_assigned_to_a_pointer() {
    build("#include <stdint.h>
uint8_t *p = nullptr;
void test_main(void) { if (p == nullptr) { p = nullptr; } }
");
}
