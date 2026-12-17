//! The loop analysis every loop pass is to use (CountedLoops): the forms of the spelling families and the loops it
//! must refuse. The fixed cases of `dampf.mir.CountedLoopsTest`; its random loops, whose claims the interpreter
//! checks, come with the port of `java.util.Random` (batch 5 of docs/test-migration.md).

mod support;

use dampfr_mir::analysis::counted_loops::{Constants, CountedLoops, FnOracle, Loop, Oracle, UNKNOWN};
use dampfr_mir::analysis::ranges::{Range, Ranges};
use dampfr_mir::mir::{BlockId, Function, Pred, Value};
use support::*;

/// The module's first function, and its one loop.
fn only(text: &str) -> (Function, Loop) {
    let m = parse(text);
    verify(&m);
    let f = m.functions[0].clone();
    let mut loops = CountedLoops::find(&f);
    assert_eq!(loops.len(), 1);
    (f.clone(), loops.remove(0))
}

/// What the range analysis knows, as an oracle for the loop analysis.
fn ranges(f: &Function) -> impl Oracle + '_ {
    let r = Ranges::analyze(f);
    FnOracle(move |v: &Value, b: BlockId, unsigned: bool| if unsigned { r.at_unsigned(f, v, b) } else { r.at(f, v, b) })
}

/// for (i = START; i PRED BOUND; i += STEP): the test in the head, on the φ.
fn for_loop(ty: &str, start: i64, pred: &str, bound: &str, step: i64) -> String {
    format!("\
func @_f(i16 %n) -> i16 {{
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
    ret i16 0
}}
")
}

fn r(lo: i64, hi: i64) -> Option<Range> {
    Some(Range::new(lo, hi))
}

/// Checks the first counter's interval, signed and unsigned (`Any`: not checked, Java's `ANY`).
fn interval(f: &Function, l: &Loop, o: &impl Oracle, signed: Expect, unsigned: Expect) {
    let i = l.interval(0, o, f);
    if let Expect::Is(s) = signed {
        assert_eq!(i.signed, s);
    }
    if let Expect::Is(u) = unsigned {
        assert_eq!(i.unsigned, u);
    }
}

/// What an interval should be: anything, or this.
enum Expect {
    Any,
    Is(Option<Range>),
}
use Expect::{Any, Is};

#[test]
fn up_to_a_constant() {
    // a_u16_lt100, b_u8_lt100 (u8 below 128 and above: the bound cliffs)
    for t in ["i16", "i8"] {
        let (f, l) = only(&for_loop(t, 0, "ult", "100", 1));
        assert_eq!(l.counters.len(), 1);
        assert_eq!(l.exits.len(), 1);
        let e = &l.exits[0];
        assert!(!e.stepped);
        assert_eq!(e.stay, Pred::Ult);
        assert_eq!(l.exact_runs(&f), 101);
        assert_eq!(l.runs(&Constants, &f), 101);
        interval(&f, &l, &Constants, Is(r(0, 100)), Is(r(0, 100)));
    }
    let (f, l) = only(&for_loop("i8", 0, "ult", "200", 1));
    assert_eq!(l.exact_runs(&f), 201);
    interval(&f, &l, &Constants, Is(None), Is(r(0, 200)));
    // c_i16_lt100: signed
    let (f, l) = only(&for_loop("i16", 0, "slt", "100", 1));
    interval(&f, &l, &Constants, Is(r(0, 100)), Is(r(0, 100)));
    // a step that does not divide the distance: 0, 3, ..., 99, 102
    let (f, l) = only(&for_loop("i16", 0, "ult", "100", 3));
    assert_eq!(l.exact_runs(&f), 35);
    interval(&f, &l, &Constants, Is(r(0, 102)), Is(r(0, 102)));
}

#[test]
fn not_equal_to_the_bound() {
    // d_u8_ne100, n_u16_ne100
    for t in ["i8", "i16"] {
        let (f, l) = only(&for_loop(t, 0, "ne", "100", 1));
        assert_eq!(l.exits[0].stay, Pred::Ne);
        assert_eq!(l.exact_runs(&f), 101);
        interval(&f, &l, &Constants, Is(r(0, 100)), Is(r(0, 100)));
    }
    // g_u16_down, h_u8_down, *_down of the bound families: i > 0 is i != 0
    for t in ["i8", "i16"] {
        let (f, l) = only(&for_loop(t, 100, "ne", "0", -1));
        assert_eq!(l.exact_runs(&f), 101);
        interval(&f, &l, &Constants, Is(r(0, 100)), Is(r(0, 100)));
    }
    // an even step that meets the bound, and one that does not
    let (f, l) = only(&for_loop("i16", 0, "ne", "100", 4));
    assert_eq!(l.exact_runs(&f), 26);
    let (f, l) = only(&for_loop("i16", 0, "ne", "101", 4));
    assert_eq!(l.exact_runs(&f), -1);
    assert_eq!(l.runs(&Constants, &f), UNKNOWN);
    // from above the bound, a step of 1 goes round the type once: 250, ..., 255, 0, ..., 100
    let (f, l) = only(&for_loop("i8", 250, "ne", "100", 1));
    assert_eq!(l.runs(&Constants, &f), 107);
    interval(&f, &l, &Constants, Any, Any);
    // an odd step meets every value: finite, but it wraps
    let (f, l) = only(&for_loop("i8", 0, "ne", "100", 3));
    assert_eq!(l.runs(&Constants, &f), 256);
    assert_eq!(l.exact_runs(&f), -1);
    interval(&f, &l, &Constants, Any, Any);
}

