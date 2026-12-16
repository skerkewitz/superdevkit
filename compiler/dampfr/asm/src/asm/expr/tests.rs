use super::*;

#[test]
fn numbers() {
    let mut none = |_: &str| None;
    assert_eq!(parse("$FF").unwrap().eval(&mut none), Some(0xFF));
    assert_eq!(parse("42").unwrap().eval(&mut none), Some(42));
    assert_eq!(parse("%1010").unwrap().eval(&mut none), Some(10));
    assert_eq!(parse("'A'").unwrap().eval(&mut none), Some(65));
}

#[test]
fn arithmetic() {
    let mut none = |_: &str| None;
    assert_eq!(parse("$80 + 1").unwrap().eval(&mut none), Some(0x81));
    assert_eq!(parse("3 * 4 + 2").unwrap().eval(&mut none), Some(14));
    assert_eq!(parse("1 << 8").unwrap().eval(&mut none), Some(256));
}

#[test]
fn unary_byte_ops() {
    let mut none = |_: &str| None;
    assert_eq!(parse("<$1234").unwrap().eval(&mut none), Some(0x34));
    assert_eq!(parse(">$1234").unwrap().eval(&mut none), Some(0x12));
    assert_eq!(parse("^$7F1234").unwrap().eval(&mut none), Some(0x7F));
    assert_eq!(parse(".loword($123456)").unwrap().eval(&mut none), Some(0x3456));
    assert_eq!(parse(".hiword($123456)").unwrap().eval(&mut none), Some(0x12));
}

#[test]
fn symbols_and_lookup() {
    let e = parse("dampf_regs+2").unwrap();
    let v = e.eval(&mut |n| if n == "dampf_regs" { Some(0x10) } else { None });
    assert_eq!(v, Some(0x12));
}

#[test]
fn malformed_expressions_are_errors() {
    for text in ["", "1 +", "(1", "$", "%2", "a b", "1 || 2", ".sizeof(x)", "'a", "#1", "1/0", "99999999999999999999"] {
        assert!(parse(text).is_err(), "{text}");
    }
}

#[test]
fn truncates_marks_byte_funcs() {
    assert!(parse("<$ff").unwrap().truncates());
    assert!(parse(".loword(x)").unwrap().truncates());
    assert!(!parse("$ff").unwrap().truncates());
    assert!(!parse("a + b").unwrap().truncates());
}
