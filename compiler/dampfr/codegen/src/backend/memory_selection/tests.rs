use super::*;
use crate::backend::selection::ValueKey;
use crate::lir::{FRAME, LItem};
use dampfr_frontend::source::SourcePos;
use dampfr_mir::analysis::ranges::Ranges;
use dampfr_mir::mir::{BlockId, Function, Instr, MType, Op};
use crate::backend::frame_layout::FrameLayout;

fn pos() -> SourcePos {
    SourcePos::new(std::sync::Arc::new("t.c".to_string()), 1, 1)
}

fn fresh_fn(name: &str) -> Function {
    let mut f = Function::new(name.to_string(), MType::Void, Some(pos()));
    f.new_block(Some("entry"));
    f
}

fn mk(function: Function) -> Selection {
    let ranges = Ranges::analyze(&function);
    let layout = FrameLayout::new(&function, &ranges);
    let mut s = Selection::new(function, ranges, layout);
    for (k, v) in s.layout.offset.clone() {
        s.place.insert(k, v);
    }
    s
}

fn mnemonics(s: &Selection) -> Vec<String> {
    s.out.unit.items.iter().filter_map(|i| match i {
        LItem::Instr(ii) => Some(ii.mnemonic.to_string()),
        _ => None,
    }).collect()
}

fn operands(s: &Selection) -> Vec<Option<String>> {
    s.out.unit.items.iter().filter_map(|i| match i {
        LItem::Instr(ii) => Some(ii.operand.as_deref().map(str::to_string)),
        _ => None,
    }).collect()
}

// ---- is_fixed / fixed_at ------------------------------------

#[test]
fn is_fixed_true_for_global() {
    let f = fresh_fn("t");
    let s = mk(f);
    let a = Address { base: Value::GlobalAddr("_g".into()), offset: 0, index: None };
    assert!(is_fixed(&s, &a));
}

#[test]
fn fixed_at_global_no_index() {
    let f = fresh_fn("t");
    let mut s = mk(f);
    let a = Address { base: Value::GlobalAddr("_g".into()), offset: 0, index: None };
    let op = fixed_at(&mut s, &a, 0, "lda").unwrap();
    match op {
        LOperand::Mem(m) => {
            assert_eq!(m.base, "_g");
            assert_eq!(m.index, Index::None);
        }
        _ => panic!("expected Mem"),
    }
    // no ldx/ldy emitted
    assert!(mnemonics(&s).is_empty());
}

// ---- y_at ----------------------------------------------------

#[test]
fn y_at_no_index_loads_constant() {
    let f = fresh_fn("t");
    let mut s = mk(f);
    let a = Address { base: Value::GlobalAddr("_g".into()), offset: 10, index: None };
    y_at(&mut s, &a, 2);
    assert_eq!(mnemonics(&s), vec!["ldy"]);
    assert_eq!(operands(&s), vec![Some("#$000C".into())]);
}

