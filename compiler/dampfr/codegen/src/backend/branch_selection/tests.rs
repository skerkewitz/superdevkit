use super::*;
use crate::backend::frame_layout::FrameLayout;
use dampfr_frontend::source::SourcePos;
use dampfr_mir::analysis::ranges::Ranges;
use dampfr_mir::mir::{BlockId, Instr};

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
        crate::lir::LItem::Instr(ii) => Some(ii.mnemonic.to_string()),
        _ => None,
    }).collect()
}

// ---- signed_pred / inverse ----

#[test]
fn signed_pred_detects_signed() {
    assert!(is_signed_pred(Pred::Slt));
    assert!(is_signed_pred(Pred::Sge));
    assert!(!is_signed_pred(Pred::Ult));
    assert!(!is_signed_pred(Pred::Eq));
}

#[test]
fn inverse_swaps_branches() {
    assert_eq!(inverse("bcc"), "bcs");
    assert_eq!(inverse("bne"), "beq");
    assert_eq!(inverse("bmi"), "bpl");
}

// ---- has_signed_compare ----

#[test]
fn has_signed_compare_finds_slt_i16() {
    let mut f = fresh_fn("t");
    f.add(BlockId(0), Instr {
        op: Op::Cmp(Pred::Slt), ty: MType::I1,
        ops: vec![
            Value::constant(MType::I16, 1),
            Value::constant(MType::I16, 2),
        ],
        pos: pos(), block: Some(BlockId(0)),
    });
    assert!(has_signed_compare(&f));
}

#[test]
fn has_signed_compare_rejects_i8() {
    let mut f = fresh_fn("t");
    f.add(BlockId(0), Instr {
        op: Op::Cmp(Pred::Slt), ty: MType::I1,
        ops: vec![
            Value::constant(MType::I8, 1),
            Value::constant(MType::I8, 2),
        ],
        pos: pos(), block: Some(BlockId(0)),
    });
    assert!(!has_signed_compare(&f));
}

// ---- jump_to ----

#[test]
fn jump_to_emits_jmp_with_block_label() {
    let mut f = fresh_fn("t");
    let b2 = f.new_block(Some("tgt"));
    let mut s = mk(f);
    jump_to(&mut s, b2);
    assert_eq!(mnemonics(&s), vec!["jmp"]);
}

// ---- cmp (truth value) ----

#[test]
fn cmp_eq_emits_differ_done_pattern() {
    // %0 = cmp eq i16, k, k2 — eq branch: eqFlags then bne differ; lda #1; bra done;
    // differ: lda #0; done: result -> sta
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Cmp(Pred::Eq), ty: MType::I1,
        ops: vec![
            Value::constant(MType::I16, 5),
            Value::constant(MType::I16, 6),
        ],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    cmp(&mut s, iid);
    let m = mnemonics(&s);
    // lda(k), cmp(k2), bne(differ), lda(#$0001), bra(done), lda(#$0000), sta
    assert!(m.contains(&"bne".into()), "{:?}", m);
    assert!(m.contains(&"bra".into()), "{:?}", m);
    assert!(m.contains(&"sta".into()), "{:?}", m);
}

#[test]
fn cmp_ult_sets_carry_and_rotates() {
    // %0 = cmp ult i16, x, y — no bias, rol a, result = C (x < y → C=0 → eor 1)
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Cmp(Pred::Ult), ty: MType::I1,
        ops: vec![
            Value::constant(MType::I16, 5),
            Value::constant(MType::I16, 6),
        ],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    cmp(&mut s, iid);
    let m = mnemonics(&s);
    assert!(m.contains(&"rol".into()), "{:?}", m);
    // ULT is a "wantLess" compare, so eor #1 is emitted.
    assert!(m.contains(&"eor".into()), "{:?}", m);
}

#[test]
fn cmp_uge_sets_carry_no_eor() {
    // %0 = cmp uge i16, x, y — wantLess == false → no eor
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Cmp(Pred::Uge), ty: MType::I1,
        ops: vec![
            Value::constant(MType::I16, 5),
            Value::constant(MType::I16, 6),
        ],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    cmp(&mut s, iid);
    let m = mnemonics(&s);
    assert!(m.contains(&"rol".into()), "{:?}", m);
    assert!(!m.iter().any(|x| x == "eor"), "{:?}", m);
}

// ---- eq_flags ----

#[test]
fn eq_flags_const_zero_uses_flags_of() {
    // cmp eq i16, x, 0 — y's low word is 0 → flagsOf path, not lda+cmp.
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Cmp(Pred::Eq), ty: MType::I1,
        ops: vec![
            Value::constant(MType::I16, 5),
            Value::constant(MType::I16, 0),
        ],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    eq_flags(&mut s, iid, None);
    let m = mnemonics(&s);
    // flags_of on a constant goes through load_always (since a_holds doesn't match a const).
    assert!(m.contains(&"lda".into()), "{:?}", m);
    assert!(!m.iter().any(|x| x == "cmp"), "unexpected cmp with 0-const: {:?}", m);
}

// ---- carry_flags ----

#[test]
fn carry_flags_ult_i16_emits_lda_cmp() {
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Cmp(Pred::Ult), ty: MType::I16,
        ops: vec![
            Value::constant(MType::I16, 5),
            Value::constant(MType::I16, 6),
        ],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    let taken = carry_flags(&mut s, iid);
    assert_eq!(taken, "bcc");
    let m = mnemonics(&s);
    assert!(m.contains(&"lda".into()));
    assert!(m.contains(&"cmp".into()));
}

