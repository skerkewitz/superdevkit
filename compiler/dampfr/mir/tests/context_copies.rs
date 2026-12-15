//! ContextCopies pass (ADR-6FQ4NSHE): a function reached by main AND an interrupt gets
//! a copy per interrupt context; a function only reached by one context stays as is.

use dampfr_frontend::ast::{Function, Init, InitItem, Interrupt, Program, Type, I32, U8};

fn parse(src: &str) -> Program {
    use std::sync::Arc;
    let toks = dampfr_frontend::lex::lex(src, Arc::new("<test>".to_string())).unwrap();
    let mut prog = dampfr_frontend::parse::parse(toks).unwrap();
    dampfr_frontend::check::check(&mut prog).unwrap();
    prog
}

#[test]
fn no_handler_no_copies() {
    let mut prog = parse(r#"
        uint8_t g;
        static uint8_t helper(uint8_t x) { return x + 1u; }
        void test_main(void) { g = helper(2); }
    "#);
    let before: Vec<String> = prog.functions.iter().map(|f| f.label.clone()).collect();
    dampfr_mir::context_copies::run(&mut prog, "test_main").unwrap();
    let after: Vec<String> = prog.functions.iter().map(|f| f.label.clone()).collect();
    assert_eq!(before, after, "no handler → nothing changes");
}

#[test]
fn handler_only_reaches_private_helper_no_copies() {
    // irq_only is not reached by main → no copy needed.
    let mut prog = parse(r#"
        uint8_t g;
        static uint8_t irq_only(uint8_t x) { return x + 1u; }
        static uint8_t main_only(uint8_t x) { return x + 2u; }
        [[dampf::interrupt(irq)]] void on_irq(void) { g = irq_only(1); }
        void test_main(void) { g = main_only(2); }
    "#);
    dampfr_mir::context_copies::run(&mut prog, "test_main").unwrap();
    let labels: Vec<String> = prog.functions.iter().map(|f| f.label.clone()).collect();
    assert!(!labels.iter().any(|l| l.starts_with("__irq")),
            "no shared helper → no copy: {labels:?}");
}

#[test]
fn shared_helper_copied_per_context() {
    // helper is reached by main, irq and nmi → irq and nmi each get a copy.
    let mut prog = parse(r#"
        uint8_t g;
        static uint8_t helper(uint8_t x) { return x + 1u; }
        [[dampf::interrupt(irq)]] void on_irq(void) { g = helper(1); }
        [[dampf::interrupt(nmi)]] void on_nmi(void) { g = helper(2); }
        void test_main(void) { g = helper(3); }
    "#);
    dampfr_mir::context_copies::run(&mut prog, "test_main").unwrap();
    let labels: Vec<String> = prog.functions.iter().map(|f| f.label.clone()).collect();
    assert!(labels.contains(&"__irq_helper".to_string()), "irq copy missing: {labels:?}");
    assert!(labels.contains(&"__nmi_helper".to_string()), "nmi copy missing: {labels:?}");
    // The handler's calls still direct to the right copy.
    let on_irq = prog.functions.iter().find(|f| f.name == "on_irq").unwrap();
    assert!(call_labels(on_irq).contains(&"__irq_helper".to_string()),
            "on_irq should call __irq_helper");
    let on_nmi = prog.functions.iter().find(|f| f.name == "on_nmi").unwrap();
    assert!(call_labels(on_nmi).contains(&"__nmi_helper".to_string()),
            "on_nmi should call __nmi_helper");
    // Main code still calls the original.
    let main = prog.functions.iter().find(|f| f.name == "test_main").unwrap();
    assert!(call_labels(main).contains(&"_f_helper".to_string()),
            "test_main should call the original _f_helper");
}

#[test]
fn copy_names_carry_context_key() {
    let mut prog = parse(r#"
        uint8_t g;
        static uint8_t helper(uint8_t x) { return x + 1u; }
        [[dampf::interrupt(irq)]] void on_irq(void) { g = helper(1); }
        void test_main(void) { g = helper(2); }
    "#);
    dampfr_mir::context_copies::run(&mut prog, "test_main").unwrap();
    let copy = prog.functions.iter().find(|f| f.name == "helper@irq").unwrap();
    assert_eq!(copy.label, "__irq_helper");
}

fn call_labels(f: &Function) -> Vec<String> {
    use dampfr_frontend::ast::{Expr, Stmt};
    fn in_stmt(s: &Stmt, out: &mut Vec<String>) {
        match s {
            Stmt::Block { statements, .. } => for s in statements { in_stmt(s, out); },
            Stmt::Expr { expr, .. } => in_expr(expr, out),
            Stmt::Return { value: Some(e), .. } => in_expr(e, out),
            Stmt::If { cond, then, otherwise, .. } => {
                in_expr(cond, out); in_stmt(then, out);
                if let Some(e) = otherwise { in_stmt(e, out); }
            }
            Stmt::While { cond, body, .. } => { in_expr(cond, out); in_stmt(body, out); }
            Stmt::For { init, cond, step, body, .. } => {
                if let Some(i) = init { in_stmt(i, out); }
                if let Some(c) = cond { in_expr(c, out); }
                for e in step { in_expr(e, out); }
                in_stmt(body, out);
            }
            _ => {}
        }
    }
    fn in_expr(e: &Expr, out: &mut Vec<String>) {
        match e {
            Expr::Call { args, label: Some(l), .. } => {
                out.push(l.clone());
                for a in args { in_expr(a, out); }
            }
            Expr::Call { args, .. } => for a in args { in_expr(a, out); },
            Expr::Binary { left, right, .. } => { in_expr(left, out); in_expr(right, out); }
            Expr::Unary { operand, .. } => in_expr(operand, out),
            Expr::LogicalNot { operand, .. } => in_expr(operand, out),
            Expr::Logical { left, right, .. } => { in_expr(left, out); in_expr(right, out); }
            Expr::Conditional { cond, then, otherwise, .. } => {
                in_expr(cond, out); in_expr(then, out); in_expr(otherwise, out);
            }
            Expr::Convert { operand, .. } => in_expr(operand, out),
            Expr::Assign { target, value, .. } => { in_expr(target, out); in_expr(value, out); }
            Expr::PostIncDec { target, .. } => in_expr(target, out),
            _ => {}
        }
    }
    let mut out = Vec::new();
    if let Some(b) = &f.body { in_stmt(b, &mut out); }
    out
}

// Keep the compile-time use of the public re-exports so an API break shows up here.
#[allow(dead_code)]
fn _api_live(_: Type, _: Interrupt, _: Init, _: InitItem) {
    let _ = I32;
    let _ = U8;
}

#[test]
fn copies_come_in_the_order_java_finds_the_calls() {
    // a call comes after those in its arguments, a loop's condition before its body
    let mut prog = parse(r#"
        uint16_t g;
        static uint16_t a(uint16_t x) { return x + 1u; }
        static uint16_t b(uint16_t x) { return x + 2u; }
        static uint16_t c(uint16_t x) { return x + 3u; }
        static uint16_t d(uint16_t x) { return x + 4u; }
        static uint16_t e(uint16_t x) { return x + 5u; }
        static uint16_t work(void) {
            do { g = a(b(g)); } while (c(g) < 9u);
            for (g = d(g); e(g) < 99u; g++) { }
            return g;
        }
        [[dampf::interrupt(irq)]] void on_irq(void) { g = work(); }
        void test_main(void) { g = work(); }
    "#);
    let contexts = dampfr_mir::context_copies::run(&mut prog, "test_main").unwrap();
    let labels: Vec<&str> = prog.functions.iter().map(|f| f.label.as_str()).filter(|l| l.starts_with("__irq")).collect();
    assert_eq!(labels, ["__irq_work", "__irq_c", "__irq_b", "__irq_a", "__irq_e", "__irq_d"]);
    assert_eq!(contexts.handlers, std::collections::BTreeMap::from([(Interrupt::IRQ, "_on_irq".to_string())]));
    assert_eq!(contexts.of.len(), 7, "the handler and the copies: {contexts:?}");
    assert!(contexts.of.values().all(|c| *c == Interrupt::IRQ));
}

#[test]
fn a_copy_does_not_take_the_label_of_a_function_of_the_program() {
    // in C `_irq_helper` is a legal name, and its label is the one the copy of helper would get
    let mut prog = parse(r#"
        uint8_t g;
        static uint8_t helper(uint8_t x) { return x + 1u; }
        uint8_t _irq_helper(void) { return 7; }
        [[dampf::interrupt(irq)]] void on_irq(void) { g = helper(1); }
        void test_main(void) { g = helper(_irq_helper()); }
    "#);
    let contexts = dampfr_mir::context_copies::run(&mut prog, "test_main").unwrap();
    assert!(contexts.of.contains_key("__irq_helper_2"), "{contexts:?}");
    assert!(!contexts.of.contains_key("__irq_helper"), "{contexts:?}");
}
