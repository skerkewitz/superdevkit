//! Small functions, and large ones called in every round of a loop, are inlined, and the program gives the
//! same result (`passes::inline`). The cases are those of `dampf.mir.InlineTest`.

mod support;

use dampfr_mir::interpret::Interpreter;
use dampfr_mir::mir::{Module, Op};
use dampfr_mir::optimizer;
use dampfr_mir::pass_limit::PassLimit;
use dampfr_mir::passes::inline;
use dampfr_mir::range::Range;
use support::*;

const PROGRAM: &str = "\
global @_bubbles : 32

func @_floating(ptr %b) -> i8 {
b0_entry:
    %0 = load i8 %b
    %1 = cmp eq i8 %0, 2
    br %1, b1, b2
b1:
    jump b3
b2:
    %2 = cmp eq i8 %0, 3
    %3 = zext i1 %2 to i8
    jump b3
b3:
    %4 = phi i8 [b1, 1], [b2, %3]
    ret i8 %4
}

func @_count() -> i16 {
b0_entry:
    jump b1
b1:
    %0 = phi i16 [b0_entry, 0], [b4, %7]
    %1 = phi i16 [b0_entry, 0], [b4, %8]
    %2 = cmp ult i16 %0, 8
    br %2, b2, b3
b2:
    %3 = shl i16 %0, 2
    %4 = ptradd @_bubbles, i16 %3
    %5 = call i8 @_floating(ptr %4)
    %6 = cmp ne i8 %5, 0
    br %6, b5, b4
b5:
    %9 = add i16 %1, 1
    jump b4
b4:
    %8 = phi i16 [b2, %1], [b5, %9]
    %7 = add i16 %0, 1
    jump b1
b3:
    ret i16 %1
}
";

const SETTER: &str = "
func @_set(ptr %p, i8 %v) -> void {
b0_entry:
    store i8 %p, %v
    ret
}
";

fn run(m: &Module) -> i64 {
    let mut interpreter = Interpreter::new(m, 1_000_000);
    let base = interpreter.address_of("_bubbles");
    for (k, state) in [2, 0, 3, 1, 2, 3, 3, 0].into_iter().enumerate() {
        interpreter.call("_set", vec![base + 4 * k as i64, state]);
    }
    interpreter.call("_count", vec![])
}

#[test]
fn a_small_function_is_inlined_and_the_result_stays_the_same() {
    let plain = parse(&format!("{PROGRAM}{SETTER}"));
    let mut inlined = parse(&format!("{PROGRAM}{SETTER}"));
    optimizer::run_verified(&mut inlined, true, &dampfr_mir::pass_limit::PassLimit::none());
    verify(&inlined);
    let count = function_text(&inlined, "_count");
    assert!(!count.contains("call"), "{count}");
    assert_eq!(5, run(&plain));
    assert_eq!(5, run(&inlined));
}

#[test]
fn an_inlined_phi_keeps_the_range_a_pass_knew_of_it() {
    // what Induction leaves: the offset 2 * i stepped by 2, with the range it knows
    let mut m = parse("\
global @_w : 128

func @_fill() -> void {
b0_entry:
    jump b1
b1:
    %0 = phi i16 [b0_entry, 0], [b2, %3]
    %1 = cmp ult i16 %0, 128
    br %1, b2, b3
b2:
    %2 = ptradd @_w, i16 %0
    store i16 %2, 3073
    %3 = add i16 %0, 2
    jump b1
b3:
    ret
}

func @_main() -> void {
b0_entry:
    call void @_fill()
    ret
}
");
    let fill = function(&mut m, "_fill");
    let offset = fill.blocks[1].instrs[0];
    fill.phi_known.insert(offset, Range::new(0, 128));
    assert!(inline::run(&mut m, |_, _| {}, &PassLimit::none()));
    verify(&m);
    let main = function(&mut m, "_main");
    let copies: Vec<_> = main.blocks.iter().flat_map(|b| &b.instrs)
        .filter(|i| matches!(main.nodes[i.0].op, Op::Phi { .. })).copied().collect();
    assert_eq!(1, copies.len(), "{}", function_text(&m, "_main"));
    assert_eq!(Some(&Range::new(0, 128)), function(&mut m, "_main").phi_known.get(&copies[0]));
}

/// A function of about 200 instructions (above the limit for one call site): a chain of additions, with a loop
/// if asked.
fn large(name: &str, with_loop: bool) -> String {
    let mut s = format!("func @{name}(i16 %x) -> i16 {{\nb0_entry:\n");
    let mut last = "%x".to_string();
    if with_loop {
        s.push_str("    jump b1\nb1:\n    %l0 = phi i16 [b0_entry, %x], [b2, %l1]\n    %l2 = cmp ult i16 %l0, 9\n\
                    \x20   br %l2, b2, b3\nb2:\n    %l1 = add i16 %l0, 1\n    jump b1\nb3:\n");
        last = "%l0".to_string();
    }
    for k in 0..200 {
        let op = if k % 2 == 0 { "add" } else { "xor" };
        s.push_str(&format!("    %a{k} = {op} i16 {last}, {}\n", k + 3));
        last = format!("%a{k}");
    }
    s.push_str(&format!("    ret i16 {last}\n}}\n"));
    s
}

/// A caller: one call of `callee` in a loop of 4 rounds, or before it.
fn caller(name: &str, callee: &str, in_loop: bool) -> String {
    let call = format!("    %c = call i16 @{callee}(i16 %0)\n");
    let before = if in_loop { String::new() } else { call.replace("%0)", "7)") };
    let inside = if in_loop { call } else { String::new() };
    format!("func @{name}() -> i16 {{\nb0_entry:\n{before}    jump b1\nb1:\n    %0 = phi i16 [b0_entry, 0], [b2, %2]\n\
             \x20   %1 = phi i16 [b0_entry, 0], [b2, %3]\n    %4 = cmp ult i16 %0, 4\n    br %4, b2, b3\nb2:\n{inside}\
             \x20   %3 = add i16 %1, %c\n    %2 = add i16 %0, 1\n    jump b1\nb3:\n    ret i16 %1\n}}\n")
}

#[test]
fn a_large_function_called_once_in_a_loop_is_inlined_where_it_has_no_loop() {
    let program = [large("_plain", false), large("_once", false), large("_looping", true),
        caller("_inLoop", "_plain", true), caller("_before", "_once", false), caller("_withLoop", "_looping", true)].concat();
    let plain = parse(&program);
    let mut inlined = parse(&program);
    optimizer::run_verified(&mut inlined, true, &dampfr_mir::pass_limit::PassLimit::none());
    verify(&inlined);
    assert!(!function_text(&inlined, "_inLoop").contains("call"), "a call in every round goes");
    assert!(function_text(&inlined, "_before").contains("call"), "a call outside a loop stays (above 150)");
    assert!(function_text(&inlined, "_withLoop").contains("call"), "a callee with a loop of its own stays");
    for f in ["_inLoop", "_before", "_withLoop"] {
        assert_eq!(call(&plain, f, &[], 1_000_000), call(&inlined, f, &[], 1_000_000), "{f}");
    }
}
