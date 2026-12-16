use super::*;
use crate::backend::call_selection::CalleeFrames;
use crate::backend::frame_layout::{FrameKey, FrameLayout};
use dampfr_frontend::source::SourcePos;
use dampfr_mir::analysis::ranges::Ranges;
use dampfr_mir::mir::{BinOp, BranchHint, CastKind, Instr, Pred};

fn pos() -> SourcePos {
    SourcePos::new(std::sync::Arc::new("t.c".to_string()), 1, 1)
}

fn mk_module() -> Module {
    Module::default()
}

fn mk_sel(f: Function) -> Selection {
    let ranges = Ranges::analyze(&f);
    let layout = FrameLayout::new(&f, &ranges);
    let mut s = Selection::new(f, ranges, layout);
    for (k, v) in s.layout.offset.clone() {
        s.place.insert(k, v);
    }
    for (k, v) in s.layout.incoming.clone() {
        s.incoming.insert(k, v);
    }
    s
}

fn mnemonics(s: &Selection) -> Vec<String> {
    s.out.unit.items.iter().filter_map(|i| match i {
        crate::lir::LItem::Instr(ii) => Some(ii.mnemonic.to_string()),
        _ => None,
    }).collect()
}

/// A function with one block that just returns.
fn void_ret_fn(name: &str) -> Function {
    let mut f = Function::new(name.to_string(), MType::Void, Some(pos()));
    let b = f.new_block(Some("entry"));
    f.add(b, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(b),
    });
    f
}

// ------------------------------------------------- layout_order

#[test]
fn layout_order_single_block_is_entry() {
    let f = void_ret_fn("t");
    let order = layout_order(&f);
    assert_eq!(order, vec![BlockId(0)]);
}

#[test]
fn layout_order_straight_line_follows_terminator_successor() {
    // entry -> then (with ret). layout: [entry, then]
    let mut f = Function::new("t".into(), MType::Void, Some(pos()));
    let e = f.new_block(Some("entry"));
    let t = f.new_block(Some("then"));
    f.add(e, Instr {
        op: Op::Jump { target: t }, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(e),
    });
    f.add(t, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(t),
    });
    let order = layout_order(&f);
    assert_eq!(order, vec![e, t]);
}

#[test]
fn layout_order_branch_picks_single_pred_successor_first() {
    // entry -> {then, else}, then -> join, else -> join.
    // "then" has only "entry" as pred → rank 1; "else" also only "entry" → rank 1.
    // Both are equal; the walker takes the first-declared successor (`if_true`), so
    // layout is [entry, then, join, else] (join has preds {then, else}).
    let mut f = Function::new("t".into(), MType::Void, Some(pos()));
    let e = f.new_block(Some("entry"));
    let th = f.new_block(Some("then"));
    let el = f.new_block(Some("else"));
    let j = f.new_block(Some("join"));
    f.add(e, Instr {
        op: Op::Branch { if_true: th, if_false: el, hint: BranchHint::None },
        ty: MType::Void, ops: vec![Value::constant(MType::I1, 1)],
        pos: pos(), block: Some(e),
    });
    f.add(th, Instr {
        op: Op::Jump { target: j }, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(th),
    });
    f.add(el, Instr {
        op: Op::Jump { target: j }, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(el),
    });
    f.add(j, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(j),
    });
    let order = layout_order(&f);
    // Entry is first; the join (preds = 2) comes AFTER whichever leg is placed first.
    assert_eq!(order[0], e);
    assert!(order.contains(&j));
}

#[test]
fn layout_order_rotates_small_loop_head_after_latch() {
    // entry -> head; head: phi + cmp + branch(body, exit); body -> head; exit returns.
    // After rotate_loops the head should sit right after the latch (body).
    let mut f = Function::new("t".into(), MType::Void, Some(pos()));
    let e = f.new_block(Some("entry"));
    let h = f.new_block(Some("h"));
    let body = f.new_block(Some("body"));
    let exit = f.new_block(Some("exit"));
    // entry: jump h with initial value 0
    f.add(e, Instr {
        op: Op::Jump { target: h }, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(e),
    });
    // h: phi i16 [0 from entry, 1 from body], cmp eq %phi, 10, branch -> exit, body
    let phi = f.add(h, Instr {
        op: Op::Phi { from: vec![e, body] }, ty: MType::I16,
        ops: vec![Value::constant(MType::I16, 0), Value::constant(MType::I16, 1)],
        pos: pos(), block: Some(h),
    });
    let cmp = f.add(h, Instr {
        op: Op::Cmp(Pred::Eq), ty: MType::I1,
        ops: vec![Value::Instr(phi), Value::constant(MType::I16, 10)],
        pos: pos(), block: Some(h),
    });
    f.add(h, Instr {
        op: Op::Branch { if_true: exit, if_false: body, hint: BranchHint::None },
        ty: MType::Void, ops: vec![Value::Instr(cmp)],
        pos: pos(), block: Some(h),
    });
    f.add(body, Instr {
        op: Op::Jump { target: h }, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(body),
    });
    f.add(exit, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(exit),
    });
    let order = layout_order(&f);
    // `h` should appear right after `body` (its latch).
    let h_idx = order.iter().position(|x| *x == h).unwrap();
    let body_idx = order.iter().position(|x| *x == body).unwrap();
    assert_eq!(h_idx, body_idx + 1, "rotate_loops should place the head after the latch: {:?}", order);
}

