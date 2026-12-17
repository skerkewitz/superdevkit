//! Induction variables: the multiplication by the element size leaves the loop, the results stay the same, and
//! every value stays in its inferred range (the interpreter checks, `ranges::checker`). The cases of
//! `dampf.mir.InductionTest`; the optimizer runs without inlining, as there.

mod support;

use dampfr_mir::analysis::ranges;
use dampfr_mir::interpret::Interpreter;
use dampfr_mir::mir::{MType, Module, Op};
use dampfr_mir::passes::induction;
use dampfr_mir::{dead_code, loops, optimizer};
use support::*;

/// sum += table[i * 3] for i from start upwards (8-bit counter) and downwards (16-bit counter)
const PROGRAM: &str = r#"global @_table : 120

func @_up(i8 %start) -> i16 {
b0_entry:
    jump b1
b1:
    %0 = phi i8 [b0_entry, %start], [b2, %5]
    %1 = phi i16 [b0_entry, 0], [b2, %6]
    %2 = cmp ult i8 %0, 30
    br %2, b2, b3
b2:
    %3 = zext i8 %0 to i16
    %4 = mul i16 %3, 3
    %7 = ptradd @_table, i16 %4
    %8 = load i8 %7
    %9 = zext i8 %8 to i16
    %6 = add i16 %1, %9
    %5 = add i8 %0, 1
    jump b1
b3:
    ret i16 %1
}

func @_down(i16 %start) -> i16 {
b0_entry:
    jump b1
b1:
    %0 = phi i16 [b0_entry, %start], [b2, %5]
    %1 = phi i16 [b0_entry, 0], [b2, %6]
    %2 = cmp sgt i16 %0, 0
    br %2, b2, b3
b2:
    %4 = mul i16 %0, 3
    %7 = ptradd @_table, i16 %4
    %8 = load i8 %7
    %9 = zext i8 %8 to i16
    %6 = add i16 %1, %9
    %5 = add i16 %0, -1
    jump b1
b3:
    ret i16 %1
}

func @_fill() -> void {
b0_entry:
    jump b1
b1:
    %0 = phi i16 [b0_entry, 0], [b2, %2]
    %1 = cmp ult i16 %0, 120
    br %1, b2, b3
b2:
    %3 = ptradd @_table, i16 %0
    %4 = trunc i16 %0 to i8
    store i8 %3, %4
    %2 = add i16 %0, 1
    jump b1
b3:
    ret
}
"#;

/// The optimizer without inlining, as Java's `Optimizer.run(m, true, false)`; then the verifier.
fn optimized(text: &str) -> Module {
    let mut m = parse(text);
    optimizer::run_without_inlining(&mut m);
    verify(&m);
    m
}

/// An interpreter, observed by the checker if `check`.
fn interpreter(m: &Module, steps: u64, check: bool) -> Interpreter<'_> {
    let mut i = Interpreter::new(m, steps);
    if check {
        i.observe(ranges::checker(m));
    }
    i
}

fn run(m: &Module, check: bool) -> Vec<i64> {
    let mut i = interpreter(m, 10_000_000, check);
    i.call("_fill", vec![]);
    [("_up", 0), ("_up", 17), ("_up", 29), ("_down", 39), ("_down", 5), ("_down", 0)]
        .iter().map(|&(f, a)| i.call(f, vec![a])).collect()
}

#[test]
fn the_multiplication_leaves_the_loop_and_the_results_stay() {
    let plain = parse(PROGRAM);
    let optimized = optimized(PROGRAM);
    let up = function_text(&optimized, "_up");
    let down = function_text(&optimized, "_down");
    assert!(!(up.contains("mul i16 %3") || up.lines().any(|l| l.contains("mul") && l.contains("b2"))), "{up}");
    assert!(!down.contains("mul i16 %0"), "{down}");
    assert_eq!(run(&plain, false), run(&optimized, true));
}

#[test]
fn an_only_counting_counter_gives_its_test_to_the_offset_and_goes() {
    let up = function_text(&optimized(PROGRAM), "_up");
    // i < 30 is i <= 29, now offset <= 87 (offset = i * 3), so offset < 88, and the 8-bit counter is gone
    assert!(up.contains("cmp ult i16") && up.contains(", 88"), "{up}");
    assert!(!up.contains("phi i8"), "{up}");
}

