//! The loop analysis every loop pass is to use (CountedLoops): the forms of the spelling families and the loops it
//! must refuse; and 2,000 random loops whose claims the interpreter checks. The cases of `dampf.mir.CountedLoopsTest`,
//! the random loops from the same seed, so they are Java's loops.

mod support;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use dampfr_frontend::java_random::JavaRandom;
use dampfr_mir::analysis::counted_loops::{Constants, CountedLoops, FnOracle, Interval, Loop, Oracle, UNKNOWN};
use dampfr_mir::analysis::ranges::{Range, Ranges};
use dampfr_mir::interpret::{Interpreter, Observer};
use dampfr_mir::mir::{BlockId, Function, InstrId, Op, Pred, Value};
use dampfr_mir::printer::instr_text_bare;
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

// ------------------------------------------------------------------ random loops

/// Random counting loops, in three shapes (test in the head on the phi, in the head on the stepped value, in the
/// latch on the stepped value), with any predicate, either side staying, the counter on either side, possibly
/// zero-extended, from constant or ranged starts to constant or ranged bounds, or to a bound that changes every
/// round. The interpreter runs each for several arguments: the head runs at most as often as claimed (exactly when
/// exact_runs says), and every counter's value in the head lies in its intervals.
#[test]
fn random_loops_keep_their_claims() {
    let mut rnd = JavaRandom::new(20_261_120);
    let preds = ["eq", "ne", "ult", "ule", "ugt", "uge", "slt", "sle", "sgt", "sge"];
    let steps = [1, 1, 1, -1, -1, 2, -2, 3, -3, 4, 5, -7, 127, -128];
    // (the loops are drawn one after another, as in Java, and checked on threads of their own)
    let texts: Vec<String> = (0..2000).map(|_| {
        let t = if rnd.next_int_below(3) == 0 { "i16" } else { "i8" };
        let widened = rnd.next_int_below(3) == 0;
        let bt = if widened { if t == "i8" { "i16" } else { "i32" } } else { t };
        let shape = rnd.next_int_below(3);
        let pred = preds[rnd.next_int_below(preds.len() as i32) as usize];
        let stays_if_true = rnd.next_boolean();
        let counter_left = rnd.next_int_below(4) != 0;
        let step = steps[rnd.next_int_below(steps.len() as i32) as usize];
        let bits = if t == "i8" { 8 } else { 16 };
        let start = if rnd.next_int_below(3) == 0 { "%s0".to_string() } else { small(&mut rnd, bits).to_string() };
        let kind = rnd.next_int_below(4); // a constant, a parameter, or a bound that changes every round
        let bound = match kind {
            0 => "%n0".to_string(),
            1 => "%n1".to_string(),
            _ => small(&mut rnd, if widened { bits + 1 } else { bits }).to_string(),
        };
        let (start_mask, bound_mask) = (rnd.next_int_below(4), rnd.next_int_below(4));
        random_loop(t, bt, widened, shape, pred, stays_if_true, counter_left, step, &start, &bound,
            start_mask as usize, bound_mask as usize)
    }).collect();
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    let counts: Vec<(i32, i32)> = std::thread::scope(|s| {
        let runs: Vec<_> = texts.chunks(texts.len().div_ceil(threads))
            .map(|part| s.spawn(move || part.iter().map(|text| check_random_loop(text)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))))
            .collect();
        runs.into_iter().map(|r| r.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    let (checked, bounded) = counts.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    assert!(checked > 5_000, "checked {checked}");
    assert!(bounded > 500, "bounded {bounded}");
}

/// Checks one random loop: (the runs the interpreter checked, 1 if the analysis bounds the loop).
fn check_random_loop(text: &str) -> (i32, i32) {
    let (mut checked, mut bounded) = (0, 0);
    let m = parse(text);
    verify(&m);
    let f = m.function("_f").unwrap();
    let loops = CountedLoops::find(f);
    assert_eq!(loops.len(), 1, "{text}");
    let l = &loops[0];
    let o = ranges(f);
    let runs = l.head_runs(&o, f);
    let exact = l.exact_runs(f);
    let intervals: HashMap<InstrId, Interval> =
        l.counters.iter().enumerate().map(|(k, c)| (c.phi, l.interval(k, &o, f))).collect();
    if runs != UNKNOWN {
        bounded = 1;
    }
    for (a, b) in [(0, 0), (1, 7), (5, 300), (255, 65535), (200, 1), (77, 129)] {
        let head_runs = Rc::new(Cell::new(0));
        let wrong = Rc::new(RefCell::new(Vec::new()));
        let mut interpreter = Interpreter::new(&m, 150_000);
        interpreter.observe(Head { f, head: l.head(), intervals: &intervals, runs: head_runs.clone(), wrong: wrong.clone() });
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| interpreter.call("_f", vec![a, b]))).is_err() {
            // endless (or too long): only wrong if the claim says it is short
            assert!(runs >= 15_000, "claimed at most {runs} head runs, but it did not end, args {a}, {b}\n{text}");
            continue;
        }
        checked += 1;
        if let Some(w) = wrong.borrow().first() {
            panic!("{w}, args {a}, {b}\n{text}");
        }
        assert!(head_runs.get() <= runs, "claimed at most {runs} head runs, ran {}, args {a}, {b}\n{text}", head_runs.get());
        if exact >= 0 {
            assert_eq!(head_runs.get(), exact, "exact runs, args {a}, {b}\n{text}");
        }
    }
    (checked, bounded)
}

