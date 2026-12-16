use super::*;
use crate::backend::arith_selection as arith;
use dampfr_frontend::source::SourcePos;
use dampfr_mir::mir::{BlockId, Instr, Op};

fn pos() -> SourcePos { SourcePos::new(std::sync::Arc::new("t.c".to_string()), 1, 1) }

fn fresh_fn(name: &str) -> Function {
    let mut f = Function::new(name.to_string(), MType::Void, Some(pos()));
    f.new_block(Some("entry"));
    f
}

fn mk(function: Function) -> Selection {
    let ranges = Ranges::analyze(&function);
    let layout = FrameLayout::new(&function, &ranges);
    let mut s = Selection::new(function, ranges, layout);
    for (k, v) in s.layout.offset.clone() { s.place.insert(k, v); }
    s
}

#[test]
fn imm_operand_for_const_low_word() {
    let f = fresh_fn("t");
    let s = mk(f);
    let v = Value::constant(MType::I32, 0x1234_5678);
    assert_eq!(s.operand_of(&v, 0), LOperand::Imm(imm(0x5678)));
    assert_eq!(s.operand_of(&v, 1), LOperand::Imm(imm(0x1234)));
}

#[test]
fn global_addr_operand_shape() {
    let f = fresh_fn("t");
    let s = mk(f);
    let v = Value::GlobalAddr("_g".to_string());
    let lo = s.operand_of(&v, 0);
    assert_eq!(lo, LOperand::Imm(Imm::new(".loword(_g)")));
    let hi = s.operand_of(&v, 1);
    assert_eq!(hi, LOperand::Imm(imm(snes::VARIABLE_BANK as i64)));
}

#[test]
fn global_addr_rom_hi_is_bank_byte_expr() {
    let f = fresh_fn("t");
    let mut s = mk(f);
    s.rom.insert("_rodata".to_string());
    let v = Value::GlobalAddr("_rodata".to_string());
    let hi = s.operand_of(&v, 1);
    assert_eq!(hi, LOperand::Imm(Imm::new("^_rodata")));
}

#[test]
fn ins_lda_dedup_when_a_holds() {
    let f = fresh_fn("t");
    let mut s = mk(f);
    let p = Mem::new(Width::Dp, FRAME, 0, Index::None, false);
    s.ins("lda", Some(LOperand::Mem(p.clone())));
    let before = s.out.unit.items.len();
    s.ins("lda", Some(LOperand::Mem(p.clone())));
    assert_eq!(s.out.unit.items.len(), before, "repeat lda should be skipped");
}

#[test]
fn ins_sep_cancels_held_rep_and_and() {
    let f = fresh_fn("t");
    let mut s = mk(f);
    s.ins("rep", Some(LOperand::Imm(width_imm())));
    s.ins("and", Some(LOperand::Imm(imm(0xFF))));
    s.ins("sep", Some(LOperand::Imm(width_imm())));
    // nothing emitted; held_rep and held_and both consumed (they were both held)
    assert_eq!(s.out.unit.items.len(), 0);
    assert!(!s.held_rep && !s.held_and);
}

#[test]
fn ins_sep_emits_when_only_held_and() {
    let f = fresh_fn("t");
    let mut s = mk(f);
    s.ins("and", Some(LOperand::Imm(imm(0xFF))));
    assert!(s.held_and && !s.held_rep);
    s.ins("sep", Some(LOperand::Imm(width_imm())));
    // only `sep` ends up in the LIR; the held AND falls off because SEP wipes A anyway.
    let mnems: Vec<&str> = s.out.unit.items.iter().filter_map(|i| match i {
        crate::lir::LItem::Instr(ii) => Some(ii.mnemonic.as_str()),
        _ => None,
    }).collect();
    assert_eq!(mnems, vec!["sep"]);
    assert!(s.m8);
}

#[test]
fn track_sta_sets_a_holds_for_trackable_place() {
    let f = fresh_fn("t");
    let mut s = mk(f);
    let p = Mem::new(Width::Dp, FRAME, 0, Index::None, false);
    s.ins("lda", Some(LOperand::Imm(imm(5))));
    s.ins("sta", Some(LOperand::Mem(p.clone())));
    assert!(s.a_holds.contains(&LOperand::Mem(p)));
}

#[test]
fn forget_place_drops_neighbouring_byte() {
    let f = fresh_fn("t");
    let mut s = mk(f);
    let p0 = Mem::new(Width::Dp, FRAME, 0, Index::None, false);
    let p1 = Mem::new(Width::Dp, FRAME, 1, Index::None, false);
    s.a_holds.add(LOperand::Mem(p0.clone()));
    s.forget_place(&LOperand::Mem(p1.clone()));
    assert!(!s.a_holds.contains(&LOperand::Mem(p0)));
}

#[test]
fn forget_place_through_pointer_drops_non_immediates() {
    let f = fresh_fn("t");
    let mut s = mk(f);
    let p0 = Mem::new(Width::Dp, FRAME, 0, Index::None, false);
    s.a_holds.add(LOperand::Imm(imm(1)));
    s.a_holds.add(LOperand::Mem(p0.clone()));
    // Indirect pointer store wipes places but keeps immediates.
    let via = Mem::new(Width::None, "dampf_ptr", 0, Index::Y, true);
    s.forget_place(&LOperand::Mem(via));
    assert!(s.a_holds.contains(&LOperand::Imm(imm(1))));
    assert!(!s.a_holds.contains(&LOperand::Mem(p0)));
}

#[test]
fn same_requires_matching_owner() {
    let m1 = LOperand::Mem(Mem::new(Width::Dp, FRAME, 0, Index::None, false));
    let m2 = LOperand::Mem(Mem::new(Width::Dp, FRAME, 0, Index::None, false).owned(
        Owner { key: "x".into(), incoming: false, word: 0 }
    ));
    // Equality ignores owner — but `same` requires owners match.
    assert_eq!(m1, m2);
    assert!(!same(Some(&m1), Some(&m2)));
}

