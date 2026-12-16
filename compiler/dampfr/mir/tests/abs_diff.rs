//! The absolute difference of two signed values becomes one instruction (`passes::abs_diff`): the result must
//! be the same as before for every pair of edge values, and the φ must be gone where the pattern holds (and
//! stay where it does not). The cases are those of `dampf.mir.AbsDiffTest`.

mod support;

use dampfr_mir::passes::abs_diff;
use support::*;

const EDGES: [i64; 13] = [0x8000, 0x8001, 0x8AD0, 0xFC18, 0xFFFE, 0xFFFF, 0, 1, 2, 1000, 30000, 0x7FFE, 0x7FFF];

/// `cmp PRED a, b`, then `then_value` on the true side and `else_value` on the false side.
fn diamond(pred: &str, a: &str, b: &str, then_value: &str, else_value: &str) -> String {
    format!("func @_f(i16 %x, i16 %y) -> i16 {{\nb0_entry:\n\
             \x20   %0 = cmp {pred} i16 {a}, {b}\n    br %0, b1_then, b2_else\n\
             b1_then:\n    %1 = {then_value}\n    jump b3_cond\n\
             b2_else:\n    %2 = {else_value}\n    jump b3_cond\n\
             b3_cond:\n    %3 = phi i16 [b1_then, %1], [b2_else, %2]\n    ret i16 %3\n}}\n")
}

/// |v| as `v < 0 ? -v : v`: one arm, the other way straight from the branch.
fn abs(pred: &str, then_negates: bool) -> String {
    let targets = if then_negates { "b1_then, b3_cond" } else { "b3_cond, b1_then" };
    format!("func @_f(i16 %x, i16 %y) -> i16 {{\nb0_entry:\n\
             \x20   %0 = sub i16 %x, %y\n\
             \x20   %1 = cmp {pred} i16 %0, 0\n    br %1, {targets}\n\
             b1_then:\n    %2 = sub i16 0, %0\n    jump b3_cond\n\
             b3_cond:\n    %3 = phi i16 [b1_then, %2], [b0_entry, %0]\n    ret i16 %3\n}}\n")
}

fn same(text: &str, replaced: bool) {
    let plain = parse(text);
    let mut changed = parse(text);
    let f = &mut changed.functions[0];
    assert_eq!(replaced, abs_diff::run(f), "{text}");
    clean(f);
    verify(&changed);
    if replaced {
        assert_eq!(1, changed.functions[0].blocks.len(), "one block:\n{}", print(&changed));
    }
    for x in EDGES {
        for y in EDGES {
            assert_eq!(call(&plain, "_f", &[x, y], u64::MAX), call(&changed, "_f", &[x, y], u64::MAX),
                "x = {x}, y = {y}:\n{}", print(&changed));
        }
    }
}

#[test]
fn every_relation_and_order() {
    same(&diamond("sgt", "%x", "%y", "sub i16 %x, %y", "sub i16 %y, %x"), true);
    same(&diamond("sge", "%x", "%y", "sub i16 %x, %y", "sub i16 %y, %x"), true);
    same(&diamond("slt", "%x", "%y", "sub i16 %y, %x", "sub i16 %x, %y"), true);
    same(&diamond("sle", "%x", "%y", "sub i16 %y, %x", "sub i16 %x, %y"), true);
    same(&diamond("sgt", "%y", "%x", "sub i16 %y, %x", "sub i16 %x, %y"), true);
    same(&diamond("slt", "%y", "%x", "sub i16 %x, %y", "sub i16 %y, %x"), true);
}

#[test]
fn the_absolute_value() {
    same(&abs("slt", true), true);
    same(&abs("sle", true), true);
    same(&abs("sge", false), true);
    same(&abs("sgt", false), true);
}

#[test]
fn not_the_difference() {
    // the arms the wrong way round: -|x - y|
    same(&diamond("sgt", "%x", "%y", "sub i16 %y, %x", "sub i16 %x, %y"), false);
    // unsigned
    same(&diamond("ugt", "%x", "%y", "sub i16 %x, %y", "sub i16 %y, %x"), false);
    // an arm that is not a difference of the two
    same(&diamond("sgt", "%x", "%y", "sub i16 %x, %y", "add i16 %y, %x"), false);
    same(&diamond("sgt", "%x", "%y", "sub i16 %x, 1", "sub i16 %y, %x"), false);
    // the negation where v is not negative
    same(&abs("slt", false), false);
}
