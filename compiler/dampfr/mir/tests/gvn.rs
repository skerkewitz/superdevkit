//! Constant folding, common subexpressions and redundant loads on hand-written MIR, through the optimizer without
//! inlining. The cases of `dampf.mir.GvnTest`.

mod support;

use dampfr_mir::interpret::Interpreter;
use dampfr_mir::optimizer;
use support::*;

/// The instructions of the optimised module, one a line, without blocks or functions.
fn optimize(text: &str) -> String {
    let mut m = parse(text);
    optimizer::run_without_inlining(&mut m);
    print(&m).lines().filter(|l| l.starts_with("    ")).map(|l| format!("{}\n", l.trim())).collect()
}

#[test]
fn the_same_field_is_loaded_once_when_nothing_writes_in_between() {
    // b->state == 2 || b->state == 3
    assert_eq!(optimize("\
func @_f(ptr %b) -> i8 {
b0_entry:
    %0 = load i8 %b
    %1 = cmp eq i8 %0, 2
    br %1, b1, b2
b1:
    ret i8 1
b2:
    %2 = load i8 %b
    %3 = cmp eq i8 %2, 3
    %4 = zext i1 %3 to i8
    ret i8 %4
}
"), "\
%0 = load i8 %b
%1 = cmp eq i8 %0, 2
br %1, b1, b2
ret i8 1
%2 = cmp eq i8 %0, 3
%3 = zext i1 %2 to i8
ret i8 %3
");
}

#[test]
fn a_store_through_an_unknown_pointer_kills_a_known_value() {
    assert_eq!(optimize("\
global @_g : 2

func @_f(ptr %p) -> i16 {
b0_entry:
    %0 = load i16 @_g
    store i16 %p, 5
    %1 = load i16 @_g
    %2 = add i16 %0, %1
    ret i16 %2
}
"), "\
%0 = load i16 @_g
store i16 %p, 5
%1 = load i16 @_g
%2 = add i16 %0, %1
ret i16 %2
");
}

#[test]
fn a_store_to_another_global_keeps_it_and_a_stored_value_is_forwarded() {
    assert_eq!(optimize("\
global @_g : 2
global @_h : 2

func @_f(i16 %x) -> i16 {
b0_entry:
    store i16 @_g, %x
    store i16 @_h, 5
    %0 = load i16 @_g
    %1 = load i16 @_h
    %2 = add i16 %0, %1
    ret i16 %2
}
"), "\
store i16 @_g, %x
store i16 @_h, 5
%0 = add i16 %x, 5
ret i16 %0
");
}

#[test]
fn a_call_of_a_function_that_writes_memory_kills_known_values_a_pure_one_does_not() {
    let out = optimize("\
global @_g : 2

func @_pure(i16 %a) -> i16 {
b0_entry:
    ret i16 %a
}

func @_writer() -> void {
b0_entry:
    store i16 @_g, 1
    ret
}

func @_f() -> i16 {
b0_entry:
    %0 = load i16 @_g
    %1 = call i16 @_pure(i16 %0)
    %2 = load i16 @_g
    call void @_writer()
    %3 = load i16 @_g
    %4 = add i16 %1, %3
    %5 = add i16 %4, 0
    ret i16 %5
}
");
    // (the first three lines are _pure's and _writer's)
    let of_f: String = out.lines().skip(3).map(|l| format!("{l}\n")).collect();
    assert_eq!(of_f, "\
%0 = load i16 @_g
%1 = call i16 @_pure(i16 %0)
call void @_writer()
%2 = load i16 @_g
%3 = add i16 %1, %2
ret i16 %3
");
}

#[test]
fn constants_fold_and_a_branch_on_a_constant_becomes_a_jump() {
    assert_eq!(optimize("\
func @_f() -> i16 {
b0_entry:
    %0 = add i16 40, 2
    %1 = cmp ult i16 %0, 50
    br %1, b1, b2
b1:
    ret i16 %0
b2:
    ret i16 0
}
"), "ret i16 42\n");
}

#[test]
fn a_branch_on_a_truth_value_from_a_phi_is_decided_in_the_predecessor_that_knows_it() {
    // if (a == 2 || a == 3) g = 1;  with the || as a phi of 1 and the second comparison
    let program = "\
global @_g : 2

func @_f(i16 %a) -> void {
b0_entry:
    %0 = cmp eq i16 %a, 2
    br %0, b2, b1
b1:
    %1 = cmp eq i16 %a, 3
    %2 = zext i1 %1 to i8
    jump b2
b2:
    %3 = phi i8 [b0_entry, 1], [b1, %2]
    %4 = cmp ne i8 %3, 0
    br %4, b3, b4
b3:
    store i16 @_g, 1
    jump b4
b4:
    ret
}
";
    // the entry branches straight to the store when a == 2; no phi is left
    let out = optimize(program);
    assert!(!out.contains("phi"), "{out}");
    let mut m = parse(&print(&parse(program)));
    optimizer::run_without_inlining(&mut m);
    for a in 0..6 {
        let mut interpreter = Interpreter::new(&m, 1000);
        interpreter.call("_f", vec![a]);
        assert_eq!(interpreter.load(interpreter.address_of("_g"), 2), i64::from(a == 2 || a == 3), "a = {a}");
    }
}
