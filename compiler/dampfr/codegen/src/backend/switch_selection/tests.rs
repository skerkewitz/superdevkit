use super::*;

#[test]
fn chain_cycles_matches_java() {
    // 5*(n-1)/2 + 6, minus 3 when first is zero.
    assert!((chain_cycles(1, false) - 6.0).abs() < 1e-9);
    assert!((chain_cycles(2, false) - 8.5).abs() < 1e-9);
    assert!((chain_cycles(4, false) - 13.5).abs() < 1e-9);
    assert!((chain_cycles(4, true) - 10.5).abs() < 1e-9);
}

#[test]
fn table_for_offset_wins_when_no_check() {
    // 0..3 within the unsigned range 0..3: no checks, pure offset dispatch.
    let r = Range::new(0, 3);
    let t = table_for(0, 3, r, r, false);
    assert!(!t.subtract);
    assert!(!t.below);
    assert!(!t.above);
    assert_eq!(t.size, 4);
    assert_eq!(t.cycles, JUMP_CYCLES);
}

#[test]
fn table_for_subtract_when_lo_too_high() {
    // lo too close to the bank wrap → force subtract.
    let r = Range::new(0x4000, 0x4003);
    let t = table_for(0x4000, 0x4003, r, r, false);
    assert!(t.subtract);
    assert_eq!(t.size, 4);
}

#[test]
fn plan_small_n_returns_none() {
    assert_eq!(plan_cases(&[1], None, None), None);
}

#[test]
fn plan_returns_table_for_dense_cases() {
    // Eight consecutive cases from 0: a jump table is clearly cheaper.
    let cases: Vec<i32> = (0..8).collect();
    let r = Range::new(0, 7);
    let t = plan_cases(&cases, Some(r), Some(r));
    assert!(t.is_some(), "expected a table for 0..7");
    let t = t.unwrap();
    assert_eq!(t.lo, 0);
    assert_eq!(t.size, 8);
    assert!(!t.subtract);
}

#[test]
fn plan_spread_limit_blocks_sparse_cases() {
    // Three cases spread over a large range: `size > SPREAD * n` so no candidate stays.
    let cases = vec![0, 100, 1000];
    let r = Range::new(0, 1000);
    let t = plan_cases(&cases, Some(r), Some(r));
    assert!(t.is_none(), "sparse cases must fall back to chain");
}

#[test]
fn plan_zero_first_detected() {
    let cases = vec![0, 1, 2, 3, 4, 5];
    let r = Range::new(0, 5);
    let t = plan_cases(&cases, Some(r), Some(r)).unwrap();
    assert!(t.zero_first);
}

#[test]
fn check_of_a_table_branches_straight_to_default() {
    use crate::lir::passes::branch_relax;
    let mut f = dampfr_mir::mir::Function::new("f".to_string(), MType::Void, None);
    f.new_block(Some("entry"));
    let ranges = dampfr_mir::analysis::Ranges::analyze(&f);
    let mut sel = Selection::analyse(f, ranges);
    sel.out.open_proc("f");
    sel.place("b0");
    to_default(&mut sel, "bcs", "b1_default");
    sel.ins("tax", None);
    sel.place("b1_default");
    sel.ins("rtl", None);
    sel.out.close_proc();
    let mut lf = sel.out.into_function();
    branch_relax::run(&mut lf);
    let code: Vec<String> = lf.instrs().iter()
        .map(|i| format!("{} {}", i.mnemonic, i.operand.as_deref().unwrap_or(""))).collect();
    assert_eq!(code, ["bcs b1_default", "tax ", "rtl "]);
}
