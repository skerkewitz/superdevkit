//! Simplify's canonical form, rule by rule (`passes::simplify`; the rules C1 to C10 are named in its comments),
//! each checked in the interpreter against the program before it on edge values. The cases are those of
//! `dampf.mir.SimplifyTest`.

mod support;

use dampfr_mir::dead_code;
use dampfr_mir::mir::{MType, Module};
use dampfr_mir::passes::simplify;
use support::*;

const EDGES: [i64; 21] = [0, 1, 2, 3, 99, 100, 101, 126, 127, 128, 129, 254, 255, 256, 32766, 32767, 32768,
    32769, 65533, 65534, 65535];

/// Simplify and dead code until nothing changes (at most ten rounds), with the verifier after each.
fn simplify_until_done(m: &mut Module) {
    for _ in 0..10 {
        let f = function(m, "_f");
        let simplified = simplify::run(f);
        let removed = dead_code::run(f);
        if !simplified && !removed {
            break;
        }
        verify(m);
    }
}

fn mtype(ty: &str) -> MType {
    match ty {
        "i8" => MType::I8,
        "i16" => MType::I16,
        _ => panic!("no type {ty} in these tests"),
    }
}

/// `func @_f(TYPE %a) -> i32 { body }`, simplified until nothing changes, with `globals` before it: its text.
fn simplified_with(ty: &str, body: &str, globals: &str) -> String {
    let text = format!("{globals}func @_f({ty} %a) -> i32 {{\nb0_entry:\n{body}}}\n");
    let plain = parse(&text);
    let mut m = parse(&text);
    simplify_until_done(&mut m);
    let t = mtype(ty);
    for a in EDGES {
        let arg = t.wrap(a);
        assert_eq!(call(&plain, "_f", &[arg], 1000), call(&m, "_f", &[arg], 1000), "a = {arg} in\n{}", print(&m));
    }
    function_text(&m, "_f")
}

fn simplified(ty: &str, body: &str) -> String {
    simplified_with(ty, body, "")
}

fn compare(ty: &str, pred: &str, k: i64) -> String {
    simplified(ty, &format!("    %0 = cmp {pred} {ty} %a, {k}\n    %1 = zext i1 %0 to i32\n    ret i32 %1\n"))
}

#[test]
fn c1_subtracting_a_constant_is_adding_its_negative() {
    let s = simplified("i16", "    %0 = sub i16 %a, 3\n    %1 = zext i16 %0 to i32\n    ret i32 %1\n");
    assert!(s.contains("add i16 %a, -3"), "{s}");
    assert!(!s.contains("sub"), "{s}");
    let s = simplified("i8", "    %0 = sub i8 %a, 1\n    %1 = zext i8 %0 to i32\n    ret i32 %1\n");
    assert!(s.contains("add i8 %a, -1"), "{s}");
    // a subtraction from a constant stays (it is no step)
    let s = simplified("i16", "    %0 = sub i16 5, %a\n    %1 = zext i16 %0 to i32\n    ret i32 %1\n");
    assert!(s.contains("sub i16 5, %a"), "{s}");
}

#[test]
fn c2_a_commutative_operation_has_its_constant_on_the_right() {
    for op in ["add", "mul", "and", "or", "xor"] {
        let s = simplified("i16", &format!("    %0 = {op} i16 7, %a\n    %1 = zext i16 %0 to i32\n    ret i32 %1\n"));
        assert!(s.contains(&format!("{op} i16 %a, 7")), "{s}");
    }
    let s = simplified("i16", "    %0 = shl i16 7, %a\n    %1 = zext i16 %0 to i32\n    ret i32 %1\n");
    assert!(s.contains("shl i16 7, %a"), "{s}"); // not commutative
}

#[test]
fn c3_a_comparison_with_a_constant_is_one_of_six_and_the_type_decides_the_rest() {
    // x > c is x >= c + 1, x <= c is x < c + 1
    assert!(compare("i16", "ugt", 99).contains("cmp uge i16 %a, 100"));
    assert!(compare("i16", "ule", 99).contains("cmp ult i16 %a, 100"));
    assert!(compare("i16", "sgt", 99).contains("cmp sge i16 %a, 100"));
    assert!(compare("i16", "sle", -5).contains("cmp slt i16 %a, -4"));
    // against the least value plus one: equality
    assert!(compare("i16", "uge", 1).contains("cmp ne i16 %a, 0"));
    assert!(compare("i16", "ult", 1).contains("cmp eq i16 %a, 0"));
    assert!(compare("i16", "ugt", 0).contains("cmp ne i16 %a, 0")); // through x >= 1
    assert!(compare("i16", "ule", 0).contains("cmp eq i16 %a, 0"));
    assert!(compare("i16", "sge", -32767).contains("cmp ne i16 %a, -32768"));
    assert!(compare("i8", "slt", -127).contains("cmp eq i8 %a, -128"));
    // decided by the type
    for (pred, k) in [("ugt", 65535), ("sgt", 32767), ("slt", -32768), ("ult", 0)] {
        let s = compare("i16", pred, k);
        assert!(!s.contains("cmp"), "{s}");
        assert!(s.contains("i1 false"), "{s}");
    }
    for (pred, k) in [("ule", 65535), ("sle", 32767), ("sge", -32768), ("uge", 0)] {
        let s = compare("i16", pred, k);
        assert!(!s.contains("cmp"), "{s}");
        assert!(s.contains("i1 true"), "{s}");
    }
    // the constant on the right
    let s = simplified("i16", "    %0 = cmp ult i16 10, %a\n    %1 = zext i1 %0 to i32\n    ret i32 %1\n");
    assert!(s.contains("cmp uge i16 %a, 11"), "{s}");
    // the six stay as they are
    for p in ["eq", "ne", "ult", "uge", "slt", "sge"] {
        assert!(compare("i16", p, 100).contains(&format!("cmp {p} i16 %a, 100")));
    }
}