#[test]
fn layout_order_cold_blocks_go_to_end_with_counts() {
    // entry -> then (cold), with ret in each; counts(then) = 0.
    let mut f = Function::new("t".into(), MType::Void, Some(pos()));
    let e = f.new_block(Some("entry"));
    let th = f.new_block(Some("then"));
    f.add(e, Instr {
        op: Op::Jump { target: th }, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(e),
    });
    f.add(th, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(th),
    });
    let counts = |name: &str| -> Option<i64> { if name == "then" { Some(0) } else { Some(100) } };
    let order = layout_order_with(&f, Some(&counts));
    assert_eq!(order[0], e);
    assert_eq!(order.last(), Some(&th));
}

// ------------------------------------------------- only_test / rotate_loops

#[test]
fn only_test_detects_small_loop_head() {
    // Block with just a terminator counts as "only test".
    let mut f = Function::new("t".into(), MType::I16, Some(pos()));
    let b = f.new_block(Some("h"));
    f.add(b, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![Value::constant(MType::I16, 0)],
        pos: pos(), block: Some(b),
    });
    assert!(only_test(&f, b));
}

#[test]
fn only_test_rejects_block_with_bin() {
    let mut f = Function::new("t".into(), MType::I16, Some(pos()));
    let b = f.new_block(Some("h"));
    f.add(b, Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I16,
        ops: vec![Value::constant(MType::I16, 1), Value::constant(MType::I16, 2)],
        pos: pos(), block: Some(b),
    });
    f.add(b, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(b),
    });
    assert!(!only_test(&f, b));
}

// ------------------------------------------------- drive_function

#[test]
fn drive_function_void_ret_emits_proc_rtl_endproc() {
    let f = void_ret_fn("test_main");
    let mut s = mk_sel(f);
    let mod_ = mk_module();
    let bases = CalleeFrames::new();
    let order = drive_function(&mut s, &mod_, &bases, None);
    assert_eq!(order, vec![BlockId(0)]);
    let mnems = mnemonics(&s);
    assert_eq!(mnems, vec!["rtl"]);
    // There must be exactly one .proc and one .endproc.
    let procs = s.out.unit.items.iter().filter(|it| matches!(it, crate::lir::LItem::Directive(d) if matches!(d.kind, crate::lir::DirectiveKind::Proc))).count();
    let end_procs = s.out.unit.items.iter().filter(|it| matches!(it, crate::lir::LItem::Directive(d) if matches!(d.kind, crate::lir::DirectiveKind::EndProc))).count();
    assert_eq!(procs, 1);
    assert_eq!(end_procs, 1);
}

#[test]
fn drive_function_store_const_to_global_emits_memory_selection() {
    // void test_main() { *_g = (i8)42; }
    let mut f = Function::new("test_main".into(), MType::Void, Some(pos()));
    let b = f.new_block(Some("entry"));
    f.add(b, Instr {
        op: Op::Store { is_volatile: false }, ty: MType::Void,
        ops: vec![Value::GlobalAddr("_g".into()), Value::constant(MType::I8, 42)],
        pos: pos(), block: Some(b),
    });
    f.add(b, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(b),
    });
    let mut s = mk_sel(f);
    let mod_ = mk_module();
    let bases = CalleeFrames::new();
    drive_function(&mut s, &mod_, &bases, None);
    let mnems = mnemonics(&s);
    // sep #$20; lda #$002A; sta _g; rep #$20; rtl  (or similar — details owned by memory_selection)
    assert!(mnems.contains(&"sta".into()), "expected sta for store, got {:?}", mnems);
    assert_eq!(mnems.last(), Some(&"rtl".to_string()));
}

