use super::*;
use crate::backend::frame_layout::FrameLayout;
use crate::backend::selection::Selection;
use dampfr_frontend::source::SourcePos;
use dampfr_mir::mir::{BlockId, Instr};

fn pos() -> SourcePos { SourcePos::new(std::sync::Arc::new("t.c".to_string()), 1, 1) }

fn fresh_fn(name: &str) -> Function {
    let mut f = Function::new(name.to_string(), MType::I16, Some(pos()));
    f.new_block(Some("entry"));
    f
}

fn mk(function: Function) -> Selection {
    let ranges = dampfr_mir::analysis::ranges::Ranges::analyze(&function);
    let layout = FrameLayout::new(&function, &ranges);
    let mut s = Selection::new(function, ranges, layout);
    for (k, v) in s.layout.offset.clone() { s.place.insert(k, v); }
    for (k, v) in s.layout.incoming.clone() { s.incoming.insert(k, v); }
    s
}

#[test]
fn find_forwards_captures_add_then_ret() {
    // function test() { %a = add %p, %q; ret %a }
    let mut f = fresh_fn("t");
    let p = f.add_param("p".into(), MType::I16);
    let q = f.add_param("q".into(), MType::I16);
    let add = f.add(BlockId(0), Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I16,
        ops: vec![Value::Param(p), Value::Param(q)],
        pos: pos(), block: Some(BlockId(0)),
    });
    f.add(BlockId(0), Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![Value::Instr(add)],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    find_forwards(&mut s);
    assert!(s.forward.contains(&add), "add -> ret should forward A");
}

#[test]
fn find_forwards_add_before_compatible_store_forwards() {
    // function with: add (not followed by read into A) — should not forward.
    let mut f = fresh_fn("t");
    let p = f.add_param("p".into(), MType::I16);
    let add = f.add(BlockId(0), Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I16,
        ops: vec![Value::Param(p), Value::constant(MType::I16, 1)],
        pos: pos(), block: Some(BlockId(0)),
    });
    // store @g, add
    let store = f.add(BlockId(0), Instr {
        op: Op::Store { is_volatile: false }, ty: MType::Void,
        ops: vec![Value::GlobalAddr("_g".into()), Value::Instr(add)],
        pos: pos(), block: Some(BlockId(0)),
    });
    let _ = store;
    f.add(BlockId(0), Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    find_forwards(&mut s);
    assert!(s.forward.contains(&add), "add followed by compatible store should forward (i16, address at direct page)");
}

#[test]
fn find_masks_marks_shift_count_source() {
    // %a = add i8 %p, %q; %b = shl i8 %x, %a  -> `a` needs clean high byte because it's
    // a shift count (k == 1 in SHL case).
    let mut f = fresh_fn("t");
    let p = f.add_param("p".into(), MType::I8);
    let q = f.add_param("q".into(), MType::I8);
    let x = f.add_param("x".into(), MType::I8);
    let a = f.add(BlockId(0), Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I8,
        ops: vec![Value::Param(p), Value::Param(q)],
        pos: pos(), block: Some(BlockId(0)),
    });
    let _shift = f.add(BlockId(0), Instr {
        op: Op::Bin(BinOp::Shl), ty: MType::I8,
        ops: vec![Value::Param(x), Value::Instr(a)],
        pos: pos(), block: Some(BlockId(0)),
    });
    f.add(BlockId(0), Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![], pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    find_masks(&mut s);
    assert!(s.clean.contains(&ValueKey::Instr(a)), "shift count must be in need-clean set");
}

#[test]
fn find_y_indexes_empty_when_no_loop() {
    let mut f = fresh_fn("t");
    f.add(BlockId(0), Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![], pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    find_y_indexes(&mut s);
    assert!(s.y_indexes.is_empty());
}

#[test]
fn find_x_counters_empty_when_no_counted_loop() {
    let mut f = fresh_fn("t");
    f.add(BlockId(0), Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![], pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    find_x_counters(&mut s);
    assert!(s.x_resident.is_empty());
    assert!(s.x_steps.is_empty());
}