#[test]
fn c9_an_element_of_a_two_dimensional_array_is_one_index_into_it() {
    // t[r][c] with r = a & 7, c = a & 15: stored through one index, loaded through two
    let text = "\
global @_t : 128

func @_f(i16 %a) -> i32 {
b0_entry:
    %0 = and i16 %a, 7
    %1 = mul i16 %0, 16
    %2 = and i16 %a, 15
    %3 = add i16 %1, %2
    %4 = ptradd @_t, i16 %3
    %9 = trunc i16 %a to i8
    store i8 %4, %9
    %5 = ptradd @_t, i16 %1
    %6 = ptradd %5, i16 %2
    %7 = load i8 %6
    %8 = zext i8 %7 to i32
    ret i32 %8
}
";
    let plain = parse(text);
    let mut m = parse(text);
    simplify_until_done(&mut m);
    let printed = function_text(&m, "_f");
    assert!(!printed.contains("ptradd %"), "{printed}"); // no ptradd of a ptradd left
    for a in EDGES {
        assert_eq!(call(&plain, "_f", &[a], 1000), call(&m, "_f", &[a], 1000), "{printed}");
    }
    // a constant second offset stays: the load folds it into its address
    let c = simplified_with("i16", "    %0 = and i16 %a, 7\n    %1 = ptradd @_g, i16 %0\n    %2 = ptradd %1, i16 3\n\
                                    \x20   %3 = ptrtoint ptr %2 to i32\n    ret i32 %3\n", "global @_g : 16\n\n");
    assert!(c.contains("ptradd %"), "{c}");
}

#[test]
fn c10_shifts_and_masks_that_keep_every_bit_are_the_value() {
    // (a >> 4) * 16 + (a & 15) is a
    let s = simplified("i16", "    %0 = lshr i16 %a, 4\n    %1 = mul i16 %0, 16\n    %2 = and i16 %a, 15\n\
                              \x20   %3 = add i16 %1, %2\n    %4 = zext i16 %3 to i32\n    ret i32 %4\n");
    assert!(!(s.contains("lshr") || s.contains("mul") || s.contains("add")), "{s}");
    // (a >> 3) << 3 is a & -8; with | and the other mask, a
    let s = simplified("i16", "    %0 = lshr i16 %a, 3\n    %1 = shl i16 %0, 3\n    %2 = and i16 %a, 7\n\
                              \x20   %3 = or i16 %2, %1\n    %4 = zext i16 %3 to i32\n    ret i32 %4\n");
    assert!(!(s.contains("lshr") || s.contains("shl") || s.contains("or ")), "{s}");
    let s = simplified("i16", "    %0 = ashr i16 %a, 2\n    %1 = shl i16 %0, 2\n    %2 = zext i16 %1 to i32\n    ret i32 %2\n");
    assert!(s.contains("and i16 %a, -4"), "{s}");
    // other shift counts and masks that overlap stay
    let s = simplified("i16", "    %0 = lshr i16 %a, 4\n    %1 = mul i16 %0, 8\n    %2 = zext i16 %1 to i32\n    ret i32 %2\n");
    assert!(s.contains("lshr") && s.contains("mul"), "{s}");
    let s = simplified("i16", "    %0 = and i16 %a, 12\n    %1 = and i16 %a, -8\n    %2 = add i16 %0, %1\n\
                              \x20   %3 = zext i16 %2 to i32\n    ret i32 %3\n");
    assert!(s.contains("add"), "{s}");
}

#[test]
fn c6_two_addresses_in_one_object_compare_as_their_offsets() {
    // p < data + 100 with p = data + i: i < 100, unsigned in 16 bits
    let s = simplified_with("i16", "    %0 = and i16 %a, 255\n    %1 = ptradd @_g, i16 %0\n    %2 = ptradd @_g, i16 100\n\
                                    \x20   %3 = cmp ult ptr %1, %2\n    %4 = zext i1 %3 to i32\n    ret i32 %4\n", "global @_g : 256\n\n");
    assert!(s.contains("cmp ult i16 %") && !s.contains("ptr %"), "{s}");
    // two variable offsets, one through two ptradds; equality too
    let s = simplified_with("i16", "    %0 = and i16 %a, 127\n    %1 = ptradd @_g, i16 %0\n    %2 = ptradd %1, i16 3\n\
                                    \x20   %5 = lshr i16 %a, 9\n    %6 = ptradd @_g, i16 %5\n\
                                    \x20   %3 = cmp eq ptr %2, %6\n    %4 = zext i1 %3 to i32\n    ret i32 %4\n", "global @_g : 256\n\n");
    assert!(s.contains("cmp eq i16") && !s.contains("cmp eq ptr"), "{s}");
    // different objects, or a pointer of unknown target: they stay pointers
    let s = simplified_with("i16", "    %0 = and i16 %a, 255\n    %1 = ptradd @_g, i16 %0\n    %2 = ptradd @_h, i16 100\n\
                                    \x20   %3 = cmp ult ptr %1, %2\n    %4 = zext i1 %3 to i32\n    ret i32 %4\n",
        "global @_g : 256\nglobal @_h : 256\n\n");
    assert!(s.contains("cmp ult ptr"), "{s}");
}