/// The phis of the head of the function's (one) loop.
fn head_phis(m: &Module, name: &str) -> usize {
    let f = m.function(name).unwrap();
    let head = loops::find(f)[0].head;
    f.blocks[head.0].instrs.iter().filter(|i| matches!(f.nodes[i.0].op, Op::Phi { .. })).count()
}

#[test]
fn two_counters_with_one_start_and_step_are_one() {
    // a counter and the offset of a pointer walked with it (x_ptr_walk); a third counter with another start stays
    let text = r#"global @_t : 100

func @_walk(i16 %s) -> i16 {
b0_entry:
    jump b1
b1:
    %0 = phi i16 [b0_entry, 0], [b2, %5]
    %1 = phi i16 [b0_entry, 0], [b2, %7]
    %2 = phi i16 [b0_entry, 0], [b2, %6]
    %10 = phi i16 [b0_entry, 1], [b2, %11]
    %3 = cmp ult i16 %0, 100
    br %3, b2, b3
b2:
    %4 = ptradd @_t, i16 %1
    %8 = load i8 %4
    %9 = zext i8 %8 to i16
    %12 = add i16 %9, %10
    %6 = add i16 %2, %12
    %5 = add i16 %0, 1
    %7 = add i16 %1, 1
    %11 = add i16 %10, 1
    jump b1
b3:
    ret i16 %2
}
"#;
    let mut m = parse(text);
    let walk = m.by_name["_walk"];
    assert!(induction::run(&mut m.functions[walk]));
    dead_code::run(&mut m.functions[walk]);
    verify(&m);
    assert_eq!(head_phis(&m, "_walk"), 3, "{}", function_text(&m, "_walk"));
    assert_eq!(Interpreter::new(&parse(text), 100_000).call("_walk", vec![0]), Interpreter::new(&m, 100_000).call("_walk", vec![0]));
}

/// The forms of L4 (docs/archive/compiler-flaws.md): i - 1 from 1 to n, (i - 1) * 2 counting down, r * 16 + c in a
/// table, a stride of 5 (strength reduction makes it x * 4 + x), a byte counter to a byte bound that may be 0, and a
/// counter something else reads.
const FORMS: &str = r#"global @_t : 256

func @_from1(i16 %n) -> i16 {
b0_entry:
    %9 = and i16 %n, 127
    jump b1
b1:
    %0 = phi i16 [b0_entry, 1], [b2, %5]
    %1 = phi i16 [b0_entry, 0], [b2, %6]
    %2 = cmp ult i16 %0, %9
    br %2, b2, b3
b2:
    %3 = add i16 %0, -1
    %7 = ptradd @_t, i16 %3
    %8 = load i8 %7
    %10 = zext i8 %8 to i16
    %6 = add i16 %1, %10
    %5 = add i16 %0, 1
    jump b1
b3:
    ret i16 %1
}

func @_down2(i16 %n) -> i16 {
b0_entry:
    %9 = and i16 %n, 63
    jump b1
b1:
    %0 = phi i16 [b0_entry, %9], [b2, %5]
    %1 = phi i16 [b0_entry, 0], [b2, %6]
    %2 = cmp ne i16 %0, 0
    br %2, b2, b3
b2:
    %5 = add i16 %0, -1
    %3 = mul i16 %5, 2
    %7 = ptradd @_t, i16 %3
    %8 = load i16 %7
    %6 = add i16 %1, %8
    jump b1
b3:
    ret i16 %1
}

func @_rows(i16 %r) -> i16 {
b0_entry:
    %9 = and i16 %r, 7
    %4 = mul i16 %9, 16
    jump b1
b1:
    %0 = phi i16 [b0_entry, 0], [b2, %5]
    %1 = phi i16 [b0_entry, 0], [b2, %6]
    %2 = cmp ult i16 %0, 16
    br %2, b2, b3
b2:
    %3 = add i16 %4, %0
    %7 = ptradd @_t, i16 %3
    %8 = load i8 %7
    %10 = zext i8 %8 to i16
    %6 = add i16 %1, %10
    %5 = add i16 %0, 1
    jump b1
b3:
    ret i16 %1
}

