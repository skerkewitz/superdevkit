//! Verifier tests. Each builds a small MIR module and either checks that `verifier::check`
//! returns empty (the module is well-formed) or that it flags the specific rule we broke.

use dampf_rs::source::SourcePos;
use rust_mir::mir::*;
use rust_mir::verifier;

fn pos() -> SourcePos {
    SourcePos { file: std::rc::Rc::new("t.c".to_string()), line: 1, col: 1 }
}

fn ret_void(f: &mut Function, b: BlockId) {
    f.add(b, Instr { op: Op::Ret, ty: MType::Void, ops: vec![], pos: pos(), block: None });
}

fn trivial_void_fn() -> Function {
    let mut f = Function::new("f".into(), MType::Void, Some(pos()));
    let e = f.new_block(Some("entry"));
    assert_eq!(e, BlockId(0));
    ret_void(&mut f, e);
    f
}

#[test]
fn ok_minimal() {
    let mut m = Module::default();
    m.push_function(trivial_void_fn());
    let errors = verifier::check(&m);
    assert!(errors.is_empty(), "expected no errors, got: {:#?}", errors);
}

#[test]
fn missing_terminator() {
    let mut m = Module::default();
    let mut f = Function::new("f".into(), MType::Void, Some(pos()));
    let _e = f.new_block(Some("entry"));
    m.push_function(f);
    let errors = verifier::check(&m);
    assert!(errors.iter().any(|e| e.contains("does not end with a terminator")),
        "got: {:#?}", errors);
}

#[test]
fn return_type_mismatch() {
    let mut m = Module::default();
    let mut f = Function::new("f".into(), MType::I16, Some(pos()));
    let e = f.new_block(Some("entry"));
    f.add(e, Instr {
        op: Op::Ret, ty: MType::Void,
        ops: vec![Value::Const { ty: MType::I8, bits: 0 }],
        pos: pos(), block: None,
    });
    m.push_function(f);
    let errors = verifier::check(&m);
    assert!(errors.iter().any(|e| e.contains("returns i8 from a function returning i16")),
        "got: {:#?}", errors);
}

#[test]
fn phi_after_other() {
    let mut m = Module::default();
    let mut f = Function::new("f".into(), MType::Void, Some(pos()));
    let e = f.new_block(Some("entry"));
    // A non-phi instruction before a phi: we construct this by lying about ordering.
    // We manually insert a phi after a non-phi by bypassing `Function::add`.
    let add_id = f.add(e, Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I8,
        ops: vec![
            Value::Const { ty: MType::I8, bits: 1 },
            Value::Const { ty: MType::I8, bits: 2 },
        ],
        pos: pos(), block: None,
    });
    let _ = add_id;
    // Add a phi manually (not through add()) so it lands after the bin — simulate the broken
    // invariant.
    let phi_instr = Instr {
        op: Op::Phi { from: vec![] }, ty: MType::I8,
        ops: vec![], pos: pos(), block: Some(e),
    };
    let phi_id = InstrId(f.nodes.len());
    f.nodes.push(phi_instr);
    f.blocks[e.0].instrs.push(phi_id);
    ret_void(&mut f, e);
    m.push_function(f);
    let errors = verifier::check(&m);
    assert!(errors.iter().any(|e| e.contains("phi after other instructions")),
        "got: {:#?}", errors);
}

#[test]
fn bin_operand_type_mismatch() {
    let mut m = Module::default();
    let mut f = Function::new("f".into(), MType::Void, Some(pos()));
    let e = f.new_block(Some("entry"));
    f.add(e, Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I16,
        ops: vec![
            Value::Const { ty: MType::I16, bits: 1 },
            Value::Const { ty: MType::I8, bits: 2 }, // mismatched operand
        ],
        pos: pos(), block: None,
    });
    ret_void(&mut f, e);
    m.push_function(f);
    let errors = verifier::check(&m);
    assert!(errors.iter().any(|e| e.contains("operands must both have the result's integer type")),
        "got: {:#?}", errors);
}

#[test]
fn branch_cond_not_i1() {
    let mut m = Module::default();
    let mut f = Function::new("f".into(), MType::Void, Some(pos()));
    let e = f.new_block(Some("entry"));
    let t = f.new_block(Some("t"));
    let el = f.new_block(Some("e"));
    f.add(e, Instr {
        op: Op::Branch { if_true: t, if_false: el, hint: BranchHint::None },
        ty: MType::Void,
        ops: vec![Value::Const { ty: MType::I8, bits: 1 }], // wrong: must be i1
        pos: pos(), block: None,
    });
    ret_void(&mut f, t);
    ret_void(&mut f, el);
    m.push_function(f);
    let errors = verifier::check(&m);
    assert!(errors.iter().any(|e| e.contains("branch condition must be i1")),
        "got: {:#?}", errors);
}

#[test]
fn unknown_call_target() {
    let mut m = Module::default();
    let mut f = Function::new("f".into(), MType::Void, Some(pos()));
    let e = f.new_block(Some("entry"));
    f.add(e, Instr {
        op: Op::Call { callee: "nope".into() }, ty: MType::Void,
        ops: vec![], pos: pos(), block: None,
    });
    ret_void(&mut f, e);
    m.push_function(f);
    let errors = verifier::check(&m);
    assert!(errors.iter().any(|e| e.contains("calls an unknown function")),
        "got: {:#?}", errors);
}

#[test]
fn use_before_def_same_block() {
    let mut m = Module::default();
    let mut f = Function::new("f".into(), MType::I32, Some(pos()));
    let e = f.new_block(Some("entry"));
    // Pretend-InstrId 0 does not exist yet as the add's operand: we need to add an instr that
    // references a *later* instr in the same block. Easiest: make two bins, and swap their
    // order in the block manually.
    let one = f.add(e, Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I32,
        ops: vec![
            Value::Const { ty: MType::I32, bits: 1 },
            Value::Const { ty: MType::I32, bits: 2 },
        ], pos: pos(), block: None,
    });
    let two = f.add(e, Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I32,
        ops: vec![Value::Instr(one), Value::Const { ty: MType::I32, bits: 3 }],
        pos: pos(), block: None,
    });
    // Return `two` so the function is well-typed.
    f.add(e, Instr {
        op: Op::Ret, ty: MType::Void,
        ops: vec![Value::Instr(two)], pos: pos(), block: None,
    });
    // Swap the two so the user comes before its operand.
    f.blocks[e.0].instrs.swap(0, 1);
    m.push_function(f);
    let errors = verifier::check(&m);
    assert!(errors.iter().any(|x| x.contains("does not dominate the use")),
        "got: {:#?}", errors);
}

#[test]
fn verifier_accepts_lowered_exec_tests() {
    // The nine known-passing exec tests should lower to a module Verifier accepts.
    let tests = [
        "bitops", "c23_binary_literals", "c23_digit_separators", "c23_static_assert",
        "c23_typeof", "compare", "regress_phi_overlap", "regress_phi_through_cast", "wrap8",
    ];
    for t in &tests {
        let path = format!("../compiler/src/test/resources/exec/{t}.c");
        let src = std::fs::read_to_string(&path).expect(&path);
        let file = std::rc::Rc::new(path.clone());
        let toks = dampf_rs::lex::lex(&src, file).expect("lex");
        let mut prog = dampf_rs::parse::parse(toks).expect("parse");
        dampf_rs::check::check(&mut prog).expect("check");
        let module = rust_mir::lower::lower(&prog);
        let errors = verifier::check(&module);
        assert!(errors.is_empty(), "{t} verifier errors: {:#?}", errors);
    }
}
