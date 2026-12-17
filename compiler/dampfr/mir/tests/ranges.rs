//! The range analysis on loops longer than its widening limit, parameter ranges from calls, and the checker that
//! runs the interpreter with every value held to its range. The cases of `dampf.mir.RangesTest`.

mod support;

use dampfr_mir::analysis::ranges::{self, Range, Ranges, WIDEN_AFTER};
use dampfr_mir::interpret::Interpreter;
use dampfr_mir::loops;
use dampfr_mir::mir::{BlockId, Function, Module, ParamId, Value};
use dampfr_mir::passes::param_ranges;
use support::*;

fn range(lo: i64, hi: i64) -> Range {
    Range::new(lo, hi)
}

fn named<'a>(m: &'a Module, name: &str) -> &'a Function {
    m.function(name).unwrap()
}

/// The `k`th instruction of block `b`.
fn instr(f: &Function, b: usize, k: usize) -> Value {
    Value::Instr(f.blocks[b].instrs[k])
}

/// The first instruction of the first loop's head: its counter.
fn counter_phi(f: &Function) -> Value {
    let head = loops::find(f)[0].head;
    Value::Instr(f.blocks[head.0].instrs[0])
}

/// Calls `name` with each list of arguments in one interpreter that the checker observes.
fn checked(m: &Module, name: &str, calls: &[Vec<i64>], steps: u64) {
    let mut interpreter = Interpreter::new(m, steps);
    interpreter.observe(ranges::checker(m));
    for args in calls {
        interpreter.call(name, args.clone());
    }
}

const LOOP: &str = "\
global @_a : 1536

func @_clear() -> void {
b0_entry:
    jump b1_for
b1_for:
    %0 = phi i16 [b0_entry, 0], [b2_body, %4]
    %1 = cmp ult i16 %0, 768
    br %1, b2_body, b3_end
b2_body:
    %2 = shl i16 %0, 1
    %3 = ptradd @_a, i16 %2
    store i16 %3, 0
    %4 = add i16 %0, 1
    jump b1_for
b3_end:
    ret
}
";

#[test]
fn a_long_loops_counter_is_narrowed_after_widening() {
    let m = parse(LOOP);
    let f = named(&m, "_clear");
    assert_eq!(Ranges::analyze(f).of(f, &counter_phi(f)), Some(range(0, 768)));
}

const CALLS: &str = "\
global @_t : 64

func @_get(i16 %i, i16 %j) -> i8 {
b0_entry:
    %0 = ptradd @_t, i16 %i
    %1 = load i8 %0
    ret i8 %1
}

func @_main(i16 %n) -> i8 {
b0_entry:
    %0 = call i8 @_get(i16 3, i16 %n)
    %1 = call i8 @_get(i16 40, i16 %n)
    %2 = add i8 %0, %1
    ret i8 %2
}
";

#[test]
fn parameters_get_the_range_of_their_arguments() {
    let mut m = parse(CALLS);
    assert!(param_ranges::run(&mut m));
    let get = named(&m, "_get");
    assert_eq!(get.param_known.get(&ParamId(0)), Some(&range(3, 40)));
    assert_eq!(get.param_known.get(&ParamId(1)), None); // %n is anything: no range
    assert!(named(&m, "_main").param_known.is_empty()); // no caller
    checked(&m, "_main", &[vec![5]], 10_000);
}

const ABS: &str = "\
func @_abs(i8 %a, i8 %b) -> i16 {
b0_entry:
    %0 = zext i8 %a to i16
    %1 = zext i8 %b to i16
    %2 = sub i16 %0, %1
    %3 = cmp slt i16 %2, 0
    br %3, b1_neg, b2_join
b1_neg:
    %4 = sub i16 0, %2
    jump b2_join
b2_join:
    %5 = phi i16 [b1_neg, %4], [b0_entry, %2]
    ret i16 %5
}
";

#[test]
fn a_phi_operand_has_the_range_of_its_edge() {
    // abs of a difference of two bytes: on the edge where x < 0 is false, x is not negative
    let m = parse(ABS);
    let f = named(&m, "_abs");
    let b2 = f.blocks.iter().position(|b| b.name.starts_with("b2")).unwrap();
    assert_eq!(Ranges::analyze(f).of(f, &instr(f, b2, 0)), Some(range(0, 255)));
    let values = [0, 1, 200, 255];
    let calls: Vec<Vec<i64>> = values.iter().flat_map(|&a| values.iter().map(move |&b| vec![a, b])).collect();
    checked(&m, "_abs", &calls, 10_000);
}