#[test]
fn carry_flags_i32_emits_lda_cmp_lda_sbc() {
    // i32 compare: n=2 → lda x[0]; cmp y[0]; lda x[1]; sbc y[1]
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Cmp(Pred::Uge), ty: MType::I32,
        ops: vec![
            Value::constant(MType::I32, 0x10000),
            Value::constant(MType::I32, 1),
        ],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    let taken = carry_flags(&mut s, iid);
    assert_eq!(taken, "bcs");
    let m = mnemonics(&s);
    assert_eq!(m, vec!["lda", "cmp", "lda", "sbc"]);
}

#[test]
fn carry_flags_slt_i8_biases_const_y() {
    // signed i8 — bias = 0x80. x < y → bcc.
    let mut f = fresh_fn("t");
    let iid = f.add(BlockId(0), Instr {
        op: Op::Cmp(Pred::Slt), ty: MType::I1,
        ops: vec![
            Value::constant(MType::I8, 5),
            Value::constant(MType::I8, 6),
        ],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    let taken = carry_flags(&mut s, iid);
    assert_eq!(taken, "bcc");
    let m = mnemonics(&s);
    assert!(m.contains(&"lda".into()));
    assert!(m.contains(&"eor".into()), "expected biased eor for signed i8 compare: {:?}", m);
    assert!(m.contains(&"cmp".into()));
}

// ---- compare_and_branch ----

#[test]
fn compare_and_branch_slt_vs_zero_i16_uses_bmi() {
    // SLT against 0 on i16 — the special shortcut uses flags_of (load a) + bmi.
    let mut f = fresh_fn("t");
    let b1 = BlockId(0);
    let t = f.new_block(Some("t"));
    let e = f.new_block(Some("e"));
    let next = f.new_block(Some("n"));
    let iid = f.add(b1, Instr {
        op: Op::Cmp(Pred::Slt), ty: MType::I1,
        ops: vec![
            Value::constant(MType::I16, 5),
            Value::constant(MType::I16, 0),
        ],
        pos: pos(), block: Some(b1),
    });
    let mut s = mk(f);
    compare_and_branch(&mut s, iid, t, e, next);
    let m = mnemonics(&s);
    // bmi (over a jmp-to-e) + jmp e + jmp t when t != next
    assert!(m.iter().any(|x| x == "bmi"), "{:?}", m);
    assert!(m.iter().any(|x| x == "jmp"), "{:?}", m);
}

#[test]
fn compare_and_branch_eq_i16_const_falls_through_true() {
    // branch next == if_true: emit beq over jmp(if_false), one jmp (to if_false), the
    // if_true path falls through.
    let mut f = fresh_fn("t");
    let b1 = BlockId(0);
    let t = f.new_block(Some("t"));
    let e = f.new_block(Some("e"));
    let iid = f.add(b1, Instr {
        op: Op::Cmp(Pred::Eq), ty: MType::I1,
        ops: vec![
            Value::constant(MType::I16, 5),
            Value::constant(MType::I16, 6),
        ],
        pos: pos(), block: Some(b1),
    });
    let mut s = mk(f);
    compare_and_branch(&mut s, iid, t, e, t);
    let m = mnemonics(&s);
    assert!(m.iter().any(|x| x == "beq"), "{:?}", m);
    assert_eq!(m.iter().filter(|x| *x == "jmp").count(), 1,
        "expected exactly one jmp when if_true is next: {:?}", m);
}

// ---- signed_value / by_subtraction ----

#[test]
fn signed_value_emits_asl_lda_rol_pattern() {
    // 16-bit SLT of variables: by_subtraction fires if ranges say no overflow; without
    // ranges info we fall back to V handling: bvc(done); eor $8000; done:; asl a; lda #0; rol a
    let mut f = fresh_fn("t");
    let pid_x = f.add_param("x".into(), MType::I16);
    let pid_y = f.add_param("y".into(), MType::I16);
    let iid = f.add(BlockId(0), Instr {
        op: Op::Cmp(Pred::Slt), ty: MType::I1,
        ops: vec![Value::Param(pid_x), Value::Param(pid_y)],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(f);
    signed_value(&mut s, iid);
    let m = mnemonics(&s);
    // Must contain asl, lda #0, rol at the tail.
    let last3: Vec<&str> = m.iter().rev().take(3).map(|s| s.as_str()).collect();
    assert_eq!(last3, vec!["rol", "lda", "asl"], "{:?}", m);
}

// ---- selection ctx wiring ----

#[test]
fn branch_difference_delegates() {
    // Just checks the public wiring through the free function is callable.
    let mut f = fresh_fn("t");
    let pid_x = f.add_param("x".into(), MType::I16);
    let pid_y = f.add_param("y".into(), MType::I16);
    let mut s = mk(f);
    // Give the params places so operand_of succeeds.
    s.place.insert(crate::backend::frame_layout::FrameKey::Param(pid_x), 0);
    s.place.insert(crate::backend::frame_layout::FrameKey::Param(pid_y), 2);
    branch_difference(&mut s, &Value::Param(pid_x), &Value::Param(pid_y));
    let m = mnemonics(&s);
    // lda x; sec; sbc y
    assert_eq!(m, vec!["lda", "sec", "sbc"]);
}
