//! A function written in assembly (DAMPF_ASM) in MIR: a stand-in no pass looks into, and its C
//! body as a function of its own.

use dampfr_mir::mir::{Module, Op, Value};
use dampfr_frontend::collections::HashMap;

const PROGRAM: &str = "
int total;
int helper(int x) { return x + 1; }
int f(int a, unsigned char b) [[dampf::asm(\"f.s\")]] { return helper(a) + b; }
int g(void) [[dampf::asm(\"f.s\")]] { return 7; }
void test_main(void) { total = 1; g(); f(total, 2); total = total + f(3, 2); }
";

fn lowered() -> Module {
    let toks = dampfr_frontend::lex::lex(PROGRAM, std::sync::Arc::new("t.c".to_string())).unwrap();
    let mut prog = dampfr_frontend::parse::parse(toks).unwrap();
    dampfr_frontend::check::check(&mut prog).unwrap();
    let locals = HashMap::from_iter([("_f".to_string(), 6), ("_g".to_string(), 0)]);
    dampfr_mir::lower::lower_with_assembly(&prog, &locals)
}

#[test]
fn it_has_parameters_and_locals_and_its_body_comes_last() {
    let m = lowered();
    let names: Vec<&str> = m.functions.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["_helper", "_f", "_g", "_test_main", "_dampf_check_f", "_dampf_check_g"]);
    let f = m.function("_f").unwrap();
    assert!(f.is_asm && f.check_of.is_none());
    assert_eq!(f.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    assert_eq!(f.slots.iter().map(|s| (s.name.as_str(), s.size)).collect::<Vec<_>>(), [("_f__locals", 6)]);
    assert!(m.function("_g").unwrap().slots.is_empty());
    let body = m.function("_dampf_check_f").unwrap();
    assert!(!body.is_asm);
    assert_eq!(body.check_of.as_deref(), Some("_f"));
}

#[test]
fn the_optimizer_keeps_its_calls_and_what_they_may_write() {
    let mut m = lowered();
    dampfr_mir::reachable::run(&mut m, &["_test_main", "_f", "_g", "_dampf_check_f", "_dampf_check_g"]);
    dampfr_mir::optimizer::run(&mut m);
    let main = m.function("_test_main").unwrap();
    let ops: Vec<String> = main.blocks.iter().flat_map(|b| &b.instrs).filter_map(|i| match &main.nodes[i.0].op {
        Op::Call { callee } => Some(callee.clone()),
        Op::Load { .. } => Some("load".to_string()),
        Op::Store { .. } => Some("store".to_string()),
        _ => None,
    }).collect();
    // _g returns 7 in C and _f ignores `total`, but the assembly may do anything
    assert_eq!(ops, ["store", "_g", "load", "_f", "load", "_f", "store"]);
    let f = m.function("_f").unwrap();
    assert!(matches!(f.nodes[f.blocks[0].instrs[0].0].ops[..], [Value::Const { bits: 0, .. }]));
    assert!(f.param_known.is_empty(), "the second parameter is 2 at both calls");
    // the body is compiled like any other function
    let body = m.function("_dampf_check_f").unwrap();
    assert!(body.blocks.iter().flat_map(|b| &b.instrs).all(|i| !matches!(body.nodes[i.0].op, Op::Call { .. })));
}