/// A loop that stays while counter PRED bound, stepping it from start by step: the counter's signed range, or its
/// unsigned one. The loop runs under the checker first.
fn counter(ty: &str, start: i64, pred: &str, bound: i64, step: i64, unsigned: bool) -> Option<Range> {
    let m = parse(&format!("\
func @_count() -> i16 {{
b0_entry:
    jump b1_for
b1_for:
    %0 = phi {ty} [b0_entry, {start}], [b2_body, %2]
    %1 = cmp {pred} {ty} %0, {bound}
    br %1, b2_body, b3_end
b2_body:
    %2 = add {ty} %0, {step}
    jump b1_for
b3_end:
    %3 = sext {ty} %0 to i16
    ret i16 %3
}}
"));
    checked(&m, "_count", &[vec![]], 1_000_000); // every value lies in its range
    let f = named(&m, "_count");
    let r = Ranges::analyze(f);
    if unsigned { r.of_unsigned(f, &counter_phi(f)) } else { r.of(f, &counter_phi(f)) }
}

#[test]
fn widening_keeps_the_end_that_did_not_move() {
    // more rounds than WIDEN_AFTER: the end that moves is widened, the other stays
    assert_eq!(counter("i16", 0, "slt", 100, 1, false), Some(range(0, 100))); // signed, up
    assert_eq!(counter("i16", 0, "slt", 30, 1, false), Some(range(0, 30))); // past 24 rounds
    assert_eq!(counter("i16", 99, "sge", 0, -1, false), Some(range(-1, 99))); // signed, down
    assert_eq!(counter("i16", 0, "ult", 300, 1, false), Some(range(0, 300))); // unsigned
    // a byte counter that really wraps (1, 2, ..., 127, -128, ..., -1, 0): its whole type
    assert_eq!(counter("i8", 1, "ne", 0, 1, false), Some(range(-128, 127)));
}

#[test]
fn bytes_above_127_have_an_unsigned_range() {
    // 0..128 and 0..199 are no signed intervals of a byte, but unsigned ones
    assert_eq!(counter("i8", 0, "ult", 129, 1, true), Some(range(0, 129)));
    assert_eq!(counter("i8", 0, "ult", 200, 1, true), Some(range(0, 200)));
    assert_eq!(counter("i8", 0, "ult", 255, 1, true), Some(range(0, 255)));
    assert_eq!(counter("i8", 0, "ult", 200, 1, false), Some(range(-128, 127))); // the signed reading: all
    // down: 200, 199, ..., 1, and 0 when the loop ends; with != 0, the canonical form of > 0, iterating finds no
    // bound, the counted loop does (CountedLoops)
    assert_eq!(counter("i8", 200, "uge", 1, -1, true), Some(range(0, 200)));
    assert_eq!(counter("i8", 200, "ne", 0, -1, true), Some(range(0, 200)));
    assert_eq!(counter("i8", 255, "uge", 1, -1, true), Some(range(0, 255)));
    // an unsigned condition bounds a byte above 127, and its zero extension gets that range
    let m = parse("\
func @_f(i8 %a) -> i16 {
b0_entry:
    %0 = cmp ult i8 %a, 200
    br %0, b1_low, b2_high
b1_low:
    %1 = zext i8 %a to i16
    ret i16 %1
b2_high:
    %2 = add i8 %a, -200
    %3 = zext i8 %2 to i16
    ret i16 %3
}
");
    let f = named(&m, "_f");
    let r = Ranges::analyze(f);
    assert_eq!(r.of(f, &instr(f, 1, 0)), Some(range(0, 199)));
    assert_eq!(r.of(f, &instr(f, 2, 1)), Some(range(0, 55))); // 200..255 - 200
    checked(&m, "_f", &(0..256).map(|a| vec![a]).collect::<Vec<_>>(), 100_000);
}