func @_stride5(i16 %n) -> i16 {
b0_entry:
    %9 = and i16 %n, 31
    jump b1
b1:
    %0 = phi i16 [b0_entry, %9], [b2, %5]
    %1 = phi i16 [b0_entry, 0], [b2, %6]
    %2 = cmp ne i16 %0, 0
    br %2, b2, b3
b2:
    %5 = add i16 %0, -1
    %3 = mul i16 %5, 5
    %7 = ptradd @_t, i16 %3
    %8 = load i8 %7
    %10 = zext i8 %8 to i16
    %6 = add i16 %1, %10
    jump b1
b3:
    ret i16 %1
}

func @_bytes(i8 %n) -> i16 {
b0_entry:
    jump b1
b1:
    %0 = phi i8 [b0_entry, 0], [b2, %5]
    %1 = phi i16 [b0_entry, 0], [b2, %6]
    %2 = cmp ult i8 %0, %n
    br %2, b2, b3
b2:
    %3 = zext i8 %0 to i16
    %7 = ptradd @_t, i16 %3
    %8 = load i8 %7
    %10 = zext i8 %8 to i16
    %6 = add i16 %1, %10
    %5 = add i8 %0, 1
    jump b1
b3:
    ret i16 %1
}

func @_keeps(i16 %n) -> i16 {
b0_entry:
    %9 = and i16 %n, 63
    jump b1
b1:
    %0 = phi i16 [b0_entry, 0], [b2, %5]
    %1 = phi i16 [b0_entry, 0], [b2, %6]
    %2 = cmp ult i16 %0, %9
    br %2, b2, b3
b2:
    %3 = mul i16 %0, 3
    %7 = ptradd @_t, i16 %3
    %8 = load i8 %7
    %10 = zext i8 %8 to i16
    %11 = add i16 %1, %10
    %6 = add i16 %11, %0
    %5 = add i16 %0, 1
    jump b1
b3:
    ret i16 %1
}

func @_fill() -> void {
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
}
"#;

#[test]
fn affine_values_become_variables_and_the_counter_goes() {
    let plain = parse(FORMS);
    let optimized = optimized(FORMS);
    // one variable for the index and the sum, the counter gone (rows: the index r * 16 + c)
    for f in ["_from1", "_down2", "_rows", "_stride5", "_bytes"] {
        assert_eq!(head_phis(&optimized, f), 2, "{}", function_text(&optimized, f));
    }
    assert!(!function_text(&optimized, "_bytes").contains("phi i8"));
    // read by the sum too: the counter stays beside its product
    assert_eq!(head_phis(&optimized, "_keeps"), 3, "{}", function_text(&optimized, "_keeps"));
    for f in ["_from1", "_down2", "_rows", "_stride5", "_bytes", "_keeps"] {
        for a in [0, 1, 2, 5, 13, 31, 63, 64, 127, 128, 255] {
            let mut want = interpreter(&plain, 10_000_000, false);
            let mut got = interpreter(&optimized, 10_000_000, true);
            want.call("_fill", vec![]);
            got.call("_fill", vec![]);
            assert_eq!(want.call(f, vec![a]), got.call(f, vec![a]), "{f}({a})\n{}", function_text(&optimized, f));
        }
    }
}

