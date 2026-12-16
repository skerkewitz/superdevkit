//! Dead code over the whole program: what no root reaches goes, with the globals only it named
//! (`reachable`). The cases are those of `dampf.mir.ReachableTest`; `src/reachable.rs` has two more.

mod support;

use dampfr_mir::reachable;
use support::*;

const PROGRAM: &str = "\
global @_used : 2
global @_table : 4 const = [ 0: ptr @_data ]
global @_data : 2
global @_unused : 64
global @_only_dead : 2

func @_main() -> void {
b0_entry:
    store i16 @_used, 1
    %0 = load ptr @_table
    call void @_helper()
    ret
}

func @_helper() -> void {
b0_entry:
    store i16 @_used, 2
    ret
}

func @_dead() -> void {
b0_entry:
    store i16 @_only_dead, 3
    call void @_also_dead()
    ret
}

func @_also_dead() -> void {
b0_entry:
    ret
}

func @_handler() -> void {
b0_entry:
    ret
}
";

fn function_names(m: &dampfr_mir::mir::Module) -> Vec<&str> {
    m.functions.iter().map(|f| f.name.as_str()).collect()
}

#[test]
fn what_the_roots_do_not_reach_goes() {
    let mut m = parse(PROGRAM);
    assert_eq!(3, reachable::run(&mut m, &["_main", "_handler"]));
    verify(&m);
    assert_eq!(vec!["_main", "_helper", "_handler"], function_names(&m));
    // _only_dead goes with the function that used it; _unused, which nothing names, stays
    let globals: Vec<&str> = m.globals.iter().map(|g| g.symbol.as_str()).collect();
    assert_eq!(vec!["_used", "_table", "_data", "_unused"], globals);
}

#[test]
fn a_root_named_by_assembly_keeps_what_it_reaches() {
    let mut m = parse(PROGRAM);
    reachable::run(&mut m, &["_main", "_dead"]);
    assert_eq!(vec!["_main", "_helper", "_dead", "_also_dead"], function_names(&m));
}

#[test]
fn after_inlining_only_what_is_still_called_needs_code() {
    let m = parse("\
global @_jump : 4 const = [ 0: ptr @_by_table ]

func @_main() -> void {
b0_entry:
    call void @_called()
    ret
}

func @_called() -> void {
b0_entry:
    ret
}

func @_inlined() -> void {
b0_entry:
    call void @_called()
    ret
}

func @_by_table() -> void {
b0_entry:
    ret
}
");
    // _inlined is no longer called (its calls were inlined): timed, but no code; a global the ROM keeps
    // reaches _by_table
    let mut need: Vec<String> = reachable::need_code(&m, &["_main"]).into_iter().collect();
    need.sort();
    assert_eq!(vec!["_by_table", "_called", "_main"], need);
    assert_eq!(4, m.functions.len());
}
