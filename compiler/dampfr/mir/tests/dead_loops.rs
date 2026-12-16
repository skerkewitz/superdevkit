//! A loop without effects or used results goes, where it is proved to end (`passes::dead_loops`). The cases
//! are those of `dampf.mir.DeadLoopsTest`.

mod support;

use dampfr_mir::passes::dead_loops;
use dampfr_mir::{dead_code, loops};
use support::*;

/// A counting loop: stays while %0 PRED N, steps %0 by STEP; %a is used after it.
fn counting(ty: &str, pred: &str, n: i64, step: i64, body: &str) -> String {
    format!("\
func @_main({ty} %a) -> {ty} {{
b0_entry:
    jump b1_head
b1_head:
    %0 = phi {ty} [b0_entry, %a], [b2_body, %2]
    %1 = cmp {pred} {ty} %0, {n}
    br %1, b2_body, b3_end
b2_body:
{body}
    %2 = add {ty} %0, {step}
    jump b1_head
b3_end:
    ret {ty} %a
}}
")
}

fn removes(program: &str) -> bool {
    let mut m = parse(program);
    dead_code::run(function(&mut m, "_main"));
    let removed = dead_loops::run(function(&mut m, "_main"));
    verify(&m);
    if removed {
        assert!(loops::find(function(&mut m, "_main")).is_empty(), "no loop left");
        let plain = parse(program);
        for a in [0, 1, 5, 9, 200] {
            assert_eq!(call(&plain, "_main", &[a], 1_000_000), call(&m, "_main", &[a], 1_000_000));
        }
    }
    removed
}

#[test]
fn finite_loops_without_effects_go() {
    assert!(removes(&counting("i16", "ult", 10, 1, "")));
    assert!(removes(&counting("i16", "ult", 10, 1, "    %9 = mul i16 %0, 3"))); // a result nobody reads
    assert!(removes(&counting("i8", "ult", 255, 1, ""))); // 255 + 1 - 1 fits a byte
    assert!(removes(&counting("i16", "ne", 7, 3, ""))); // an odd step meets 7
    assert!(removes(&counting("i16", "sge", -99, -2, ""))); // counting down, signed (canonical: no sgt)
    assert!(removes(&counting("i16", "uge", 4, -1, "")));
}

#[test]
fn what_the_counted_loop_proves_goes() {
    // an even step that meets a constant from a constant start
    assert!(removes(&counting("i16", "ne", 40, 2, "").replace("[b0_entry, %a]", "[b0_entry, 0]")));
    // up to a parameter: the counter reaches it before it could wrap
    assert!(removes(&counting("i16", "ult", 0, 1, "").replace("%0, 0\n", "%0, %a\n")));
    // a byte zero-extended and compared with a word below 256
    assert!(removes("\
func @_main(i16 %a) -> i16 {
b0_entry:
    %9 = and i16 %a, 255
    jump b1_head
b1_head:
    %0 = phi i8 [b0_entry, 0], [b2_body, %2]
    %3 = zext i8 %0 to i16
    %1 = cmp ult i16 %3, %9
    br %1, b2_body, b3_end
b2_body:
    %2 = add i8 %0, 1
    jump b1_head
b3_end:
    ret i16 %a
}
"));
    // ... but not with a word that may be 256 or more: the byte would wrap first
    assert!(!removes("\
func @_main(i16 %a) -> i16 {
b0_entry:
    jump b1_head
b1_head:
    %0 = phi i8 [b0_entry, 0], [b2_body, %2]
    %3 = zext i8 %0 to i16
    %1 = cmp ult i16 %3, %a
    br %1, b2_body, b3_end
b2_body:
    %2 = add i8 %0, 1
    jump b1_head
b3_end:
    ret i16 %a
}
"));
}

#[test]
fn loops_that_might_not_end_stay() {
    assert!(!removes(&counting("i16", "ne", 7, 2, ""))); // 2, 4, 6, 8, ...: never 7 from an even start
    assert!(!removes(&counting("i8", "ule", 255, 1, ""))); // every byte is at most 255
    assert!(!removes(&counting("i8", "ult", 255, 2, ""))); // 254 + 2 wraps to 0
    assert!(!removes(&counting("i16", "uge", 0, -1, ""))); // every value is at least 0
    assert!(!removes(&counting("i16", "eq", 7, 1, "")));
    assert!(!removes("\
func @_main(i16 %a) -> i16 {
b0_entry:
    jump b1_forever
b1_forever:
    jump b1_forever
}
"));
}

#[test]
fn loops_with_effects_or_results_stay() {
    assert!(!removes(&counting("i16", "ult", 10, 1, "    store i16 @_g, %0")
        .replace("func @_main", "global @_g : 2\n\nfunc @_main")));
    assert!(!removes("\
func @_main(i16 %a) -> i16 {
b0_entry:
    jump b1_head
b1_head:
    %0 = phi i16 [b0_entry, %a], [b2_body, %2]
    %1 = cmp ult i16 %0, 10
    br %1, b2_body, b3_end
b2_body:
    %2 = add i16 %0, 1
    jump b1_head
b3_end:
    ret i16 %0
}
"));
}

#[test]
fn a_loop_around_one_that_might_not_end_stays() {
    assert!(!removes("\
func @_main(i16 %a) -> i16 {
b0_entry:
    jump b1_outer
b1_outer:
    %0 = phi i16 [b0_entry, 0], [b3_next, %4]
    %1 = cmp ult i16 %0, 10
    br %1, b2_inner, b4_end
b2_inner:
    %2 = phi i16 [b1_outer, %a], [b2_inner, %3]
    %3 = add i16 %2, 2
    %5 = cmp ne i16 %3, 7
    br %5, b2_inner, b3_next
b3_next:
    %4 = add i16 %0, 1
    jump b1_outer
b4_end:
    ret i16 %a
}
"));
}