#[test]
fn down_to_a_constant() {
    // i16_down: for (i = 99; i >= 0; i--) is signed, sge 0
    let (f, l) = only(&for_loop("i16", 99, "sge", "0", -1));
    assert_eq!(l.exact_runs(&f), 101);
    interval(&f, &l, &Constants, Is(r(-1, 99)), Any);
    // unsigned down to 1: uge 1 is ne 0 in the canonical form, but a pass may write it
    let (f, l) = only(&for_loop("i16", 100, "uge", "5", -2));
    assert_eq!(l.exact_runs(&f), 49); // 100, 98, ..., 6, 4
    interval(&f, &l, &Constants, Is(r(4, 100)), Is(r(4, 100)));
}

#[test]
fn a_do_loop_compares_the_stepped_value() {
    // i_u16_dowhile, fill_do
    let (f, l) = only("\
func @_f() -> i16 {
b0_entry:
    jump b1_do
b1_do:
    %0 = phi i16 [b0_entry, 0], [b1_do, %1]
    %1 = add i16 %0, 1
    %2 = cmp ult i16 %1, 100
    br %2, b1_do, b2_end
b2_end:
    ret i16 0
}
");
    assert!(l.exits[0].stepped);
    assert_eq!(l.exact_runs(&f), 100);
    interval(&f, &l, &Constants, Is(r(0, 99)), Is(r(0, 99)));
}

#[test]
fn a_zero_extended_counter_and_a_bound_from_outside() {
    // k_u8_var_bound after C7 (the bound loaded once), pairs: the inner loop from i + 1 to n
    let (f, l) = only("\
func @_f(i16 %n) -> i16 {
b0_entry:
    %9 = and i16 %n, 63
    jump b1_for
b1_for:
    %0 = phi i8 [b0_entry, 0], [b2_body, %2]
    %3 = zext i8 %0 to i16
    %1 = cmp ult i16 %3, %9
    br %1, b2_body, b3_end
b2_body:
    %2 = add i8 %0, 1
    jump b1_for
b3_end:
    ret i16 0
}
");
    let e = &l.exits[0];
    assert!(e.widened);
    assert_eq!(e.bound, f.nodes[e.cmp.0].ops[1]);
    assert_eq!(l.exact_runs(&f), -1);
    let o = ranges(&f);
    assert_eq!(l.runs(&o, &f), 64);
    interval(&f, &l, &o, Any, Is(r(0, 63)));
    // without the bound's range: any i16, which the byte cannot reach without wrapping
    assert_eq!(l.runs(&Constants, &f), UNKNOWN);
}

#[test]
fn a_test_further_down_counts_and_other_counters_follow_the_runs() {
    // search: for (i = 0; i < 100; i++) { if (t[i] == x) return i; } has two ways out; and j steps by 4 beside i
    let (f, l) = only("\
global @_t : 100

func @_f(i8 %x) -> i16 {
b0_entry:
    jump b1_for
b1_for:
    %0 = phi i16 [b0_entry, 0], [b3_next, %5]
    %1 = phi i16 [b0_entry, 8], [b3_next, %6]
    %2 = cmp ult i16 %0, 100
    br %2, b2_body, b4_end
b2_body:
    %3 = ptradd @_t, i16 %0
    %4 = load i8 %3
    %7 = cmp eq i8 %4, %x
    br %7, b5_found, b3_next
b3_next:
    %5 = add i16 %0, 1
    %6 = add i16 %1, 4
    jump b1_for
b4_end:
    ret i16 -1
b5_found:
    ret i16 %1
}
");
    assert_eq!(l.counters.len(), 2);
    assert_eq!(l.exits.len(), 1); // the second test compares no counter
    assert_eq!(l.exit_edges.len(), 2);
    assert_eq!(l.exact_runs(&f), -1); // two ways out
    assert_eq!(l.runs(&Constants, &f), 101);
    assert_eq!(l.interval(1, &Constants, &f).signed, r(8, 408));
}

/// for (i = o; i PRED o + 16; i++) with o = n & MASK: a row of a table from its offset.
fn row(pred: &str, mask: &str) -> String {
    format!("\
func @_f(i16 %n) -> i16 {{
b0_entry:
    %o = and i16 %n, {mask}
    %e = add i16 %o, 16
    jump b1_for
b1_for:
    %0 = phi i16 [b0_entry, %o], [b2_body, %2]
    %1 = cmp {pred} i16 %0, %e
    br %1, b2_body, b3_end
b2_body:
    %2 = add i16 %0, 1
    jump b1_for
b3_end:
    ret i16 0
}}
")
}