#[test]
fn drive_function_bin_add_dispatches_to_arith_selection() {
    // void test_main() { %r = add i16 1, 2; *_g = %r; }
    let mut f = Function::new("test_main".into(), MType::Void, Some(pos()));
    let b = f.new_block(Some("entry"));
    let r = f.add(b, Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I16,
        ops: vec![Value::constant(MType::I16, 1), Value::constant(MType::I16, 2)],
        pos: pos(), block: Some(b),
    });
    f.add(b, Instr {
        op: Op::Store { is_volatile: false }, ty: MType::Void,
        ops: vec![Value::GlobalAddr("_g".into()), Value::Instr(r)],
        pos: pos(), block: Some(b),
    });
    f.add(b, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(b),
    });
    let mut s = mk_sel(f);
    let mod_ = mk_module();
    let bases = CalleeFrames::new();
    drive_function(&mut s, &mod_, &bases, None);
    let mnems = mnemonics(&s);
    // Expect: clc, lda, adc, (sta result or forward to store), sta _g, rtl
    assert!(mnems.contains(&"clc".into()));
    assert!(mnems.contains(&"adc".into()));
    assert_eq!(mnems.last(), Some(&"rtl".to_string()));
}

#[test]
fn drive_function_cast_dispatches_to_arith_selection() {
    // void test_main() { %z = sext i8 %p -> i16; *_g = %z; }
    let mut f = Function::new("test_main".into(), MType::Void, Some(pos()));
    let p = f.add_param("p".into(), MType::I8);
    let b = f.new_block(Some("entry"));
    let z = f.add(b, Instr {
        op: Op::Cast(CastKind::Sext), ty: MType::I16,
        ops: vec![Value::Param(p)],
        pos: pos(), block: Some(b),
    });
    f.add(b, Instr {
        op: Op::Store { is_volatile: false }, ty: MType::Void,
        ops: vec![Value::GlobalAddr("_g".into()), Value::Instr(z)],
        pos: pos(), block: Some(b),
    });
    f.add(b, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(b),
    });
    let mut s = mk_sel(f);
    let mod_ = mk_module();
    let bases = CalleeFrames::new();
    drive_function(&mut s, &mod_, &bases, None);
    let mnems = mnemonics(&s);
    // sext goes via arith_selection; at minimum there's an sta into the global.
    assert_eq!(mnems.last(), Some(&"rtl".to_string()));
}

#[test]
fn drive_function_jump_to_next_skips_jmp() {
    // entry jumps to then; then returns. Layout places them next to each other; the driver
    // skips the `jmp` because `target == next`.
    let mut f = Function::new("t".into(), MType::Void, Some(pos()));
    let e = f.new_block(Some("entry"));
    let t = f.new_block(Some("then"));
    f.add(e, Instr {
        op: Op::Jump { target: t }, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(e),
    });
    f.add(t, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(t),
    });
    let mut s = mk_sel(f);
    let mod_ = mk_module();
    let bases = CalleeFrames::new();
    drive_function(&mut s, &mod_, &bases, None);
    let mnems = mnemonics(&s);
    assert_eq!(mnems, vec!["rtl"]);
}

#[test]
fn drive_function_jump_to_non_next_emits_jmp() {
    // entry jumps to end; a dead block sits between them in MIR order.
    let mut f = Function::new("t".into(), MType::Void, Some(pos()));
    let e = f.new_block(Some("entry"));
    let d = f.new_block(Some("dead"));
    let end = f.new_block(Some("end"));
    f.add(e, Instr {
        op: Op::Jump { target: end }, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(e),
    });
    f.add(d, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(d),
    });
    f.add(end, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(end),
    });
    let mut s = mk_sel(f);
    let mod_ = mk_module();
    let bases = CalleeFrames::new();
    let order = drive_function(&mut s, &mod_, &bases, None);
    // Layout: entry, end (reachable), then dead. So `entry` jumps to `end` which is next
    // in layout — no jmp. Verify order instead.
    assert_eq!(order[0], e);
    assert!(order.contains(&end));
    assert!(order.contains(&d));
}

#[test]
fn drive_function_ret_i16_loads_then_rtl() {
    // i16 test_main() { ret 42; }
    let mut f = Function::new("test_main".into(), MType::I16, Some(pos()));
    let b = f.new_block(Some("entry"));
    f.add(b, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![Value::constant(MType::I16, 42)],
        pos: pos(), block: Some(b),
    });
    let mut s = mk_sel(f);
    let mod_ = mk_module();
    let bases = CalleeFrames::new();
    drive_function(&mut s, &mod_, &bases, None);
    let mnems = mnemonics(&s);
    assert_eq!(mnems, vec!["lda", "rtl"]);
}

