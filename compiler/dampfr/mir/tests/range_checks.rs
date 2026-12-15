//! Chains of tests against neighbouring constants become one range check (`passes::range_checks`). The cases
//! are those of `dampf.mir.RangeChecksTest`.

mod support;

use dampfr_mir::passes::range_checks;
use support::*;

/// x == a || x == b (|| x == c ...), as branches, with a φ where the ways meet.
fn or(ty: &str, ks: &[i64]) -> String {
    let mut s = format!("func @_f({ty} %x) -> i8 {{\nb0_entry:\n");
    for (i, k) in ks.iter().enumerate() {
        if i > 0 {
            s += &format!("b{}_or:\n", 10 + i);
        }
        s += &format!("    %{i} = cmp eq {ty} %x, {k}\n");
        let next = if i + 1 < ks.len() { format!("b{}_or", 11 + i) } else { "b2_no".to_string() };
        s += &format!("    br %{i}, b1_yes, {next}\n");
    }
    s += "b1_yes:\n    jump b3_join\nb2_no:\n    jump b3_join\n";
    s += "b3_join:\n    %9 = phi i8 [b1_yes, 1], [b2_no, 0]\n    ret i8 %9\n}\n";
    s
}

/// x != a && x != b: the same with the branches swapped.
fn and(ty: &str, a: i64, b: i64) -> String {
    format!("func @_f({ty} %x) -> i8 {{\nb0_entry:\n\
             \x20   %0 = cmp ne {ty} %x, {a}\n    br %0, b10_and, b1_no\n\
             b10_and:\n    %1 = cmp ne {ty} %x, {b}\n    br %1, b2_yes, b1_no\n\
             b1_no:\n    ret i8 0\nb2_yes:\n    ret i8 7\n}}\n")
}

fn same(text: &str, inputs: &[i64], merged: bool) {
    let plain = parse(text);
    let mut checked = parse(text);
    let blocks = checked.functions[0].blocks.len();
    range_checks::run(&mut checked.functions[0]);
    verify(&checked);
    assert_eq!(merged, checked.functions[0].blocks.len() < blocks, "merged:\n{}", print(&checked));
    for &x in inputs {
        assert_eq!(call(&plain, "_f", &[x], u64::MAX), call(&checked, "_f", &[x], u64::MAX), "x = {x}:\n{}", print(&checked));
    }
}

fn all8() -> Vec<i64> {
    (0..256).collect()
}

#[test]
fn neighbouring_constants_merge() {
    same(&or("i8", &[2, 3]), &all8(), true);
    same(&or("i8", &[3, 2]), &all8(), true);
    same(&or("i8", &[0, 1]), &all8(), true);
    same(&or("i8", &[254, 255]), &all8(), true);
    same(&or("i8", &[2, 3, 4]), &all8(), true);
    same(&or("i8", &[4, 2, 3]), &all8(), true);
    same(&or("i8", &[4, 5, 6, 7]), &all8(), true); // {4, 5} as a mask, then {4..6}, then {4..7} as a mask
    same(&and("i8", 2, 3), &all8(), true);
    let wide = [0, 1, 2, 99, 100, 101, 102, 103, 0x7FFF, 0x8000, 0xFFFF];
    same(&or("i16", &[100, 101]), &wide, true);
    same(&or("i16", &[0xFFFE, 0xFFFF]), &wide, true);
}

#[test]
fn other_constants_stay() {
    same(&or("i8", &[2, 4]), &all8(), false);
    same(&or("i8", &[255, 0]), &all8(), false); // would wrap around
}
