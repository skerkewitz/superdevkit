//! MirParser tests. Every exec test the slice-2 lowerer accepts must round-trip through
//! `print → parse → print`, producing byte-for-byte identical MIR text the second time. If
//! the printer and parser disagree on any format detail, this test flags it.

use dampfr_mir::{parser, printer, verifier};
use std::sync::Arc;

fn lower_from_c(path: &str) -> dampfr_mir::mir::Module {
    let src = dampfr_frontend::pp::preprocess(path, &dampfr_frontend::pp::Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let file = Arc::new(path.to_string());
    let toks = dampfr_frontend::lex::lex(&src, file).expect("lex");
    let mut prog = dampfr_frontend::parse::parse(toks).expect("parse");
    dampfr_frontend::check::check(&mut prog).expect("check");
    dampfr_mir::lower::lower(&prog)
}

#[test]
fn round_trip_known_passing() {
    let tests = [
        "bitops",
        "c23_binary_literals",
        "c23_digit_separators",
        "c23_static_assert",
        "c23_typeof",
        "compare",
        "regress_phi_overlap",
        "regress_phi_through_cast",
        "wrap8",
    ];
    for t in &tests {
        let path = format!("../../dampf/src/test/resources/exec/{t}.c");
        let module = lower_from_c(&path);
        let text1 = printer::print(&module);
        let parsed = parser::parse(&text1);
        let errors = verifier::check(&parsed);
        assert!(errors.is_empty(), "{t} verifier errors after parse: {:#?}", errors);
        let text2 = printer::print(&parsed);
        assert_eq!(text1, text2, "{t}: round-trip output differs");
    }
}

#[test]
fn parses_hand_written_module() {
    // A small hand-authored module that exercises globals (both scalar and pointer-init),
    // params, slots, phi, call, switch, and the comment/pos parser.
    let text = "\
global @g : 2 = [0: i16 -1]
global @arr : 4 const = [0: ptr @g+2]

func @add8(i8 %a, i8 %b) -> i8 {
entry:
    %0 = add i8 %a, %b                        ; file.c:10
    ret i8 %0                                 ; file.c:10
}

func @caller() -> void {
entry:
    %0 = call i8 @add8(i8 1, i8 2)            ; file.c:15
    switch i8 %0, b_default [1: b_one, 2: b_two]
b_one:                                        ; from entry
    jump b_join
b_two:                                        ; from entry
    jump b_join
b_default:                                    ; from entry
    jump b_join
b_join:                                       ; from b_one, b_two, b_default
    ret
}
";
    let m = parser::parse(text);
    // Sanity: structure survived.
    assert_eq!(m.globals.len(), 2);
    assert_eq!(m.globals[0].symbol, "g");
    assert_eq!(m.globals[0].init.len(), 1);
    assert_eq!(m.globals[0].init[0].value, 0xFFFF); // i16 wrap of -1 stored as 0xFFFF
    assert_eq!(m.globals[1].symbol, "arr");
    assert!(m.globals[1].read_only);
    assert_eq!(m.globals[1].init[0].symbol.as_deref(), Some("g"));
    assert_eq!(m.globals[1].init[0].value, 2);

    assert_eq!(m.functions.len(), 2);
    let add8 = m.function("add8").unwrap();
    assert_eq!(add8.params.len(), 2);
    assert_eq!(add8.blocks.len(), 1);

    let caller = m.function("caller").unwrap();
    assert_eq!(caller.blocks.len(), 5);
    // Switch dispatch keeps its cases in order.
    let entry = &caller.blocks[0];
    let last = entry.instrs.last().unwrap();
    if let dampfr_mir::mir::Op::Switch { cases, targets, otherwise } = &caller.nodes[last.0].op {
        assert_eq!(cases, &vec![1i64, 2]);
        assert_eq!(targets.len(), 2);
        let _ = otherwise;
    } else {
        panic!("entry terminator should be switch");
    }

    // Verifier accepts.
    let errors = verifier::check(&m);
    assert!(errors.is_empty(), "verifier errors: {:#?}", errors);
}

#[test]
fn global_with_scalar_init() {
    let text = "global @x : 4 = [0: i32 -42]\n";
    let m = parser::parse(text);
    assert_eq!(m.globals.len(), 1);
    assert_eq!(m.globals[0].size, 4);
    assert_eq!(m.globals[0].init[0].size, 4);
    // i32 wrap of -42: wrap stores the unsigned 32-bit repr in an i64.
    assert_eq!(m.globals[0].init[0].value as u32 as i32, -42);
}

#[test]
fn global_with_pointer_init() {
    let text = "\
global @target : 4
global @arr : 4 = [0: ptr @target+8]
";
    let m = parser::parse(text);
    assert_eq!(m.globals.len(), 2);
    let arr = &m.globals[1];
    assert_eq!(arr.init[0].symbol.as_deref(), Some("target"));
    assert_eq!(arr.init[0].value, 8);
    assert_eq!(arr.init[0].size, 4);
}

#[test]
fn phi_with_forward_reference() {
    // A phi that reads the result of an instruction defined below it (loop back edge).
    let text = "\
func @f() -> i32 {
entry:
    jump loop
loop:                                        ; from entry, body
    %0 = phi i32 [entry, 0], [body, %1]
    %2 = cmp slt i32 %0, 10
    br %2, body, exit
body:                                        ; from loop
    %1 = add i32 %0, 1
    jump loop
exit:                                        ; from loop
    ret i32 %0
}
";
    let m = parser::parse(text);
    let errors = verifier::check(&m);
    assert!(errors.is_empty(), "verifier: {:#?}", errors);
    // Re-print and re-parse to confirm fidelity.
    let text2 = printer::print(&m);
    let m2 = parser::parse(&text2);
    let text3 = printer::print(&m2);
    assert_eq!(text2, text3);
}