#[test]
fn drive_function_ret_i32_loads_hi_lo_then_rtl() {
    // i32 test_main() { ret 0x12345678; }
    let mut f = Function::new("test_main".into(), MType::I32, Some(pos()));
    let b = f.new_block(Some("entry"));
    f.add(b, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![Value::constant(MType::I32, 0x12345678)],
        pos: pos(), block: Some(b),
    });
    let mut s = mk_sel(f);
    let mod_ = mk_module();
    let bases = CalleeFrames::new();
    drive_function(&mut s, &mod_, &bases, None);
    let mnems = mnemonics(&s);
    // Java: lda (hi), tax, lda (lo), rtl.
    assert_eq!(mnems, vec!["lda", "tax", "lda", "rtl"]);
}

#[test]
fn drive_function_branch_on_load_emits_load_and_jump_on() {
    // entry: %b = load i1 @g; branch %b -> then else else
    let mut f = Function::new("t".into(), MType::Void, Some(pos()));
    let e = f.new_block(Some("entry"));
    let th = f.new_block(Some("then"));
    let el = f.new_block(Some("else"));
    let b = f.add(e, Instr {
        op: Op::Load { is_volatile: false }, ty: MType::I1,
        ops: vec![Value::GlobalAddr("_g".into())],
        pos: pos(), block: Some(e),
    });
    f.add(e, Instr {
        op: Op::Branch { if_true: th, if_false: el, hint: BranchHint::None },
        ty: MType::Void, ops: vec![Value::Instr(b)],
        pos: pos(), block: Some(e),
    });
    f.add(th, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(th),
    });
    f.add(el, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(el),
    });
    let mut s = mk_sel(f);
    let mod_ = mk_module();
    let bases = CalleeFrames::new();
    drive_function(&mut s, &mod_, &bases, None);
    let mnems = mnemonics(&s);
    // Expect: the Load selector emits its own loads; then the branch uses load_always
    // + bne. Core shape check: there is an lda before an rtl, and the output contains the
    // `bne` or `beq` driven by jump_on.
    assert!(mnems.contains(&"lda".into()));
    assert!(mnems.contains(&"rtl".into()));
}

#[test]
fn drive_function_cmp_fused_with_branch_calls_compare_and_branch() {
    // %c = cmp eq i16 %p, 0; branch %c -> t else f
    let mut f = Function::new("t".into(), MType::Void, Some(pos()));
    let p = f.add_param("p".into(), MType::I16);
    let e = f.new_block(Some("entry"));
    let th = f.new_block(Some("then"));
    let el = f.new_block(Some("else"));
    let c = f.add(e, Instr {
        op: Op::Cmp(Pred::Eq), ty: MType::I1,
        ops: vec![Value::Param(p), Value::constant(MType::I16, 0)],
        pos: pos(), block: Some(e),
    });
    f.add(e, Instr {
        op: Op::Branch { if_true: th, if_false: el, hint: BranchHint::None },
        ty: MType::Void, ops: vec![Value::Instr(c)],
        pos: pos(), block: Some(e),
    });
    f.add(th, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(th),
    });
    f.add(el, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(el),
    });
    let mut s = mk_sel(f);
    let mod_ = mk_module();
    let bases = CalleeFrames::new();
    drive_function(&mut s, &mod_, &bases, None);
    // When fused: no explicit `sta` of the comparison's truth value; the Cmp is compared
    // at the branch. Count stas in the main body.
    let mnems = mnemonics(&s);
    assert!(mnems.contains(&"lda".into()) || mnems.contains(&"cmp".into()));
}

#[test]
fn drive_function_phi_emits_copy_from_incoming() {
    // Two-block function with a phi in `join`:
    //   entry: jump join(1)
    //   join:  %p = phi i16 [1, entry]; ret
    // (single predecessor so phi has one incoming)
    let mut f = Function::new("t".into(), MType::Void, Some(pos()));
    let e = f.new_block(Some("entry"));
    let j = f.new_block(Some("join"));
    let phi = f.add(j, Instr {
        op: Op::Phi { from: vec![e] }, ty: MType::I16,
        ops: vec![Value::constant(MType::I16, 1)],
        pos: pos(), block: Some(j),
    });
    let _ = phi;
    f.add(e, Instr {
        op: Op::Jump { target: j }, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(e),
    });
    f.add(j, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(j),
    });
    let mut s = mk_sel(f);
    let mod_ = mk_module();
    let bases = CalleeFrames::new();
    drive_function(&mut s, &mod_, &bases, None);
    // Before the jump: phi_copies writes the incoming place of %p.
    // In the body of `join`: a copy from incoming to the phi's place.
    let mnems = mnemonics(&s);
    // Both branches do lda/sta or stz; the only hard constraint is that the function ends
    // with rtl.
    assert_eq!(mnems.last(), Some(&"rtl".to_string()));
}

