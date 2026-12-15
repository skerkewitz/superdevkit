//! The parser records the file of `[[dampf::asm("file.s")]]` (DAMPF_ASM) and refuses the attribute
//! where it does not belong.

use dampfr_frontend::ast::Program;
use dampfr_frontend::parse::ParseError;

fn parse(src: &str) -> Result<Program, ParseError> {
    let toks = dampfr_frontend::lex::lex(src, std::sync::Arc::new("t.c".to_string())).unwrap();
    dampfr_frontend::parse::parse(toks)
}

#[track_caller]
fn rejected(src: &str, at: &str, why: &str) {
    let e = parse(src).expect_err("the attribute is an error");
    assert_eq!((e.pos.to_string().as_str(), e.msg.as_str()), (at, why));
}

#[test]
fn the_file_is_on_the_definition() {
    let prog = parse("\nint f(int x);\nint f(int x) [[dampf::asm(\"asm/f.s\")]] { return x; }\nint g(int x) { return x; }\n").unwrap();
    let f = prog.functions.iter().find(|f| f.name == "f").unwrap();
    assert_eq!(f.asm_file.as_deref(), Some("asm/f.s"));
    assert_eq!((f.pos.to_string(), f.definition_pos.to_string()), ("t.c:2:5".to_string(), "t.c:3:5".to_string()));
    let g = prog.functions.iter().find(|f| f.name == "g").unwrap();
    assert_eq!(g.asm_file, None);
    let prog = parse("int f(void) [[dampf::asm(\"asm/ä.s\")]] { return 0; }").unwrap();
    assert_eq!(prog.functions[0].asm_file.as_deref(), Some("asm/ä.s"));
}

#[test]
fn it_takes_one_file_name() {
    let one = "DAMPF_ASM needs one string, the assembly file: DAMPF_ASM(\"asm/f.s\")";
    rejected("int f(void) [[dampf::asm]] { return 0; }", "t.c:1:15", one);
    rejected("int f(void) [[dampf::asm()]] { return 0; }", "t.c:1:15", one);
    rejected("int f(void) [[dampf::asm(f.s)]] { return 0; }", "t.c:1:15", one);
    rejected("int f(void) [[dampf::asm(\"f.s\", 1)]] { return 0; }", "t.c:1:15", one);
    rejected("int f(void) [[dampf::asm(", "t.c:1:15", one);
    rejected("int f(void) [[dampf::asm(\" \")]] { return 0; }", "t.c:1:15", "DAMPF_ASM needs the name of the assembly file");
    rejected("int f(void) [[dampf::asm(\"f.s\")]] [[dampf::asm(\"g.s\")]] { return 0; }", "t.c:1:37",
        "a function has at most one DAMPF_ASM");
}

#[test]
fn it_belongs_after_a_definitions_parameters() {
    let why = "DAMPF_ASM belongs on a function's definition after the parameter list";
    rejected("int f(int x) [[dampf::asm(\"f.s\")]];", "t.c:1:5", why);
    rejected("[[dampf::asm(\"f.s\")]] int f(int x) { return x; }", "t.c:1:1", why);
    rejected("[[dampf::asm(\"f.s\")]] int x;", "t.c:1:1", why);
    rejected("int x [[dampf::asm(\"f.s\")]] = 1;", "t.c:1:5", why);
    rejected("int f(int x) { [[dampf::asm(\"f.s\")]] return x; }", "t.c:1:16", why);
    rejected("int f([[dampf::asm(\"f.s\")]] int x) { return x; }", "t.c:1:7", why);
}
