use super::*;
use crate::parser::parse;

const PROGRAM: &str = "\
global @_used : 2
global @_dropped : 2
global @_unnamed : 2
global @_shared : 2
func @_main() -> void {
entry:
    call void @_callee()
    ret
}
func @_callee() -> void {
entry:
    store i16 @_used, 1
    store i16 @_shared, 1
    ret
}
func @_library() -> void {
entry:
    store i16 @_dropped, 1
    store i16 @_shared, 2
    ret
}
";

#[test]
fn drops_what_the_entry_does_not_reach_and_the_globals_only_that_used() {
    let mut m = parse(PROGRAM);
    assert_eq!(run(&mut m, &["_main"]), 2);
    let names: Vec<&str> = m.functions.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["_main", "_callee"]);
    assert_eq!(m.function("_callee").unwrap().name, "_callee"); // the lookup by name follows
    assert!(m.function("_library").is_none());
    let globals: Vec<&str> = m.globals.iter().map(|g| g.symbol.as_str()).collect();
    assert_eq!(globals, ["_used", "_unnamed", "_shared"]);
}

#[test]
fn a_function_nothing_calls_any_more_needs_no_code() {
    let m = parse(PROGRAM);
    let need = need_code(&m, &["_main"]);
    assert!(need.contains("_main") && need.contains("_callee") && !need.contains("_library"));
}