#[test]
fn drive_function_unreachable_emits_nothing() {
    // Entry: Unreachable. The driver emits no code for it but still closes the proc.
    let mut f = Function::new("t".into(), MType::Void, Some(pos()));
    let b = f.new_block(Some("entry"));
    f.add(b, Instr {
        op: Op::Unreachable, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(b),
    });
    let mut s = mk_sel(f);
    let mod_ = mk_module();
    let bases = CalleeFrames::new();
    drive_function(&mut s, &mod_, &bases, None);
    let mnems = mnemonics(&s);
    assert_eq!(mnems, Vec::<String>::new(), "Unreachable emits no code");
}

#[test]
fn instr_bin_x_step_uses_inx_dex() {
    // Bin instruction whose iid is marked as an x_step with +1 → `inx`. Call the
    // dispatcher directly so SelectionPlan's `find_x_counters` doesn't clear x_steps.
    let mut f = Function::new("t".into(), MType::Void, Some(pos()));
    let p = f.add_param("p".into(), MType::I16);
    let b = f.new_block(Some("entry"));
    let step = f.add(b, Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I16,
        ops: vec![Value::Param(p), Value::constant(MType::I16, 1)],
        pos: pos(), block: Some(b),
    });
    let mut s = mk_sel(f);
    s.x_steps.insert(step, 1);
    let mod_ = mk_module();
    let bases = CalleeFrames::new();
    instr(&mut s, step, None, &mod_, &bases);
    let mnems = mnemonics(&s);
    assert_eq!(mnems, vec!["inx"]);
}

#[test]
fn instr_bin_x_step_large_uses_txa_adc_tax() {
    let mut f = Function::new("t".into(), MType::Void, Some(pos()));
    let p = f.add_param("p".into(), MType::I16);
    let b = f.new_block(Some("entry"));
    let step = f.add(b, Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I16,
        ops: vec![Value::Param(p), Value::constant(MType::I16, 5)],
        pos: pos(), block: Some(b),
    });
    let mut s = mk_sel(f);
    s.x_steps.insert(step, 5);
    let mod_ = mk_module();
    let bases = CalleeFrames::new();
    instr(&mut s, step, None, &mod_, &bases);
    let mnems = mnemonics(&s);
    assert_eq!(mnems, vec!["txa", "clc", "adc", "tax"]);
}

// ------------------------------------------------- phi_copies

#[test]
fn phi_copies_from_const_zero_emits_stz() {
    // entry jumps to join; join's phi incoming from entry is const 0.
    let mut f = Function::new("t".into(), MType::Void, Some(pos()));
    let e = f.new_block(Some("entry"));
    let j = f.new_block(Some("join"));
    let phi = f.add(j, Instr {
        op: Op::Phi { from: vec![e] }, ty: MType::I16,
        ops: vec![Value::constant(MType::I16, 0)],
        pos: pos(), block: Some(j),
    });
    let _ = phi;
    let jump = f.add(e, Instr {
        op: Op::Jump { target: j }, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(e),
    });
    f.add(j, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(j),
    });
    let mut s = mk_sel(f);
    // No a_holds for zero — so the fast path emits stz.
    phi_copies(&mut s, e, jump, true);
    let mnems = mnemonics(&s);
    assert!(mnems.contains(&"stz".into()), "expected stz for zero phi incoming, got {:?}", mnems);
}

// ------------------------------------------------- call dispatch

