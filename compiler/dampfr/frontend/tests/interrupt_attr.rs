//! The parser records `[[dampf::interrupt(kind)]]` per-function (ADR-6FQ4NSHE).

use dampfr_frontend::ast::Interrupt;

fn parse(src: &str) -> dampfr_frontend::ast::Program {
    use std::sync::Arc;
    let toks = dampfr_frontend::lex::lex(src, Arc::new("<test>".to_string())).unwrap();
    let mut prog = dampfr_frontend::parse::parse(toks).unwrap();
    dampfr_frontend::check::check(&mut prog).unwrap();
    prog
}

#[test]
fn irq_handler_tagged() {
    let prog = parse(r#"
        [[dampf::interrupt(irq)]]
        void on_irq(void) { }
        void test_main(void) { }
    "#);
    let f = prog.functions.iter().find(|f| f.name == "on_irq").unwrap();
    assert_eq!(f.interrupt, Some(Interrupt::IRQ));
    let t = prog.functions.iter().find(|f| f.name == "test_main").unwrap();
    assert_eq!(t.interrupt, None);
    assert!(prog.has_interrupt_handler);
}

#[test]
fn nmi_handler_tagged() {
    let prog = parse(r#"
        [[dampf::interrupt(nmi)]]
        void on_nmi(void) { }
    "#);
    let f = prog.functions.iter().find(|f| f.name == "on_nmi").unwrap();
    assert_eq!(f.interrupt, Some(Interrupt::NMI));
}

#[test]
fn no_handler_no_tag() {
    let prog = parse(r#"
        void test_main(void) { }
    "#);
    assert!(prog.functions.iter().all(|f| f.interrupt.is_none()));
    assert!(!prog.has_interrupt_handler);
}