#[test]
fn a_counter_read_only_by_its_test_gives_it_to_a_sibling_counter() {
    // copy_while_n: n counts down from 100 to 0, the pointers' offset up by 1 (o = 100 - n); fill_ptr_walk: i < 64
    // beside an offset stepped by 2 (o = 2 * i)
    let text = r#"global @_t : 128

func @_down() -> void {
b0_entry:
    jump b1
b1:
    %0 = phi i16 [b0_entry, 100], [b2, %5]
    %1 = phi i16 [b0_entry, 0], [b2, %6]
    %3 = cmp ne i16 %0, 0
    br %3, b2, b3
b2:
    %4 = ptradd @_t, i16 %1
    store i8 %4, 7
    %5 = add i16 %0, -1
    %6 = add i16 %1, 1
    jump b1
b3:
    ret
}

func @_words() -> void {
b0_entry:
    jump b1
b1:
    %0 = phi i16 [b0_entry, 0], [b2, %5]
    %1 = phi i16 [b0_entry, 0], [b2, %6]
    %3 = cmp ult i16 %0, 64
    br %3, b2, b3
b2:
    %4 = ptradd @_t, i16 %1
    store i16 %4, 7
    %5 = add i16 %0, 1
    %6 = add i16 %1, 2
    jump b1
b3:
    ret
}
"#;
    let plain = parse(text);
    let m = optimized(text);
    for f in ["_down", "_words"] {
        assert_eq!(head_phis(&m, f), 1, "{}", function_text(&m, f));
        let mut want = interpreter(&plain, 100_000, false);
        let mut got = interpreter(&m, 100_000, true);
        want.call(f, vec![]);
        got.call(f, vec![]);
        for a in 0..128 {
            assert_eq!(want.load(want.address_of("_t") + a, 1), got.load(got.address_of("_t") + a, 1), "{f} t[{a}]");
        }
    }
}

#[test]
fn beside_a_counter_that_stays_a_word_index_is_shifted_where_it_is_read() {
    // the counter is also added to the sum, so it stays: i * 2 gets no variable of its own (one shift where it is
    // read costs less than a second variable, K2); i * 3 does
    let text = r#"global @_w : 240

func @_words() -> i16 {
b0_entry:
    jump b1
b1:
    %0 = phi i16 [b0_entry, 0], [b2, %5]
    %1 = phi i16 [b0_entry, 0], [b2, %6]
    %2 = cmp ult i16 %0, 40
    br %2, b2, b3
b2:
    %3 = mul i16 %0, FACTOR
    %7 = ptradd @_w, i16 %3
    %8 = load i16 %7
    %9 = add i16 %8, %0
    %6 = add i16 %1, %9
    %5 = add i16 %0, 1
    jump b1
b3:
    ret i16 %1
}
"#;
    for factor in [2, 3] {
        let program = text.replace("FACTOR", &factor.to_string());
        let plain = parse(&program);
        let optimized = optimized(&program);
        let words = function_text(&optimized, "_words");
        assert_eq!(words.lines().filter(|l| l.contains("= phi")).count(), if factor == 2 { 2 } else { 3 }, "{words}");
        assert_eq!(Interpreter::new(&plain, 1_000_000).call("_words", vec![]),
            Interpreter::new(&optimized, 1_000_000).call("_words", vec![]));
    }
}

/// A byte counter that steps before its index is made, `i += C; s = s * 3 + (uint16_t)i * F`, tested at the head
/// (`while (i PRED B)`) or after the round (`do`).
fn step_first(after: bool, factor: i32, step: i32, pred: &str, bound: i32) -> String {
    let test = format!("%2 = cmp {pred} i8 {}, {}\n    br %2, {}, b3", if after { "%3" } else { "%0" }, bound as u8 as i8,
        if after { "b1" } else { "b2" });
    let latch = if after { "b1" } else { "b2" };
    let head = if after { String::new() } else { format!("    {test}\nb2:\n") };
    let tail = if after { test.clone() } else { "jump b1".to_string() };
    let result = if after { "%7" } else { "%1" };
    format!("func @_f(i8 %n) -> i16 {{
b0_entry:
    jump b1
b1:
    %0 = phi i8 [b0_entry, %n], [{latch}, %3]
    %1 = phi i16 [b0_entry, 0], [{latch}, %7]
{head}    %3 = add i8 %0, {step}
    %4 = zext i8 %3 to i16
    %5 = mul i16 %4, {factor}
    %6 = mul i16 %1, 3
    %7 = add i16 %6, %5
    {tail}
b3:
    ret i16 {result}
}}
")
}

fn holds(pred: &str, i: i32, bound: i32) -> bool {
    let signed = pred.starts_with('s');
    let (x, y) = if signed { (i32::from(i as u8 as i8), i32::from(bound as u8 as i8)) } else { (i, bound) };
    match &pred[pred.len() - 2..] {
        "ne" => x != y,
        "eq" => x == y,
        "lt" => x < y,
        "le" => x <= y,
        "gt" => x > y,
        _ => x >= y,
    }
}