#[test]
fn y_at_k_nonzero_emits_iny_iny_when_indexed() {
    let mut f = fresh_fn("t");
    // Make an index instr so `a.index` is not None.
    let iid = f.add(BlockId(0), Instr {
        op: Op::Cast(dampfr_mir::mir::CastKind::Zext), ty: MType::I16,
        ops: vec![Value::constant(MType::I8, 0)],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    let a = Address { base: Value::GlobalAddr("_g".into()), offset: 0, index: Some(Value::Instr(iid)) };
    y_at(&mut s, &a, 2);
    // iny iny — no ldy
    assert_eq!(mnemonics(&s), vec!["iny", "iny"]);
}

// ---- store -------------------------------------------------

#[test]
fn store_stz_zero_i16_direct() {
    // store i16 _g, 0 → stz _g
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Store { is_volatile: false }, ty: MType::Void,
        ops: vec![
            Value::GlobalAddr("_g".into()),
            Value::constant(MType::I16, 0),
        ],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    store(&mut s, iid);
    assert_eq!(mnemonics(&s), vec!["stz"]);
}

#[test]
fn store_i8_const_direct_wraps_sep_rep() {
    // store i8 _g, 7 → lda #$0007; sep #$20; sta _g; (rep #$20 held)
    // The trailing rep #$20 is held in Selection.held_rep and flushed on the next
    // non-rep/and instruction (Java's behaviour too).
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Store { is_volatile: false }, ty: MType::Void,
        ops: vec![
            Value::GlobalAddr("_g".into()),
            Value::constant(MType::I8, 7),
        ],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    store(&mut s, iid);
    assert_eq!(mnemonics(&s), vec!["lda", "sep", "sta"]);
    assert!(s.held_rep, "rep #$20 should be held after store");
}

#[test]
fn store_i8_const_zero_direct_uses_stz() {
    // store i8 _g, 0 → sep #$20; stz _g; (rep #$20 held — same reason as above)
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Store { is_volatile: false }, ty: MType::Void,
        ops: vec![
            Value::GlobalAddr("_g".into()),
            Value::constant(MType::I8, 0),
        ],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    store(&mut s, iid);
    assert_eq!(mnemonics(&s), vec!["sep", "stz"]);
    assert!(s.held_rep);
}

#[test]
fn store_i32_zero_emits_two_stz() {
    // store i32 _g, 0 → stz _g; stz _g+2
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Store { is_volatile: false }, ty: MType::Void,
        ops: vec![
            Value::GlobalAddr("_g".into()),
            Value::constant(MType::I32, 0),
        ],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    store(&mut s, iid);
    assert_eq!(mnemonics(&s), vec!["stz", "stz"]);
}

// ---- load --------------------------------------------------

#[test]
fn load_i8_direct_loads_then_masks_and_sta() {
    // %0 = load i8 _g — produces lda _g, and #$00FF (via mask_result for i8 forwarded),
    // sta <place>
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Load { is_volatile: false }, ty: MType::I8,
        ops: vec![Value::GlobalAddr("_g".into())],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    load(&mut s, iid);
    let m = mnemonics(&s);
    assert!(m.starts_with(&["lda".into()]), "got {:?}", m);
    assert!(m.contains(&"sta".into()), "got {:?}", m);
}

#[test]
fn load_i8_volatile_switches_a_width() {
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Load { is_volatile: true }, ty: MType::I8,
        ops: vec![Value::GlobalAddr("_g".into())],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    load(&mut s, iid);
    let m = mnemonics(&s);
    assert!(m.contains(&"sep".into()), "{:?}", m);
    assert!(m.contains(&"rep".into()), "{:?}", m);
}

// ---- via ---------------------------------------------------

#[test]
fn via_copies_pointer_into_dampf_ptr() {
    let mut f = fresh_fn("t");
    // Pretend a param of ptr type exists.
    let pid = f.add_param("p".into(), MType::Ptr);
    let iid = f.add(BlockId(0), Instr {
        op: Op::Load { is_volatile: false }, ty: MType::I16,
        ops: vec![Value::Param(pid)],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    // Force the param's place out of the direct page so via copies through dampf_ptr.
    s.place.insert(fl::FrameKey::Param(pid), 0x200);
    load(&mut s, iid);
    let m = mnemonics(&s);
    // pointer setup: lda (lo), sta dampf_ptr, lda (hi), sta dampf_ptr+2
    // then ldy #$0000, lda [dampf_ptr],y, sta <place>, and a second word read for i16.
    assert!(m.iter().any(|x| x == "sta"));
    assert!(m.iter().any(|x| x == "ldy"));
}

// ---- copy --------------------------------------------------

#[test]
fn copy_small_uses_pointer_loop() {
    let mut f = fresh_fn("t");
    let pid_src = f.add_param("src".into(), MType::Ptr);
    let pid_dst = f.add_param("dst".into(), MType::Ptr);
    let iid = f.add(BlockId(0), Instr {
        op: Op::Copy { size: 4 }, ty: MType::Void,
        ops: vec![Value::Param(pid_dst), Value::Param(pid_src)],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    s.place.insert(fl::FrameKey::Param(pid_src), 0x100);
    s.place.insert(fl::FrameKey::Param(pid_dst), 0x104);
    copy(&mut s, iid);
    let m = mnemonics(&s);
    // Should include a bpl loop (size=4, not MVN threshold).
    assert!(m.iter().any(|x| x == "bpl"), "{:?}", m);
    // Not MVN.
    assert!(!m.iter().any(|x| x == "mvn"), "{:?}", m);
}

#[test]
fn copy_large_between_globals_uses_mvn() {
    // copy 16 bytes between two globals: MVN wins.
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Copy { size: 16 }, ty: MType::Void,
        ops: vec![Value::GlobalAddr("_dst".into()), Value::GlobalAddr("_src".into())],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    copy(&mut s, iid);
    let m = mnemonics(&s);
    assert!(m.iter().any(|x| x == "mvn"), "{:?}", m);
}

#[test]
fn copy_out_of_rom_reads_the_bank_of_the_data() {
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Copy { size: 8 }, ty: MType::Void,
        ops: vec![Value::GlobalAddr("_dst".into()), Value::GlobalAddr("_table".into())],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    s.rom.insert("_table".into());
    copy(&mut s, iid);
    let at = mnemonics(&s).iter().position(|m| m == "mvn").expect("a block move");
    assert_eq!(operands(&s)[at].as_deref(), Some("#^_table,#$7E"));
}

#[test]
fn copy_records_loop_bound() {
    let mut f = fresh_fn("t");
    let pid_src = f.add_param("src".into(), MType::Ptr);
    let pid_dst = f.add_param("dst".into(), MType::Ptr);
    let iid = f.add(BlockId(0), Instr {
        op: Op::Copy { size: 6 }, ty: MType::Void,
        ops: vec![Value::Param(pid_dst), Value::Param(pid_src)],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    s.place.insert(fl::FrameKey::Param(pid_src), 0x100);
    s.place.insert(fl::FrameKey::Param(pid_dst), 0x104);
    copy(&mut s, iid);
    // size 6 → bound = 3.
    assert_eq!(s.out.loop_bounds.values().copied().collect::<Vec<_>>(), vec![3]);
}

// ---- bank_operand -----------------------------------------

#[test]
fn bank_operand_follows_ptradd_back_to_global() {
    let mut f = fresh_fn("t");
    let add = f.add(BlockId(0), Instr {
        op: Op::PtrAdd, ty: MType::Ptr,
        ops: vec![Value::GlobalAddr("_g".into()), Value::constant(MType::I16, 4)],
        pos: pos(), block: Some(BlockId(0)),
    });
    let s = mk(f);
    let b = bank_operand(&s, &Value::Instr(add));
    assert_eq!(b.as_deref(), Some("#$7E"));
}

#[test]
fn bank_operand_global_in_second_bank() {
    let f = fresh_fn("t");
    let mut s = mk(f);
    s.second_bank.insert("_sb".into());
    let b = bank_operand(&s, &Value::GlobalAddr("_sb".into()));
    assert_eq!(b.as_deref(), Some("#$7F"));
}

// ---- silence unused imports warning
#[allow(dead_code)]
fn _import_sanity() { let _ = ValueKey::of(&Value::Undef(MType::I8)); let _ = FRAME; }
