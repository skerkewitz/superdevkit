//! Integration tests. Build a small typed AST in Rust, lower it, interpret it, and check the
//! final global values. These tests exercise `lower` and `interpret` without going through the
//! real frontend; they fail loudly if a change breaks a specific MIR semantic (integer
//! wrap, signed vs unsigned shift, SSA for a local, phi after an if-else).

use dampfr_frontend::ast::{self as a, I16, I32, U8};
use dampfr_frontend::source::SourcePos;
use dampfr_mir::interpret::Interpreter;
use dampfr_mir::lower::lower;
use std::sync::Arc;

fn pos() -> SourcePos {
    SourcePos::new(Arc::new("<test>".into()), 1, 1)
}

fn global(name: &str, ty: a::Type) -> Arc<a::Variable> {
    Arc::new(a::Variable {
        name: name.into(),
        label: format!("_{name}"),
        ty,
        kind: a::Kind::Global,
        pos: pos(),
        read_only: false,
        const_value: None,
    })
}

fn c(value: i64, ty: a::IntType) -> a::Expr {
    a::Expr::Const { value, ty, pos: pos() }
}

fn assign(target: &Arc<a::Variable>, value: a::Expr) -> a::Stmt {
    let v = a::Expr::Var { var: target.clone(), pos: pos() };
    let a = a::Expr::Assign {
        target: Box::new(v), value: Box::new(value), pos: pos(),
    };
    a::Stmt::Expr { expr: a, pos: pos() }
}

fn load_u8(interp: &Interpreter, g: &Arc<a::Variable>) -> u64 {
    interp.load(interp.address_of(&g.label), 1) as u64
}
fn load_u16(interp: &Interpreter, g: &Arc<a::Variable>) -> u64 {
    interp.load(interp.address_of(&g.label), 2) as u64
}

#[test]
fn stores_truncated_value() {
    // uint8_t x; void test_main(void) { x = 300; }
    let x = global("x", a::Type::Int(U8));
    let main = a::Function {
        name: "test_main".into(),
        label: "_test_main".into(),
        return_type: a::Type::Void,
        param_types: vec![],
        pos: pos(), definition_pos: pos(),
        params: vec![],
        locals: vec![],
        body: Some(a::Stmt::Block {
            statements: vec![assign(&x, c(300, U8))],
            pos: pos(), end: pos(),
        }),
        interrupt: None,
        asm_file: None,
        budget: None,
        irq_hdma: Default::default(),
    };
    let prog = a::Program {
        globals: vec![x.clone()],
        initial_values: vec![],
        functions: vec![main],
        struct_sizes: Default::default(),
        struct_fields: Default::default(),
        enum_sizes: Default::default(),
        has_interrupt_handler: false,
    };

    let module = lower(&prog);
    let mut interp = Interpreter::new(&module, 1_000_000);
    interp.call("_test_main", vec![]);
    assert_eq!(load_u8(&interp, &x), 44); // 300 wraps to 44 in u8
}

#[test]
fn signed_right_shift_sign_extends() {
    // int16_t y; void test_main(void) { y = (int16_t)(-100 >> 3); }
    // In C, -100 >> 3 is evaluated in int (promoted), which is signed; so -100 >> 3 = -13.
    let y = global("y", a::Type::Int(I16));
    let shifted = a::Expr::Binary {
        op: a::BinOp::Shr,
        left: Box::new(c(-100, I32)),
        right: Box::new(c(3, I32)),
        ty: I32,
        pos: pos(),
    };
    let main = a::Function {
        name: "test_main".into(),
        label: "_test_main".into(),
        return_type: a::Type::Void,
        param_types: vec![],
        pos: pos(), definition_pos: pos(),
        params: vec![],
        locals: vec![],
        body: Some(a::Stmt::Block {
            // the cast the front end makes: an i32 stored into the 2 bytes of y would be an access outside its
            // object, which the interpreter stops
            statements: vec![assign(&y, a::Expr::Convert { operand: Box::new(shifted), ty: I16, explicit: true, pos: pos() })],
            pos: pos(), end: pos(),
        }),
        interrupt: None,
        asm_file: None,
        budget: None,
        irq_hdma: Default::default(),
    };
    let prog = a::Program {
        globals: vec![y.clone()],
        initial_values: vec![],
        functions: vec![main],
        struct_sizes: Default::default(),
        struct_fields: Default::default(),
        enum_sizes: Default::default(),
        has_interrupt_handler: false,
    };
    let module = lower(&prog);
    let mut interp = Interpreter::new(&module, 1_000_000);
    interp.call("_test_main", vec![]);
    // -13 stored as int16 → bits 0xFFF3 → load as unsigned 16 → 65523
    assert_eq!(load_u16(&interp, &y), 0xFFF3);
}