/// What [`step_first`] returns, or `None` if it does not end (a byte has 256 values).
fn step_first_result(after: bool, factor: i32, step: i32, pred: &str, bound: i32, start: i32) -> Option<i64> {
    let mut i = start;
    let mut s: i64 = 0;
    for rounds in 0..=256 {
        if (!after || rounds > 0) && !holds(pred, i, bound) {
            return Some(s);
        }
        i = (i + step) & 0xFF;
        s = (s * 3 + i64::from(i) * i64::from(factor)) & 0xFFFF;
    }
    None
}

/// The moved test and the index's start are right wherever the loop ends: with no round, where the step misses the
/// bound or wraps on purpose, and with element sizes for which 255 times the size passes 32,767 and 65,535. (Before,
/// the index at the bound and at the start was computed in the counter's byte: 0 - 1 was 255.)
#[test]
fn a_counter_that_steps_before_its_index_keeps_every_round() {
    // the 22 modules on threads of their own: one after the other they take 20 s in the debug build
    let moved: usize = std::thread::scope(|scope| {
        let runs: Vec<_> = [1, 2, 3, 128, 129, 130, 200, 256, 257, 258, 300].into_iter()
            .flat_map(|factor| [false, true].map(|after| scope.spawn(move || step_first_loops(after, factor))))
            .collect();
        runs.into_iter().map(|r| r.join().unwrap()).sum()
    });
    assert!(moved > 500, "the test moves to the index in only {moved} loops");
}

/// Checks the loops of one form and element size, all in one module; returns in how many the counter went.
fn step_first_loops(after: bool, factor: i32) -> usize {
    let mut cases = Vec::new();
    let mut text = String::new();
    for step in [-1, 1, -2, 3, -7] {
        for pred in ["ne", "eq", "ult", "ule", "ugt", "uge", "slt", "sle", "sgt", "sge"] {
            for bound in [0, 1, 2, 5, 127, 128, 250, 254, 255] {
                text.push_str(&step_first(after, factor, step, pred, bound).replace("@_f", &format!("@_f{}", cases.len())));
                text.push('\n');
                cases.push((step, pred, bound));
            }
        }
    }
    let mut m = parse(&text);
    let mut moved = 0;
    for f in &mut m.functions {
        // the pass alone: the whole optimizer takes minutes for all of them
        for _ in 0..4 {
            if !induction::run(f) {
                break;
            }
            dead_code::run(f);
        }
    }
    // the counter went where no byte phi is left
    moved += m.functions.iter().filter(|f| !f.blocks.iter().flat_map(|b| &b.instrs)
        .any(|i| matches!(f.nodes[i.0].op, Op::Phi { .. }) && f.nodes[i.0].ty == MType::I8)).count();
    let mut interpreter = interpreter(&m, 100_000_000, true);
    for (k, &(step, pred, bound)) in cases.iter().enumerate() {
        let name = m.functions[k].name.clone();
        for start in [0, 1, 2, 3, 6, 12, 126, 127, 128, 129, 253, 254, 255] {
            if let Some(want) = step_first_result(after, factor, step, pred, bound, start) {
                assert_eq!(interpreter.call(&name, vec![i64::from(start)]), want, "{step} {pred} {bound}, n = {start}\n{}became\n{}",
                    step_first(after, factor, step, pred, bound), function_text(&m, &name));
            }
        }
    }
    moved
}

#[test]
fn the_test_moves_to_an_index_below_zero_but_not_where_the_offset_leaves_sixteen_bits() {
    // while (i != 0) { i--; ... w[i] }: the index runs from i * 2 - 2 down to -2
    for factor in [1, 2, 3, 128] {
        let m = optimized(&step_first(false, factor, -1, "ne", 0));
        assert!(!print(&m).contains("phi i8"), "{}", print(&m));
    }
    // 254 * 300 is more than 16 bits: the counter keeps its test; 254 * 200 - 200 has no reading, signed or not,
    // that holds -200 and 50,800
    for factor in [200, 300] {
        let m = optimized(&step_first(false, factor, -1, "ne", 0));
        assert!(print(&m).contains("phi i8"), "{}", print(&m));
    }
}
