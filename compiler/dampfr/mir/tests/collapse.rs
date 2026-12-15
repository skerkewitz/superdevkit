//! A nest that walks a table row by row becomes one loop (`passes::collapse`). The cases are those of
//! `dampf.mir.CollapseTest`.

mod support;

use dampfr_mir::interpret::Interpreter;
use dampfr_mir::mir::Module;
use dampfr_mir::passes::collapse;
use support::*;

/// The sum of a table row by row, as the optimizer leaves table-2d's rows_u16: the outer loop steps the offset
/// %1 from START by STEP while %1 < LIMIT, the inner loop steps %5 by INNER from %1 while %5 < %1 + STEP. BODY
/// is extra code in the inner loop's body.
fn rows(start: i64, step: i64, limit: i64, inner: i64, body: &str) -> String {
    format!("\
global @_t : 256

func @_rows() -> i16 {{
b0_entry:
    jump b1_for
b1_for:
    %0 = phi i16 [b0_entry, 0], [b5_for, %4]
    %1 = phi i16 [b0_entry, {start}], [b5_for, %2]
    %2 = add i16 %1, {step}
    %3 = cmp ult i16 %1, {limit}
    br %3, b5_for, b4_endfor
b4_endfor:
    ret i16 %0
b5_for:
    %4 = phi i16 [b6_body, %10], [b1_for, %0]
    %5 = phi i16 [b6_body, %11], [b1_for, %1]
    %6 = cmp ult i16 %5, %2
    br %6, b6_body, b1_for
b6_body:
    %7 = ptradd @_t, i16 %5
    %8 = load i8 %7
    %9 = zext i8 %8 to i16
{body}
    %10 = add i16 %4, %9
    %11 = add i16 %5, {inner}
    jump b5_for
}}

func @_fill() -> void {{
b0_entry:
    jump b1
b1:
    %0 = phi i16 [b0_entry, 0], [b2, %2]
    %1 = cmp ult i16 %0, 256
    br %1, b2, b3
b2:
    %3 = ptradd @_t, i16 %0
    %4 = mul i16 %0, 7
    %5 = trunc i16 %4 to i8
    store i8 %3, %5
    %2 = add i16 %0, 1
    jump b1
b3:
    ret
}}
")
}

/// Collapse on @_rows: whether it changed something, and that the result is the same.
fn collapses(program: &str) -> bool {
    let before = parse(program);
    let mut after = parse(program);
    verify(&after);
    let changed = collapse::run(function(&mut after, "_rows"));
    verify(&after);
    assert_eq!(run(&before), run(&after), "{}", function_text(&after, "_rows"));
    changed
}

fn run(m: &Module) -> i64 {
    let mut interpreter = Interpreter::new(m, 1_000_000);
    interpreter.call("_fill", vec![]);
    interpreter.call("_rows", vec![])
}

/// Whether `rest` starts with `word` and no letter, digit or `_` follows it.
fn word_at(rest: &str, word: &str) -> bool {
    rest.strip_prefix(word).is_some_and(|after| !after.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
}

#[test]
fn the_rows_of_a_table_are_one_loop() {
    let mut m = parse(&rows(0, 16, 113, 1, ""));
    assert!(collapse::run(function(&mut m, "_rows")));
    let text = function_text(&m, "_rows");
    // the inner loop walks to the end of the last row and leaves to where the outer loop left
    assert!(text.lines().any(|l| l.split_once("= cmp ult i16 %")
        .and_then(|(_, rest)| rest.split_once(", ")).is_some_and(|(_, k)| word_at(k, "128"))), "{text}");
    assert!(text.lines().any(|l| l.trim_start().strip_prefix("br %")
        .and_then(|rest| rest.split_once(", ")).is_some_and(|(_, targets)| word_at(targets, "b6_body, b4_endfor"))), "{text}");
    assert!(collapses(&rows(0, 16, 113, 1, "")));
}

#[test]
fn rows_that_do_not_fill_the_bound_and_no_rows_at_all() {
    assert!(collapses(&rows(32, 16, 100, 1, "")), "rows 2 to 6: the end is 112");
    assert!(collapses(&rows(144, 16, 113, 1, "")), "the start is past the bound: no row, as before");
}

#[test]
fn not_where_the_body_reads_the_rows_offset() {
    assert!(!collapses(&rows(0, 16, 113, 1, "    %12 = add i16 %9, %1")));
}

#[test]
fn a_step_that_divides_the_row_and_one_that_does_not() {
    assert!(collapses(&rows(0, 16, 113, 2, "")), "words: x ends at o + 16 as well");
    assert!(!collapses(&rows(0, 16, 113, 3, "")), "16 is no multiple of 3: x passes o + 16");
}

#[test]
fn not_where_the_end_does_not_fit_the_type() {
    // rows of 16 up to 0xFFF8: the last row ends at 0x10000
    let mut m = parse(&rows(0xFF00, 16, 0xFFF8, 1, ""));
    assert!(!collapse::run(function(&mut m, "_rows")));
}

#[test]
fn not_with_work_per_row() {
    // a store in the outer loop, after the inner one: one per row
    let program = rows(0, 16, 113, 1, "").replace("\
    %2 = add i16 %1, 16
    %3 = cmp ult i16 %1, 113
    br %3, b5_for, b4_endfor
", "\
    %2 = add i16 %1, 16
    %3 = cmp ult i16 %1, 113
    br %3, b7_row, b4_endfor
b7_row:
    %12 = ptradd @_t, i16 255
    store i8 %12, 1
    jump b5_for
").replace("[b1_for, %0]", "[b7_row, %0]").replace("[b1_for, %1]", "[b7_row, %1]");
    assert!(!collapses(&program));
}

#[test]
fn not_where_the_exit_has_another_way_in() {
    let program = rows(0, 16, 113, 1, "").replace("\
b0_entry:
    jump b1_for
b1_for:
    %0 = phi i16 [b0_entry, 0], [b5_for, %4]", "\
b0_entry:
    %12 = load i8 @_t
    %13 = cmp eq i8 %12, 99
    br %13, b4_endfor, b1_for
b1_for:
    %0 = phi i16 [b0_entry, 0], [b5_for, %4]").replace("\
b4_endfor:
    ret i16 %0", "\
b4_endfor:
    %14 = phi i16 [b0_entry, 5], [b1_for, %0]
    ret i16 %14");
    assert!(!collapses(&program));
}
