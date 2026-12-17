//! What the whole optimizer makes narrower: 32-bit arithmetic C asks for done in 16 or 8 bits where the result
//! is the same (`passes::narrow` with the passes around it). The cases are those of `dampf.mir.NarrowTest`.

mod support;

use dampfr_mir::optimizer;
use support::*;

/// The instructions after the optimizer, without the header, the labels and the "; from" comments.
fn optimize(body: &str) -> String {
    let mut m = parse(body);
    optimizer::run_verified(&mut m, true, &dampfr_mir::pass_limit::PassLimit::none());
    verify(&m);
    print(&m).lines().filter(|l| l.starts_with("    ")).map(|l| format!("{}\n", l.trim())).collect()
}

#[test]
fn an_addition_truncated_to_16_bits_is_done_in_16_bits() {
    assert_eq!("\
%0 = add i16 %a, %b
ret i16 %0
", optimize("\
func @_f(i16 %a, i16 %b) -> i16 {
b0_entry:
    %0 = zext i16 %a to i32
    %1 = zext i16 %b to i32
    %2 = add i32 %0, %1
    %3 = trunc i32 %2 to i16
    ret i16 %3
}
"));
}

#[test]
fn a_signed_compare_of_sign_extended_values_is_narrow() {
    assert_eq!("\
%0 = cmp slt i16 %a, 16
br %0, b1, b2
ret i8 0
ret i8 1
", optimize("\
func @_f(i16 %a) -> i8 {
b0_entry:
    %0 = sext i16 %a to i32
    %1 = cmp slt i32 %0, 16
    br %1, b1, b2
b1:
    ret i8 0
b2:
    ret i8 1
}
"));
}

#[test]
fn a_shift_of_a_non_negative_value_is_a_logical_shift() {
    // (int16_t)(x >> 3) for a uint16_t x: int is signed, so C shifts arithmetically; x >= 0
    assert_eq!("\
%0 = lshr i16 %x, 3
ret i16 %0
", optimize("\
func @_f(i16 %x) -> i16 {
b0_entry:
    %0 = zext i16 %x to i32
    %1 = ashr i32 %0, 3
    %2 = trunc i32 %1 to i16
    ret i16 %2
}
"));
}

#[test]
fn a_sum_that_may_overflow_16_bits_stays_wide() {
    // (x - 16) >> 3: x - 16 can be below -32768, so 16 bits would give a different result
    assert_eq!("\
%0 = sext i16 %x to i32
%1 = add i32 %0, -16
%2 = ashr i32 %1, 3
%3 = trunc i32 %2 to i16
ret i16 %3
", optimize("\
func @_f(i16 %x) -> i16 {
b0_entry:
    %0 = sext i16 %x to i32
    %1 = sub i32 %0, 16
    %2 = ashr i32 %1, 3
    %3 = trunc i32 %2 to i16
    ret i16 %3
}
"));
}

#[test]
fn an_array_index_is_computed_in_16_bits() {
    assert_eq!("\
%0 = shl i16 %i, 2
%1 = ptradd @_table, i16 %0
%2 = load i16 %1
ret i16 %2
", optimize("\
global @_table : 400

func @_f(i16 %i) -> i16 {
b0_entry:
    %0 = zext i16 %i to i32
    %1 = shl i32 %0, 2
    %2 = ptradd @_table, i32 %1
    %3 = load i16 %2
    ret i16 %3
}
"));
}

#[test]
fn a_truth_value_compared_with_zero_is_itself() {
    assert_eq!("\
%0 = cmp ult i8 %a, %b
br %0, b1, b2
ret i8 0
ret i8 1
", optimize("\
func @_f(i8 %a, i8 %b) -> i8 {
b0_entry:
    %0 = zext i8 %a to i32
    %1 = zext i8 %b to i32
    %2 = cmp slt i32 %0, %1
    %3 = zext i1 %2 to i32
    %4 = cmp ne i32 %3, 0
    br %4, b1, b2
b1:
    ret i8 0
b2:
    ret i8 1
}
"));
}

#[test]
fn a_conditional_expression_truncated_to_16_bits_is_narrow() {
    // (uint16_t)(d > 0 ? x - 64 : x + 64)
    assert_eq!("\
%0 = cmp sge i16 %d, 1
br %0, b1, b2
%1 = add i16 %x, -64
jump b3
%2 = add i16 %x, 64
jump b3
%3 = phi i16 [b1, %1], [b2, %2]
ret i16 %3
", optimize("\
func @_f(i16 %d, i16 %x) -> i16 {
b0_entry:
    %0 = cmp sgt i16 %d, 0
    br %0, b1, b2
b1:
    %1 = zext i16 %x to i32
    %2 = sub i32 %1, 64
    jump b3
b2:
    %3 = zext i16 %x to i32
    %4 = add i32 %3, 64
    jump b3
b3:
    %5 = phi i32 [b1, %2], [b2, %4]
    %6 = trunc i32 %5 to i16
    ret i16 %6
}
"));
}

#[test]
fn a_condition_on_the_path_lets_a_sum_be_narrow() {
    // if (sy < 16) return 0; return (int16_t)((sy - 16) >> 3);
    assert_eq!("\
%0 = cmp slt i16 %sy, 16
br %0, b1, b2
ret i16 0
%1 = add i16 %sy, -16
%2 = lshr i16 %1, 3
ret i16 %2
", optimize("\
func @_f(i16 %sy) -> i16 {
b0_entry:
    %0 = sext i16 %sy to i32
    %1 = cmp slt i32 %0, 16
    br %1, b1, b2
b1:
    ret i16 0
b2:
    %2 = sext i16 %sy to i32
    %3 = sub i32 %2, 16
    %4 = ashr i32 %3, 3
    %5 = trunc i32 %4 to i16
    ret i16 %5
}
"));
}

#[test]
fn a_comparison_the_ranges_decide_is_a_constant() {
    // for (i = 0; i < 16; i++) { if (i < 20) ... }: the inner test is always true
    assert_eq!("\
jump b1
%0 = phi i8 [b0_entry, 0], [b2, %2]
%1 = cmp ult i8 %0, 16
br %1, b2, b3
store i8 @_g, %0
%2 = add i8 %0, 1
jump b1
ret
", optimize("\
global @_g : 1

func @_f() -> void {
b0_entry:
    jump b1
b1:
    %0 = phi i8 [b0_entry, 0], [b5, %3]
    %1 = cmp ult i8 %0, 16
    br %1, b2, b3
b2:
    %2 = cmp ult i8 %0, 20
    br %2, b4, b5
b4:
    store i8 @_g, %0
    jump b5
b5:
    %3 = add i8 %0, 1
    jump b1
b3:
    ret
}
"));
}
