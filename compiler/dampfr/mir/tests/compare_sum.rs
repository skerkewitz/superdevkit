//! A 32-bit comparison with a sum of sign-extended 16-bit values becomes a test that the sum fits and a 16-bit
//! comparison (`passes::compare_sum`). The cases are those of `dampf.mir.CompareSumTest`.

mod support;

use dampfr_mir::interpret::Interpreter;
use dampfr_mir::mir::MType;
use dampfr_mir::passes::compare_sum;
use support::*;

const VALUES: [i64; 18] = [-32768, -32767, -32736, -32735, -33, -32, -31, -1, 0, 1, 31, 32, 33, 32734, 32735, 32736, 32766, 32767];
const CONSTANTS: [i64; 12] = [1, 2, 32, 255, 16384, 32767, -1, -2, -32, -255, -16384, -32767];
const PREDS: [&str; 6] = ["eq", "ne", "slt", "sle", "sgt", "sge"];

fn program(pred: &str, k: i64, sum_right: bool) -> String {
    let cmp = if sum_right { "%x, %s" } else { "%s, %x" };
    format!("\
func @_f(i16 %a, i16 %b) -> i16 {{
b0_entry:
    %x = sext i16 %a to i32
    %y = sext i16 %b to i32
    %s = add i32 %y, {k}
    %c = cmp {pred} i32 {cmp}
    br %c, b1_yes, b2_no
b1_yes:
    jump b3_join
b2_no:
    jump b3_join
b3_join:
    %r = phi i16 [b1_yes, 11], [b2_no, 22]
    ret i16 %r
}}
")
}

#[test]
fn every_comparison_gives_what_the_thirty_two_bit_one_gives() {
    for pred in PREDS {
        for k in CONSTANTS {
            for right in [true, false] {
                let plain = parse(&program(pred, k, right));
                let mut split = parse(&program(pred, k, right));
                assert!(compare_sum::run(function(&mut split, "_f")), "{pred} {k}");
                verify(&split);
                let mut want = Interpreter::new(&plain, 1_000_000);
                let mut got = Interpreter::new(&split, 1_000_000);
                for a in VALUES {
                    for b in VALUES {
                        let args = vec![MType::I16.wrap(a), MType::I16.wrap(b)];
                        assert_eq!(want.call("_f", args.clone()), got.call("_f", args),
                            "{a} {pred} {b} + {k} (sum right: {right})");
                    }
                }
            }
        }
    }
}

#[test]
fn a_sum_of_a_thirty_two_bit_value_stays() {
    let mut m = parse("\
func @_f(i32 %a, i32 %b) -> i16 {
b0_entry:
    %s = add i32 %b, 32
    %c = cmp sgt i32 %a, %s
    br %c, b1_yes, b2_no
b1_yes:
    ret i16 1
b2_no:
    ret i16 0
}
");
    assert!(!compare_sum::run(function(&mut m, "_f")));
}

#[test]
fn a_test_that_leaves_a_loop_stays() {
    let mut m = parse("\
func @_f(i16 %n) -> i16 {
b0_entry:
    jump b1_head
b1_head:
    %i = phi i16 [b0_entry, 0], [b2_body, %j]
    %x = sext i16 %i to i32
    %y = sext i16 %n to i32
    %s = add i32 %y, 2
    %c = cmp slt i32 %x, %s
    br %c, b2_body, b3_end
b2_body:
    %j = add i16 %i, 1
    jump b1_head
b3_end:
    ret i16 %i
}
");
    assert!(!compare_sum::run(function(&mut m, "_f")));
}
