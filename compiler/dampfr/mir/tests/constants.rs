//! A constant's bits are wrapped to its type wherever it is made, as in Java's `Value.Const`:
//! an i8 -1 is 0xFF. Code generation loads the bits as a word, and a callee takes the high byte
//! of a byte parameter to be 0.

use dampfr_mir::mir::*;
use dampfr_mir::{lower, optimizer, parser};
use std::sync::Arc;

fn module(src: &str) -> Module {
    let toks = dampfr_frontend::lex::lex(src, Arc::new("t.c".to_string())).expect("lex");
    let mut prog = dampfr_frontend::parse::parse(toks).expect("parse");
    dampfr_frontend::check::check(&mut prog).expect("check");
    lower::lower(&prog)
}

/// (type, bits) of every constant operand in `f`'s blocks, in order.
fn constants(f: &Function) -> Vec<(MType, i64)> {
    f.blocks.iter().flat_map(|b| &b.instrs).flat_map(|i| &f.nodes[i.0].ops).filter_map(|v| match v {
        Value::Const { ty, bits, .. } => Some((*ty, *bits)),
        _ => None,
    }).collect()
}

#[test]
fn a_constant_holds_the_bits_of_its_type() {
    for (ty, v, want) in [
        (MType::I1, 1, 1), (MType::I1, -1, 1),
        (MType::I8, -1, 0xFF), (MType::I8, -128, 0x80), (MType::I8, 300, 44), (MType::I8, 127, 127),
        (MType::I16, -1, 0xFFFF), (MType::I16, 0x12345, 0x2345),
        (MType::I32, -1, 0xFFFF_FFFF), (MType::I32, 1 << 32, 0),
        (MType::Ptr, -1, 0xFFFF_FFFF),
    ] {
        let Value::Const { bits, .. } = Value::constant(ty, v) else { unreachable!() };
        assert_eq!(bits, want, "{ty} {v}");
    }
}

#[test]
fn equal_constants_are_the_same_however_they_were_written() {
    assert!(Value::same(&Value::constant(MType::I8, -1), &Value::constant(MType::I8, 255)));
    assert!(!Value::same(&Value::constant(MType::I8, -1), &Value::constant(MType::I16, 255)));
}

#[test]
fn lowering_wraps_arguments_and_complements() {
    let m = module("
        typedef signed char int8_t; typedef unsigned char uint8_t; typedef unsigned short uint16_t;
        uint16_t r;
        uint16_t low(int8_t x) { return (uint8_t)x; }
        void test_main(void) { r = low(-1); r = low(-128); r = ~r; }");
    let main = m.functions.iter().find(|f| f.name == "_test_main").unwrap();
    assert_eq!(constants(main), [(MType::I8, 0xFF), (MType::I8, 0x80), (MType::I32, 0xFFFF_FFFF)]);
}

#[test]
fn the_text_parser_wraps() {
    let m = parser::parse("func @f(i8 %x) -> i8 {\nentry:\n    %0 = add i8 %x, -2\n    ret i8 %0\n}\n");
    assert_eq!(constants(&m.functions[0]), [(MType::I8, 0xFE)]);
}

#[test]
fn the_optimizer_keeps_constants_wrapped() {
    // x - 1 becomes x + -1; two negative offsets are folded, and narrowed to i16.
    let mut m = parser::parse("\
global @_g : 8
func @_test_main(i8 %x, ptr %p) -> void {
entry:
    %0 = sub i8 %x, 1
    store i8 @_g, %0
    %1 = ptradd %p, i32 -2
    %2 = ptradd %1, i32 -3
    store i8 %2, %x
    ret
}
");
    optimizer::run(&mut m);
    assert_eq!(constants(&m.functions[0]), [(MType::I8, 0xFF), (MType::I16, 0xFFFB)]);
}