#[test]
fn a_counter_tested_with_not_equal_has_the_range_of_its_loop() {
    // d_u8_ne100 and n_u16_ne100: iterating finds no bound, the counted loop 0..100
    assert_eq!(counter("i8", 0, "ne", 100, 1, true), Some(range(0, 100)));
    assert_eq!(counter("i16", 0, "ne", 100, 1, false), Some(range(0, 100)));
    // g_u16_down: in the body i != 0 cuts 0 off, so i - 1 is an index 0..99
    let m = parse("\
global @_data : 100

func @_f() -> i16 {
b0_entry:
    jump b1_for
b1_for:
    %0 = phi i16 [b0_entry, 100], [b2_body, %3]
    %1 = phi i16 [b0_entry, 0], [b2_body, %7]
    %2 = cmp ne i16 %0, 0
    br %2, b2_body, b4_end
b2_body:
    %3 = add i16 %0, -1
    %4 = ptradd @_data, i16 %3
    %5 = load i8 %4
    %6 = zext i8 %5 to i16
    %7 = add i16 %1, %6
    jump b1_for
b4_end:
    ret i16 %1
}
");
    let f = named(&m, "_f");
    let r = Ranges::analyze(f);
    let (phi, index) = (instr(f, 1, 0), instr(f, 2, 0));
    assert_eq!(r.of(f, &phi), Some(range(0, 100)));
    assert_eq!(r.at(f, &phi, BlockId(2)), Some(range(1, 100)));
    assert_eq!(r.of(f, &index), Some(range(0, 99)));
    checked(&m, "_f", &[vec![]], 100_000);
}

#[test]
fn a_cast_made_before_a_condition_follows_its_operand_after_it() {
    // zext(n) is computed before the test n < 13; where the test holds, it is 0..12 too
    let m = parse("\
func @_f(i8 %n) -> i16 {
b0_entry:
    %0 = zext i8 %n to i16
    %1 = cmp ult i8 %n, 13
    br %1, b1_small, b2_big
b1_small:
    ret i16 %0
b2_big:
    ret i16 0
}
");
    let f = named(&m, "_f");
    let r = Ranges::analyze(f);
    let z = instr(f, 0, 0);
    assert_eq!(r.of(f, &z), Some(range(0, 255)));
    assert_eq!(r.at(f, &z, BlockId(1)), Some(range(0, 12)));
}

const UNTIL_NOT_EQUAL: &str = "\
global @_n : 2
global @_a : 128

func @_f() -> void {
b0_entry:
    jump b1_while
b1_while:
    %0 = phi i16 [b0_entry, 1], [b5_next, %3]
    %1 = load i16 @_n
    %2 = cmp ne i16 %0, %1
    br %2, b2_do, b3_end
b2_do:
    %4 = and i16 %0, 63
    %5 = mul i16 %4, 2
    %6 = ptradd @_a, i16 %5
    %7 = load i16 %6
    %8 = cmp ne i16 %7, 0
    br %8, b3_end, b4_step
b4_step:
    %9 = cmp ugt i16 %0, %0
    br %9, b3_end, b5_next
b5_next:
    %3 = add i16 %0, 1
    jump b1_while
b3_end:
    ret
}
";

#[test]
fn widening_is_not_taken_back_by_the_counters_own_bound() {
    // while (c != n) c++: what the loop's test says about c comes from c's own range so far; cutting the widened
    // range back to it every round grew it by one a round (a random loop program, seed 29469, took 77 s to compile)
    let m = parse(UNTIL_NOT_EQUAL);
    let rounds = Ranges::analyze(named(&m, "_f")).rounds();
    assert!(rounds < 8 * WIDEN_AFTER, "rounds: {rounds}"); // two passes; without the fix 131,074
}

/// The checker stops a run where the analysis is wrong: here a range made too small by hand, through a
/// parameter's known range that no call gives it.
#[test]
fn the_checker_stops_a_value_outside_its_range() {
    let mut m = parse(ABS);
    let abs = m.by_name["_abs"];
    m.functions[abs].param_known.insert(ParamId(0), range(0, 9));
    let message = std::panic::catch_unwind(|| checked(&m, "_abs", &[vec![200, 0]], 10_000)).unwrap_err();
    let message = message.downcast_ref::<String>().unwrap();
    assert!(message.starts_with("range analysis is wrong: parameter a of _abs is -56, outside 0..9"), "{message}");
}