/// Counts the runs of the loop's head (its first phi) and keeps every counter's value outside its intervals.
struct Head<'a> {
    f: &'a Function,
    head: BlockId,
    intervals: &'a HashMap<InstrId, Interval>,
    runs: Rc<Cell<i64>>,
    wrong: Rc<RefCell<Vec<String>>>,
}

impl Observer for Head<'_> {
    fn value(&mut self, _f: usize, id: InstrId, v: i64) {
        let p = &self.f.nodes[id.0];
        if p.block != Some(self.head) || !matches!(p.op, Op::Phi { .. }) {
            return;
        }
        if self.f.blocks[self.head.0].instrs.first() == Some(&id) {
            self.runs.set(self.runs.get() + 1);
        }
        if let Some(iv) = self.intervals.get(&id) {
            let sv = p.ty.signed(v);
            let uv = v & ((1i64 << p.ty.bits()) - 1);
            if iv.signed.is_some_and(|r| !r.contains(sv)) || iv.unsigned.is_some_and(|r| !r.contains(uv)) {
                self.wrong.borrow_mut().push(format!("{} = {sv} outside {iv:?}", instr_text_bare(self.f, id)));
            }
        }
    }
}

/// A number that is often near the ends of the type or near 0.
fn small(rnd: &mut JavaRandom, bits: u32) -> i64 {
    let m = 1i64 << bits;
    (match rnd.next_int_below(5) {
        0 => i64::from(rnd.next_int_below(8)),
        1 => m - 1 - i64::from(rnd.next_int_below(8)),
        2 => (m >> 1) - 4 + i64::from(rnd.next_int_below(8)),
        _ => rnd.next_long_below(m.min(400)),
    }) & (m - 1)
}

#[allow(clippy::too_many_arguments)] // Java's randomLoop, argument for argument
fn random_loop(t: &str, bt: &str, widened: bool, shape: i32, pred: &str, stays_if_true: bool, counter_left: bool,
               step: i64, start: &str, bound: &str, start_mask: usize, bound_mask: usize) -> String {
    let masks = [1, 15, 127, 255];
    let mut sb = String::new();
    sb += &format!("func @_f({t} %s, {bt} %n) -> i16 {{\n");
    sb += "b0_entry:\n";
    sb += &format!("    %s0 = and {t} %s, {}\n", masks[start_mask]);
    sb += &format!("    %n0 = and {bt} %n, {}\n", masks[bound_mask]);
    sb += "    jump b1_head\n";
    let latch = if shape == 2 { "b1_head" } else { "b2_body" };
    sb += "b1_head:\n";
    sb += &format!("    %0 = phi {t} [b0_entry, {start}], [{latch}, %2]\n");
    sb += &format!("    %9 = phi i32 [b0_entry, 0], [{latch}, %10]\n");
    // a bound that changes every round: the round's number, masked
    sb += &if bt == "i32" { "    %t = add i32 %9, 0\n".to_string() } else { format!("    %t = trunc i32 %9 to {bt}\n") };
    sb += &format!("    %n1 = and {bt} %t, {}\n", masks[bound_mask]);
    if shape != 0 {
        sb += &format!("    %2 = add {t} %0, {step}\n");
        sb += "    %10 = add i32 %9, 1\n";
    }
    let mut q = if shape == 0 { "%0" } else { "%2" };
    if widened {
        sb += &format!("    %3 = zext {t} {q} to {bt}\n");
        q = "%3";
    }
    let (a, b) = if counter_left { (q, bound) } else { (bound, q) };
    sb += &format!("    %1 = cmp {pred} {bt} {a}, {b}\n");
    let stay = if shape == 2 { "b1_head" } else { "b2_body" };
    let (yes, no) = if stays_if_true { (stay, "b3_end") } else { ("b3_end", stay) };
    sb += &format!("    br %1, {yes}, {no}\n");
    if shape != 2 {
        sb += "b2_body:\n";
        if shape == 0 {
            sb += &format!("    %2 = add {t} %0, {step}\n");
            sb += "    %10 = add i32 %9, 1\n";
        }
        sb += "    jump b1_head\n";
    }
    sb += "b3_end:\n    ret i16 0\n}\n";
    sb
}

#[test]
fn the_random_loops_are_well_formed() {
    verify(&parse(&random_loop("i8", "i16", true, 2, "ult", true, false, -1, "%s0", "%n0", 1, 2)));
}