#[test]
fn writes_any_place_detects_indirect_and_indexed_frame() {
    let via = LOperand::Mem(Mem::new(Width::None, "dampf_ptr", 0, Index::Y, true));
    let idx = LOperand::Mem(Mem::new(Width::Dp, FRAME, 0, Index::X, false));
    let direct = LOperand::Mem(Mem::new(Width::Dp, FRAME, 0, Index::None, false));
    assert!(writes_any_place(&via));
    assert!(writes_any_place(&idx));
    assert!(!writes_any_place(&direct));
}

#[test]
fn next_label_increments() {
    let f = fresh_fn("t");
    let mut s = mk(f);
    assert_eq!(s.next_label(), "@L0");
    assert_eq!(s.next_label(), "@L1");
}

#[test]
fn place_wipes_all_tracking_state() {
    let f = fresh_fn("t");
    let mut s = mk(f);
    s.a_holds.add(LOperand::Imm(imm(1)));
    s.x_holds = Some(LOperand::Imm(imm(2)));
    s.y_holds = Some(LOperand::Imm(imm(3)));
    s.ptr_p_val = Some(Value::Undef(MType::Ptr));
    s.m8 = true;
    s.last_transfer = true;
    s.nz_from_a = true;
    s.place("@L0");
    assert!(s.a_holds.ops.is_empty());
    assert!(s.x_holds.is_none());
    assert!(s.y_holds.is_none());
    assert!(s.ptr_p_val.is_none());
    assert!(!s.m8);
    assert!(!s.last_transfer);
    assert!(!s.nz_from_a);
}

#[test]
fn mask_result_i1_emits_and_1() {
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Cast(dampfr_mir::mir::CastKind::Zext), ty: MType::I1,
        ops: vec![Value::constant(MType::I8, 0)],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    s.mask_result(iid);
    let mnems: Vec<&str> = s.out.unit.items.iter().filter_map(|i| match i {
        crate::lir::LItem::Instr(ii) => Some(ii.mnemonic.as_str()),
        _ => None,
    }).collect();
    assert_eq!(mnems, vec!["and"]);
}

#[test]
fn result_forward_leaves_a_holding_dest() {
    // instr: %0 = const i16 42; marked forward.
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Bin(dampfr_mir::mir::BinOp::Add), ty: MType::I16,
        ops: vec![Value::constant(MType::I16, 1), Value::constant(MType::I16, 1)],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    s.forward.insert(iid);
    s.result(iid, 0);
    // Nothing emitted (no sta), A holds the dest.
    let mnems: Vec<&str> = s.out.unit.items.iter().filter_map(|i| match i {
        crate::lir::LItem::Instr(ii) => Some(ii.mnemonic.as_str()),
        _ => None,
    }).collect();
    assert_eq!(mnems, Vec::<&str>::new());
    assert!(!s.a_holds.ops.is_empty());
}

#[test]
fn selectionctx_arith_add_const() {
    // sanity that Selection implements SelectionCtx and ArithSelection sees it
    let mut f = fresh_fn("t");
    let x = Value::constant(MType::I16, 3);
    let y = Value::constant(MType::I16, 5);
    let iid = f.add(BlockId(0), Instr {
        op: Op::Bin(dampfr_mir::mir::BinOp::Add), ty: MType::I16,
        ops: vec![x, y], pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    arith::bin(&mut s, iid);
    let mnems: Vec<&str> = s.out.unit.items.iter().filter_map(|i| match i {
        crate::lir::LItem::Instr(ii) => Some(ii.mnemonic.as_str()),
        _ => None,
    }).collect();
    // clc / lda #$0003 / adc #$0005 / sta <dest>
    assert_eq!(mnems, vec!["clc", "lda", "adc", "sta"]);
}

#[test]
fn selection_fixed_rom_is_long() {
    let f = fresh_fn("t");
    let mut s = mk(f);
    s.rom.insert("_rodata".to_string());
    let m = s.fixed(&Value::GlobalAddr("_rodata".to_string()), 0).unwrap();
    assert_eq!(m.width, Width::Long);
}

#[test]
fn selection_fixed_data_bank_is_none() {
    let f = fresh_fn("t");
    let s = mk(f);
    let m = s.fixed(&Value::GlobalAddr("_g".to_string()), 0).unwrap();
    assert_eq!(m.width, Width::None);
}

#[test]
fn a_number_is_addressed_long() {
    // through the data bank ($7E) a hardware register's address reaches work RAM
    let s = mk(fresh_fn("t"));
    let register = Value::constant(MType::Ptr, 0x2100);
    assert_eq!(s.fixed(&register, 0).unwrap().text(), "f:$002100");
    assert_eq!(s.fixed(&register, 0x15).unwrap().text(), "f:$002115");
    assert_eq!(number_mem(0x80_4216).text(), "f:$804216");
}

#[test]
fn loop_of_a_shift_by_a_variable_has_a_bound() {
    // without it the function has no worst case, and Widths nothing to compare
    let mut f = fresh_fn("t");
    let (p, q) = (f.add_param("p".into(), MType::I16), f.add_param("q".into(), MType::I16));
    let shift = f.add(BlockId(0), Instr {
        op: Op::Bin(dampfr_mir::mir::BinOp::Shl), ty: MType::I16, ops: vec![Value::Param(p), Value::Param(q)], pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    crate::backend::arith_selection::shift(&mut s, shift);
    assert_eq!(s.out.loop_bounds.values().copied().collect::<Vec<_>>(), [16]);
}
