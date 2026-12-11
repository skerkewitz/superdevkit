//! ContextCopies pass (ADR-6FQ4NSHE): a function reached by main AND an interrupt gets
//! a copy per interrupt context; a function only reached by one context stays as is.

use dampf_rs::ast::{Function, Init, InitItem, Interrupt, Program, Type, I32, U8};

fn parse(src: &str) -> Program {
    use std::rc::Rc;
    let toks = dampf_rs::lex::lex(src, Rc::new("<test>".to_string())).unwrap();
    let mut prog = dampf_rs::parse::parse(toks).unwrap();
    dampf_rs::check::check(&mut prog).unwrap();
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
    rust_mir::context_copies::run(&mut prog);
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
    rust_mir::context_copies::run(&mut prog);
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
    rust_mir::context_copies::run(&mut prog);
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
    rust_mir::context_copies::run(&mut prog);
    let copy = prog.functions.iter().find(|f| f.name == "helper@irq").unwrap();
    assert_eq!(copy.label, "__irq_helper");
}

fn call_labels(f: &Function) -> Vec<String> {
    use dampf_rs::ast::{Expr, Stmt};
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
