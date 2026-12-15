//! A call converts its arguments to the parameter types and has the function's return type,
//! also where only a prototype has been seen.

use dampfr_frontend::ast::*;
use std::sync::Arc;

fn parse(src: &str) -> Result<Program, String> {
    let toks = dampfr_frontend::lex::lex(src, Arc::new("<test>".to_string())).unwrap();
    let mut prog = dampfr_frontend::parse::parse(toks).map_err(|e| e.msg)?;
    dampfr_frontend::check::check(&mut prog).map_err(|e| e.msg)?;
    Ok(prog)
}

/// The arguments and the type of the one call `test_main` makes as an assigned value.
fn call(src: &str) -> (Vec<Expr>, Type) {
    let prog = parse(src).unwrap();
    let main = prog.functions.iter().find(|f| f.name == "test_main").unwrap();
    let Some(Stmt::Block { statements, .. }) = &main.body else { panic!() };
    let Stmt::Expr { expr: Expr::Assign { value, .. }, .. } = &statements[0] else { panic!("{statements:?}") };
    let mut e = value.as_ref();
    while let Expr::Convert { operand, .. } = e { e = operand.as_ref(); }
    let Expr::Call { args, ty, .. } = e else { panic!("{e:?}") };
    (args.clone(), ty.clone())
}

const PROTOTYPE: &str = "int16_t a; int32_t r; enum mode { LEFT, RIGHT }; enum mode m;\n";

/// The same call, once after a prototype and once after the body.
fn both(prototype: &str, body: &str, main: &str) -> [(Vec<Expr>, Type); 2] {
    [call(&format!("{PROTOTYPE}{prototype};\n{main}\n{prototype} {body}")),
     call(&format!("{PROTOTYPE}{prototype} {body}\n{main}"))]
}

#[test]
fn a_narrow_argument_is_widened() {
    for (args, ty) in both("int32_t wide(int32_t x)", "{ return x; }", "void test_main(void) { r = wide(a); }") {
        assert!(matches!(&args[0], Expr::Convert { ty, explicit: false, .. } if *ty == I32), "{args:?}");
        assert_eq!(ty, Type::Int(I32));
    }
}

#[test]
fn a_constant_is_truncated_to_the_parameter() {
    for (args, ty) in both("uint8_t next(uint8_t x)", "{ return x; }", "void test_main(void) { r = next(300); }") {
        assert!(matches!(&args[0], Expr::Const { value: 44, ty, .. } if *ty == U8), "{args:?}");
        assert_eq!(ty, Type::Int(U8));
    }
}

#[test]
fn enum_and_pointer_arguments_are_converted() {
    for (args, _) in both("uint8_t f(enum mode x, uint8_t *p)", "{ return p == 0; }",
                          "void test_main(void) { r = f(a ? LEFT : RIGHT, 0); }") {
        assert!(matches!(&args[0], Expr::ToEnum { .. }), "{args:?}");
        assert!(matches!(&args[1], Expr::Unsupported { name: "PointerCast", const_value: Some(0), .. }), "{args:?}");
    }
}

#[test]
fn a_generic_selection_of_a_prototype_converts_too() {
    let (args, _) = call("int16_t a; int32_t r; int32_t wide(int32_t x);
        void test_main(void) { r = _Generic(a, int16_t: wide, default: wide)(a); }
        int32_t wide(int32_t x) { return x; }");
    assert!(matches!(&args[0], Expr::Convert { ty, .. } if *ty == I32), "{args:?}");
}

#[test]
fn only_a_prototype_may_leave_a_name_out() {
    let (args, _) = call("int16_t a; int32_t r; int32_t sum(int32_t, uint8_t);
        void test_main(void) { r = sum(a, 257); }
        int32_t sum(int32_t x, uint8_t y) { return x + y; }");
    assert!(matches!(&args[0], Expr::Convert { ty, .. } if *ty == I32), "{args:?}");
    assert!(matches!(&args[1], Expr::Const { value: 1, .. }), "{args:?}");
    assert_eq!(parse("int32_t sum(int32_t) { return 0; }").unwrap_err(), "parameter name missing in a function definition");
}
