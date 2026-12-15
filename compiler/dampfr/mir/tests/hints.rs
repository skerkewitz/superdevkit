//! A `DAMPF_RANGE` check stops the interpreter where its hint does not hold. The case is the second of
//! `dampf.mir.HintsTest`; its first, the range after the check, is in `src/analysis/hints.rs`.

mod support;

use std::panic::{AssertUnwindSafe, catch_unwind};
use support::*;

const PROGRAM: &str = "\
func @_f(i8 %n) -> i8 {
b0_entry:
    %0 = cmp ult i8 %n, 11
    br %0, b2_range, b1_hint
b1_hint:
    unreachable
b2_range:
    %1 = add i8 %n, 1
    ret i8 %1
}
";

#[test]
fn the_interpreter_fails_when_a_hint_does_not_hold() {
    let m = parse(PROGRAM);
    assert_eq!(6, call(&m, "_f", &[5], 1000));
    let stop = catch_unwind(AssertUnwindSafe(|| call(&m, "_f", &[11], 1000))).expect_err("11 is outside the range");
    let message = stop.downcast_ref::<String>().cloned()
        .or_else(|| stop.downcast_ref::<&str>().map(|s| (*s).to_string())).unwrap_or_default();
    assert!(message.contains("a hint does not hold"), "{message}");
}
