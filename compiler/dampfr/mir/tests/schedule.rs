//! The order of a block for the one accumulator (`passes::schedule`): a value comes right before the
//! instruction that takes it from A, where nothing it reads is changed in between. The cases are those of
//! `dampf.mir.ScheduleTest`.

mod support;

use dampfr_mir::passes::schedule;
use support::*;

fn copy_byte(body: &str) -> String {
    format!("func @_main(ptr %d, ptr %s, i16 %i) -> void {{\nb0_entry:\n{body}    ret\n}}\n")
}

#[test]
fn a_stores_value_comes_after_its_address() {
    // the value goes from A into the store; the address needs A too, so it comes first
    let mut m = parse(&copy_byte("\
    %0 = ptradd %s, i16 %i
    %1 = load i8 %0
    %2 = ptradd %d, i16 %i
    store i8 %2, %1
"));
    schedule::run(function(&mut m, "_main"));
    verify(&m);
    assert_eq!(vec!["ptradd", "ptradd", "load", "store", "ret"], first_block_kinds(function(&mut m, "_main")));
}

#[test]
fn an_order_that_is_right_stays_and_the_result_does_not_depend_on_rounds() {
    let mut m = parse(&copy_byte("\
    %0 = ptradd %d, i16 %i
    %1 = ptradd %s, i16 %i
    %2 = load i8 %1
    store i8 %0, %2
"));
    assert!(!schedule::run(function(&mut m, "_main")), "nothing to move");
    assert!(!schedule::run(function(&mut m, "_main")), "and again nothing");
}

#[test]
fn a_load_moves_past_a_store_only_to_other_bytes_of_a_global() {
    for (global, stays) in [("@_b", false), ("@_a", true)] {
        let mut m = parse(&format!("\
global @_a : 4
global @_b : 4
func @_main() -> void {{
b0_entry:
    %0 = load i16 {global}
    store i16 @_a, 1
    %1 = add i16 %0, 1
    store i16 @_b, %1
    ret
}}
"));
        schedule::run(function(&mut m, "_main"));
        verify(&m);
        let first = first_block_kinds(function(&mut m, "_main"))[0] == "load";
        assert_eq!(stays, first, "{global}");
    }
}

#[test]
fn a_load_does_not_move_past_a_store() {
    let mut m = parse(&copy_byte("\
    %0 = load i8 %s
    store i8 %d, 1
    %1 = ptradd %d, i16 %i
    store i8 %1, %0
"));
    schedule::run(function(&mut m, "_main"));
    verify(&m);
    assert_eq!("load", first_block_kinds(function(&mut m, "_main"))[0], "the load stays before the store that may change it");
}