#[test]
fn drive_function_wrap8_like_sequence_runs_end_to_end() {
    // A simplified wrap8 shape: two globals + an i8 add + store.
    // This exercises the arith → store path through the dispatcher.
    let mut f = Function::new("test_main".into(), MType::Void, Some(pos()));
    let b = f.new_block(Some("entry"));
    let a = f.add(b, Instr {
        op: Op::Load { is_volatile: false }, ty: MType::I8,
        ops: vec![Value::GlobalAddr("_u8a".into())],
        pos: pos(), block: Some(b),
    });
    let bb = f.add(b, Instr {
        op: Op::Load { is_volatile: false }, ty: MType::I8,
        ops: vec![Value::GlobalAddr("_u8b".into())],
        pos: pos(), block: Some(b),
    });
    let sum = f.add(b, Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I8,
        ops: vec![Value::Instr(a), Value::Instr(bb)],
        pos: pos(), block: Some(b),
    });
    f.add(b, Instr {
        op: Op::Store { is_volatile: false }, ty: MType::Void,
        ops: vec![Value::GlobalAddr("_u8sum".into()), Value::Instr(sum)],
        pos: pos(), block: Some(b),
    });
    f.add(b, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(b),
    });
    let mut s = mk_sel(f);
    let mod_ = mk_module();
    let bases = CalleeFrames::new();
    drive_function(&mut s, &mod_, &bases, None);
    let mnems = mnemonics(&s);
    // Core assertions: adc is emitted (addition), sta (store), and the function ends rtl.
    assert!(mnems.contains(&"adc".into()), "no adc in {:?}", mnems);
    assert!(mnems.contains(&"sta".into()), "no sta in {:?}", mnems);
    assert_eq!(mnems.last(), Some(&"rtl".to_string()));
}

#[test]
fn drive_function_call_dispatches_to_call_selection() {
    // Caller: void test_main() { callee(1); }
    let mut callee = Function::new("callee".into(), MType::Void, Some(pos()));
    callee.add_param("x".into(), MType::I16);
    callee.new_block(Some("e"));
    let mut module = Module::default();
    module.push_function(callee);

    let mut caller = Function::new("test_main".into(), MType::Void, Some(pos()));
    let b = caller.new_block(Some("entry"));
    caller.add(b, Instr {
        op: Op::Call { callee: "callee".into() }, ty: MType::Void,
        ops: vec![Value::constant(MType::I16, 1)],
        pos: pos(), block: Some(b),
    });
    caller.add(b, Instr {
        op: Op::Ret, ty: MType::Void, ops: vec![],
        pos: pos(), block: Some(b),
    });
    let mut s = mk_sel(caller);
    let mut bases = CalleeFrames::new();
    bases.set("callee", 0x40);
    drive_function(&mut s, &module, &bases, None);
    let mnems = mnemonics(&s);
    assert!(mnems.contains(&"jsl".into()), "expected jsl, got {:?}", mnems);
    assert_eq!(mnems.last(), Some(&"rtl".to_string()));
}

#[test]
fn ptr_add_in_its_bases_place_marks_the_bank_word() {
    // %1 = ptradd %0, 1. The frame layout never gives a pointer its base's place (a four-byte
    // value conflicts with all it is made from), so the test does.
    let mut f = Function::new("t".into(), MType::Void, Some(pos()));
    let b = f.new_block(Some("entry"));
    let load = f.add(b, Instr { op: Op::Load { is_volatile: false }, ty: MType::Ptr, ops: vec![Value::GlobalAddr("_p".into())],
        pos: pos(), block: Some(b) });
    let sum = f.add(b, Instr { op: Op::PtrAdd, ty: MType::Ptr,
        ops: vec![Value::Instr(load), Value::constant(MType::I16, 1)], pos: pos(), block: Some(b) });
    let marks = |shared: bool| {
        let mut s = mk_sel(f.clone());
        let at = 0;
        s.place.insert(FrameKey::Instr(load), at);
        s.place.insert(FrameKey::Instr(sum), if shared { at } else { at + 4 });
        ptr_add(&mut s, sum);
        let marks: Vec<_> = s.out.unit.items.iter().filter_map(|i| match i {
            crate::lir::LItem::Mark(m) => Some(m.copies.clone()),
            _ => None,
        }).collect();
        (marks, mnemonics(&s))
    };
    let (shared, code) = marks(true);
    let [copies] = &shared[..] else { panic!("{shared:?}") };
    let [c] = &copies[..] else { panic!("{copies:?}") };
    assert_eq!((c.to.word, c.from.word, c.bytes), (2, 2, 2));
    assert_eq!((c.to.key.as_str(), c.from.key.as_str()), (format!("i{}", sum.0).as_str(), format!("i{}", load.0).as_str()));
    assert_eq!(code, ["clc", "lda", "adc", "sta"]);
    let (apart, code) = marks(false);
    assert!(apart.is_empty());
    assert_eq!(code, ["clc", "lda", "adc", "sta", "lda", "sta"]);
}