/// The head runs of the one loop of `text`, by what the range analysis knows.
fn runs_by_ranges(text: &str) -> i64 {
    let (f, l) = only(text);
    l.runs(&ranges(&f), &f)
}

#[test]
fn a_bound_that_is_the_start_plus_a_constant() {
    // the table-2d rows: 16 rounds whatever the row's offset, so the head runs 17 times
    assert_eq!(runs_by_ranges(&row("ult", "127")), 17);
    assert_eq!(runs_by_ranges(&row("slt", "127")), 17);
    assert_eq!(runs_by_ranges(&row("ne", "-1")), 17, "!= with a step of one reaches o + 16 in any case");
    // o may lie so high that o + 16 wraps: then the distance says nothing (the counter's range does)
    let wraps = runs_by_ranges(&row("ult", "-1"));
    assert!(wraps > 17, "o + 16 may wrap: {wraps}");
}

#[test]
fn loops_it_must_refuse() {
    // a counter stepped twice
    let (_, l) = only("\
func @_f() -> i16 {
b0_entry:
    jump b1_for
b1_for:
    %0 = phi i16 [b0_entry, 0], [b2_body, %3]
    %1 = cmp ult i16 %0, 100
    br %1, b2_body, b3_end
b2_body:
    %2 = add i16 %0, 1
    %3 = add i16 %2, 1
    jump b1_for
b3_end:
    ret i16 %0
}
");
    assert!(l.counters.is_empty());
    assert!(l.exits.is_empty());
    // a step in a branch
    let (_, l) = only("\
func @_f(i16 %x) -> i16 {
b0_entry:
    jump b1_for
b1_for:
    %0 = phi i16 [b0_entry, 0], [b4_join, %3]
    %1 = cmp ult i16 %0, 100
    br %1, b2_body, b5_end
b2_body:
    %6 = cmp ne i16 %x, 0
    br %6, b3_step, b4_join
b3_step:
    %2 = add i16 %0, 1
    jump b4_join
b4_join:
    %3 = phi i16 [b2_body, %0], [b3_step, %2]
    jump b1_for
b5_end:
    ret i16 0
}
");
    assert!(l.counters.is_empty());
    // a bound read anew every round, and written
    let (f, l) = only("\
global @_n : 2

func @_f() -> i16 {
b0_entry:
    jump b1_for
b1_for:
    %0 = phi i16 [b0_entry, 0], [b2_body, %2]
    %3 = load i16 @_n
    %1 = cmp ult i16 %0, %3
    br %1, b2_body, b3_end
b2_body:
    store i16 @_n, %0
    %2 = add i16 %0, 1
    jump b1_for
b3_end:
    ret i16 0
}
");
    // a bound written in the loop: what the test says holds still, as the bound lies in its range (here any i16)
    // every round, but it is no invariant
    assert_eq!(l.exits.len(), 1);
    assert!(!l.exit_invariant(&l.exits[0], &f));
    assert_eq!(l.runs(&ranges(&f), &f), 65536);
    // counters that wrap: every byte is at most 255; 254 + 2 wraps to 0; counting away
    for (t, pred, bound, step) in [("i8", "ule", "255", 1), ("i8", "ult", "255", 2), ("i16", "ult", "100", -1),
        ("i16", "uge", "0", -1), ("i16", "eq", "7", 1)] {
        let (f, l) = only(&for_loop(t, 0, pred, bound, step));
        assert_eq!(l.exits.len(), 1, "{t} {pred} {bound} {step}");
        assert_eq!(l.runs(&Constants, &f), UNKNOWN, "{t} {pred} {bound} {step}");
        assert_eq!(l.exact_runs(&f), -1);
    }
    // a test that does not end every round (it is not passed on the way back through b3)
    let (_, l) = only("\
func @_f(i16 %x) -> i16 {
b0_entry:
    jump b1_head
b1_head:
    %0 = phi i16 [b0_entry, 0], [b2_a, %2], [b3_b, %2]
    %2 = add i16 %0, 1
    %4 = cmp ne i16 %x, 0
    br %4, b2_a, b3_b
b2_a:
    %1 = cmp ult i16 %0, 100
    br %1, b1_head, b5_end
b3_b:
    jump b1_head
b5_end:
    ret i16 0
}
");
    assert_eq!(l.counters.len(), 1);
    assert!(l.exits.is_empty());
}
