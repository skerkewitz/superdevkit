use super::*;
use dampfr_frontend::source::SourcePos;
use dampfr_mir::mir::{BranchHint, Instr, MType, Op, Value};
use std::sync::Arc;

fn pos() -> SourcePos {
    SourcePos { file: Arc::new("t.c".to_string()), line: 1, col: 1 }
}

fn mk_fn(name: &str) -> Function {
    Function::new(name.to_string(), MType::Void, None)
}

#[test]
fn empty_function_has_zero_size() {
    let mut f = mk_fn("f");
    let b0 = f.new_block(Some("entry"));
    f.add(b0, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
    let ranges = Ranges::analyze(&f);
    let fl = FrameLayout::new(&f, &ranges);
    assert_eq!(fl.size, 0);
    assert_eq!(fl.slots_end, 0);
    assert!(fl.fused.is_empty());
    assert!(fl.folded.is_empty());
}

#[test]
fn param_gets_offset_zero() {
    let mut f = mk_fn("f");
    let _p = f.add_param("x".to_string(), MType::I16);
    let b0 = f.new_block(Some("entry"));
    f.add(b0, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
    let ranges = Ranges::analyze(&f);
    let fl = FrameLayout::new(&f, &ranges);
    assert_eq!(fl.offset.get(&FrameKey::Param(ParamId(0))), Some(&0));
    assert_eq!(fl.size, 2);
    assert_eq!(fl.slots_end, 2);
}

#[test]
fn slot_follows_params() {
    let mut f = mk_fn("f");
    let _p = f.add_param("x".to_string(), MType::I32);
    let _s = f.add_slot("buf".to_string(), 10);
    let b0 = f.new_block(Some("entry"));
    f.add(b0, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
    let ranges = Ranges::analyze(&f);
    let fl = FrameLayout::new(&f, &ranges);
    assert_eq!(fl.offset.get(&FrameKey::Param(ParamId(0))), Some(&0));
    assert_eq!(fl.offset.get(&FrameKey::Slot(SlotId(0))), Some(&4));
    assert_eq!(fl.slots_end, 14);
}

#[test]
fn transparent_cast_is_folded() {
    // c = zext i8 const to i16; the cast has no place of its own.
    let mut f = mk_fn("f");
    let b0 = f.new_block(Some("entry"));
    let src = Value::constant(MType::I8, 7);
    let cast = f.add(b0, Instr {
        op: Op::Cast(CastKind::Zext), ty: MType::I16, ops: vec![src], pos: pos(), block: None,
    });
    // Use cast once so it is not dead-code eliminated later.
    let _add = f.add(b0, Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I16,
        ops: vec![Value::Instr(cast), Value::constant(MType::I16, 1)],
        pos: pos(), block: None,
    });
    f.add(b0, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
    let ranges = Ranges::analyze(&f);
    let fl = FrameLayout::new(&f, &ranges);
    assert!(fl.folded.contains(&cast));
    assert!(!fl.offset.contains_key(&FrameKey::Instr(cast)));
}

#[test]
fn fused_cmp_used_by_branch_only() {
    let mut f = mk_fn("f");
    let b0 = f.new_block(Some("entry"));
    let b_then = f.new_block(Some("t"));
    let b_else = f.new_block(Some("e"));
    let a = Value::constant(MType::I16, 1);
    let b = Value::constant(MType::I16, 2);
    let cmp = f.add(b0, Instr {
        op: Op::Cmp(dampfr_mir::mir::Pred::Eq), ty: MType::I1,
        ops: vec![a, b], pos: pos(), block: None,
    });
    f.add(b0, Instr {
        op: Op::Branch { if_true: b_then, if_false: b_else, hint: BranchHint::None },
        ty: MType::Void, ops: vec![Value::Instr(cmp)], pos: pos(), block: None,
    });
    f.add(b_then, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
    f.add(b_else, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
    let ranges = Ranges::analyze(&f);
    let fl = FrameLayout::new(&f, &ranges);
    assert!(fl.fused.contains(&cmp));
    assert!(!fl.offset.contains_key(&FrameKey::Instr(cmp)));
}
