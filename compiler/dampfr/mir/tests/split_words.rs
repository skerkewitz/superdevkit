//! 32-bit values that only bitwise operations and tests for equality read are split into 16-bit halves
//! (`passes::split_words`). These are the cases of `dampf.mir.SplitWordsTest` that `passes.rs` does not have:
//! its first two, the xor of two loads and the value an addition reads, are `split_words_splits_load_xor_store`
//! and `split_words_leaves_add_alone` there.

mod support;

use dampfr_mir::interpret::Interpreter;
use dampfr_mir::mir::{MType, Op};
use dampfr_mir::passes::split_words;
use support::*;

const EDGES: [i64; 10] = [0, 1, 0xFFFF, 0x10000, 0x10001, 0xFFFF0000, 0xFFFFFFFF, 0x12345678, 0x12340000, 0x5678];

#[test]
fn a_test_for_equality_on_halves_gives_what_the_whole_value_gives() {
    // the values reach the web through memory, as a loaded uint32_t does
    for pred in ["eq", "ne"] {
        for right in ["0", "305419896", "%2"] {
            let program = format!("\
global @_a : 4
global @_b : 4
func @_f(i32 %x, i32 %y) -> i16 {{
b0_entry:
    store i32 @_a, %x
    store i32 @_b, %y
    %1 = load i32 @_a
    %2 = load i32 @_b
    %3 = and i32 %1, %2
    %4 = xor i32 %3, %1
    %5 = cmp {pred} i32 %4, {right}
    br %5, b1_yes, b2_no
b1_yes:
    ret i16 1
b2_no:
    ret i16 0
}}
");
            let plain = parse(&program);
            let mut split = parse(&program);
            assert!(split_words::run(function(&mut split, "_f")), "{pred} {right}");
            verify(&split);
            let f = function(&mut split, "_f");
            let wide_tests = f.blocks.iter().flat_map(|b| &b.instrs).map(|i| &f.nodes[i.0])
                .filter(|i| matches!(i.op, Op::Cmp(_)) && i.ops[0].ty(f) == MType::I32).count();
            assert_eq!(0, wide_tests, "no 32-bit test is left");
            let mut want = Interpreter::new(&plain, 100_000);
            let mut got = Interpreter::new(&split, 100_000);
            for x in EDGES {
                for y in EDGES {
                    assert_eq!(want.call("_f", vec![x, y]), got.call("_f", vec![x, y]), "{x} {y} {pred} {right}");
                }
            }
        }
    }
}

#[test]
fn an_ordered_comparison_keeps_the_value_whole() {
    let mut m = parse("\
global @_a : 4
func @_f() -> i16 {
b0_entry:
    %0 = load i32 @_a
    %1 = xor i32 %0, 1
    %2 = cmp ult i32 %1, 5
    br %2, b1_yes, b2_no
b1_yes:
    ret i16 1
b2_no:
    ret i16 0
}
");
    assert!(!split_words::run(function(&mut m, "_f")));
}

#[test]
fn a_volatile_value_stays_whole() {
    let mut m = parse("\
global @_a : 4
func @_f() -> void {
b0_entry:
    %0 = load volatile i32 @_a
    %1 = xor i32 %0, 1
    store i32 @_a, %1
    ret
}
");
    assert!(!split_words::run(function(&mut m, "_f")));
}
