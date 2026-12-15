//! Pass unit tests. Each pass is exercised on hand-authored MIR text: parse the input, run
//! the pass, verify the result, and check structural properties. Pass idempotency (running
//! the pass twice yields the same text) is also asserted where the pass should reach a fixed
//! point.

use dampfr_mir::mir::*;
use dampfr_mir::{parser, verifier};

fn parse(text: &str) -> Module {
    parser::parse(text)
}

fn verify(m: &Module) {
    let errors = verifier::check(m);
    assert!(errors.is_empty(), "verifier errors: {:#?}", errors);
}

/// Count instructions matching `pred` across every block of every function.
fn count_instrs(m: &Module, pred: impl Fn(&Instr) -> bool) -> usize {
    m.functions
        .iter()
        .flat_map(|f| f.blocks.iter().flat_map(|b| b.instrs.iter().map(|iid| &f.nodes[iid.0])))
        .filter(|i| pred(i))
        .count()
}

// =================================================================================
// SinkCompares
// =================================================================================

#[test]
fn sink_compares_copies_cmp_before_branch() {
    // A compare in `entry` whose branch sits in `mid`. SinkCompares emits a copy of the
    // compare just before the br in `mid`; the original dies in DCE.
    let input = "\
func @f(i16 %x) -> void {
entry:
    %0 = cmp slt i16 %x, 0
    jump mid
mid:
    br %0, yes, no
yes:
    ret
no:
    ret
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::sink_compares::run(&mut m.functions[0]);
    assert!(changed);
    verify(&m);
    // There is still exactly one cmp instruction, now inside `mid`.
    let f = &m.functions[0];
    let mid = f.blocks.iter().position(|b| b.name == "mid").unwrap();
    let cmps_in_mid = f.blocks[mid].instrs.iter().filter(|iid|
        matches!(f.nodes[iid.0].op, Op::Cmp(_))).count();
    assert_eq!(cmps_in_mid, 1);
    // The branch's condition is the cmp in `mid`, not one from another block.
    let tid = f.terminator(BlockId(mid)).unwrap();
    let cond = match &f.nodes[tid.0].ops[0] {
        Value::Instr(i) => *i,
        _ => panic!("branch condition should be an instr value"),
    };
    assert_eq!(f.nodes[cond.0].block, Some(BlockId(mid)));
    // Idempotency.
    let twice = dampfr_mir::passes::sink_compares::run(&mut m.functions[0]);
    assert!(!twice);
}

#[test]
fn sink_compares_noop_when_cmp_already_local() {
    let input = "\
func @g(i16 %x) -> void {
entry:
    %0 = cmp slt i16 %x, 0
    br %0, yes, no
yes:
    ret
no:
    ret
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::sink_compares::run(&mut m.functions[0]);
    assert!(!changed);
    verify(&m);
}

#[test]
fn sink_compares_handles_multiple_branches() {
    let input = "\
func @m(i16 %x) -> void {
entry:
    %0 = cmp slt i16 %x, 0
    %1 = cmp eq i16 %x, 0
    jump a
a:
    br %0, b, c
b:
    br %1, c, d
c:
    ret
d:
    ret
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::sink_compares::run(&mut m.functions[0]);
    assert!(changed);
    verify(&m);
    // Each branching block should now hold its own compare.
    let f = &m.functions[0];
    for name in ["a", "b"] {
        let bi = f.blocks.iter().position(|b| b.name == name).unwrap();
        let cmps = f.blocks[bi].instrs.iter().filter(|iid|
            matches!(f.nodes[iid.0].op, Op::Cmp(_))).count();
        assert_eq!(cmps, 1, "block {name} should carry its own cmp");
    }
}

// =================================================================================
// Returns
// =================================================================================

#[test]
fn returns_duplicates_return_phi_block() {
    // Two predecessors jump to a shared "retblock" that phis the return value. After
    // Returns::duplicate, each pred returns its own value and the shared block goes.
    let input = "\
func @h(i1 %cond) -> i16 {
entry:
    br %cond, left, right
left:
    jump retblock
right:
    jump retblock
retblock:
    %0 = phi i16 [left, 1], [right, 2]
    ret i16 %0
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::returns::duplicate(&mut m.functions[0]);
    assert!(changed);
    verify(&m);
    // `retblock` is gone; each former predecessor returns its constant.
    let f = &m.functions[0];
    assert!(f.blocks.iter().all(|b| b.name != "retblock"));
    let rets = count_instrs(&m, |i| matches!(i.op, Op::Ret));
    assert_eq!(rets, 2);
    // The two retained Ret constants are 1 and 2 (any order).
    let mut consts: Vec<i64> = Vec::new();
    for b in &f.blocks {
        for iid in &b.instrs {
            if matches!(f.nodes[iid.0].op, Op::Ret) {
                if let Some(Value::Const { bits, .. }) = f.nodes[iid.0].ops.first() {
                    consts.push(*bits);
                }
            }
        }
    }
    consts.sort();
    assert_eq!(consts, vec![1, 2]);
    // Idempotent.
    let again = dampfr_mir::passes::returns::duplicate(&mut m.functions[0]);
    assert!(!again);
}

#[test]
fn returns_noop_when_block_has_more_than_phi_ret() {
    let input = "\
func @k(i16 %x) -> i16 {
entry:
    jump tail
tail:
    %0 = phi i16 [entry, %x]
    %1 = add i16 %0, 1
    ret i16 %1
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::returns::duplicate(&mut m.functions[0]);
    assert!(!changed);
    verify(&m);
}

// =================================================================================
// StrengthReduce
// =================================================================================

#[test]
fn strength_reduce_udiv_by_power_of_two_to_lshr() {
    let input = "\
func @d(i16 %x) -> i16 {
entry:
    %0 = udiv i16 %x, 8
    ret i16 %0
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::strength_reduce::run(&mut m.functions[0]);
    assert!(changed);
    dampfr_mir::dead_code::run(&mut m.functions[0]);
    verify(&m);
    // Any udiv has gone.
    let udivs = count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Udiv)));
    assert_eq!(udivs, 0);
    let lshrs = count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Lshr)));
    assert_eq!(lshrs, 1);
}

#[test]
fn strength_reduce_urem_by_power_of_two_to_and() {
    let input = "\
func @r(i16 %x) -> i16 {
entry:
    %0 = urem i16 %x, 8
    ret i16 %0
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::strength_reduce::run(&mut m.functions[0]);
    assert!(changed);
    dampfr_mir::dead_code::run(&mut m.functions[0]);
    verify(&m);
    assert_eq!(count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Urem))), 0);
    assert_eq!(count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::And))), 1);
}

#[test]
fn strength_reduce_sdiv_adds_rounding_bias() {
    let input = "\
func @sd(i32 %x) -> i32 {
entry:
    %0 = sdiv i32 %x, 4
    ret i32 %0
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::strength_reduce::run(&mut m.functions[0]);
    assert!(changed);
    dampfr_mir::dead_code::run(&mut m.functions[0]);
    verify(&m);
    assert_eq!(count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Sdiv))), 0);
    // Expect one ashr + one bias composition (ashr+lshr+add) → ashr count >= 2.
    let ashrs = count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Ashr)));
    assert!(ashrs >= 2, "got {ashrs} ashrs");
}

#[test]
fn strength_reduce_mul_by_small_constant() {
    // 10 = 8 + 2 → two SHLs + one ADD (two NAF digits).
    let input = "\
func @mul(i32 %x) -> i32 {
entry:
    %0 = mul i32 %x, 10
    ret i32 %0
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::strength_reduce::run(&mut m.functions[0]);
    assert!(changed);
    dampfr_mir::dead_code::run(&mut m.functions[0]);
    verify(&m);
    assert_eq!(count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Mul))), 0);
    let shls = count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Shl)));
    assert_eq!(shls, 2);
}

#[test]
fn strength_reduce_mul_by_too_many_digits_untouched() {
    // 0b10101011 = 171 has 5 NAF digits (>4) → leave as runtime mul.
    let input = "\
func @mul(i32 %x) -> i32 {
entry:
    %0 = mul i32 %x, 171
    ret i32 %0
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::strength_reduce::run(&mut m.functions[0]);
    assert!(!changed);
    verify(&m);
    assert_eq!(count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Mul))), 1);
}

#[test]
fn strength_reduce_mul_i16_untouched() {
    // Only 32-bit mul is reduced — 8/16-bit stay (generator handles those in A).
    let input = "\
func @mul(i16 %x) -> i16 {
entry:
    %0 = mul i16 %x, 4
    ret i16 %0
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::strength_reduce::run(&mut m.functions[0]);
    assert!(!changed);
    verify(&m);
    assert_eq!(count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Mul))), 1);
}

#[test]
fn naf_digit_count_matches_java() {
    // Spot-check a few constants against the hand-counted NAF digit count.
    assert_eq!(dampfr_mir::passes::strength_reduce::naf(10, 32).len(), 2);   // 8 + 2
    assert_eq!(dampfr_mir::passes::strength_reduce::naf(7, 32).len(), 2);    // 8 - 1
    assert_eq!(dampfr_mir::passes::strength_reduce::naf(15, 32).len(), 2);   // 16 - 1
    assert_eq!(dampfr_mir::passes::strength_reduce::naf(5, 32).len(), 2);    // 4 + 1
    assert_eq!(dampfr_mir::passes::strength_reduce::naf(1, 32).len(), 1);
    assert_eq!(dampfr_mir::passes::strength_reduce::naf(0, 32).len(), 0);
}

// =================================================================================
// SplitWords
// =================================================================================

#[test]
fn split_words_splits_load_xor_store() {
    // Load two i32 globals, XOR them, store the result. Candidate web is {load_a, load_b,
    // xor}; store and the xor's users force the shape.
    let input = "\
global @a : 4
global @b : 4
global @r : 4

func @f() -> void {
entry:
    %0 = load i32 @a
    %1 = load i32 @b
    %2 = xor i32 %0, %1
    store i32 @r, %2
    ret
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::split_words::run(&mut m.functions[0]);
    assert!(changed);
    verify(&m);
    // No 32-bit load, xor or store remains.
    let i32_loads = count_instrs(&m, |i| matches!(i.op, Op::Load { .. }) && i.ty == MType::I32);
    assert_eq!(i32_loads, 0);
    let i32_xors = count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Xor)) && i.ty == MType::I32);
    assert_eq!(i32_xors, 0);
    // Four 16-bit loads: lo(a), hi(a), lo(b), hi(b).
    let i16_loads = count_instrs(&m, |i| matches!(i.op, Op::Load { .. }) && i.ty == MType::I16);
    assert_eq!(i16_loads, 4);
    // Two 16-bit XORs and two 16-bit stores.
    let i16_xors = count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Xor)) && i.ty == MType::I16);
    assert_eq!(i16_xors, 2);
    let stores = count_instrs(&m, |i| matches!(i.op, Op::Store { .. }));
    assert_eq!(stores, 2);
}

#[test]
fn split_words_leaves_add_alone() {
    // ADD carries between halves — SplitWords must NOT touch it.
    let input = "\
global @a : 4
global @b : 4
global @r : 4

func @f() -> void {
entry:
    %0 = load i32 @a
    %1 = load i32 @b
    %2 = add i32 %0, %1
    store i32 @r, %2
    ret
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::split_words::run(&mut m.functions[0]);
    assert!(!changed);
    verify(&m);
    // All 32-bit ops are intact.
    assert_eq!(count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Add)) && i.ty == MType::I32), 1);
    assert_eq!(count_instrs(&m, |i| matches!(i.op, Op::Load { .. }) && i.ty == MType::I32), 2);
}

#[test]
fn split_words_lshr_16_extracts_high_half() {
    // The web is {load, xor}; a `lshr 16` reader is OK for SplitWords (it asks for the high
    // half). After the pass, the lshr is replaced by a zext of the hi half.
    let input = "\
global @a : 4
global @b : 4
global @r : 4

func @f() -> void {
entry:
    %0 = load i32 @a
    %1 = load i32 @b
    %2 = xor i32 %0, %1
    %3 = lshr i32 %2, 16
    store i32 @r, %3
    ret
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::split_words::run(&mut m.functions[0]);
    assert!(changed);
    verify(&m);
    // No i32 xor or lshr remains.
    assert_eq!(count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Xor)) && i.ty == MType::I32), 0);
    assert_eq!(count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Lshr)) && i.ty == MType::I32), 0);
    // A zext of i16 to i32 for the high-half extraction.
    assert!(count_instrs(&m, |i| matches!(i.op, Op::Cast(CastKind::Zext)) && i.ty == MType::I32) >= 1);
}

// =================================================================================
// Simplify
// =================================================================================

#[test]
fn simplify_folds_constants() {
    let input = "\
global @r : 2
func @f() -> void {
entry:
    %0 = add i16 1, 2
    store i16 @r, %0
    ret
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::simplify::run(&mut m.functions[0]);
    assert!(changed);
    verify(&m);
    dampfr_mir::dead_code::run(&mut m.functions[0]);
    // No add remains; store writes constant 3.
    assert_eq!(count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Add))), 0);
    let f = &m.functions[0];
    // Find the store and check its stored value.
    for b in &f.blocks {
        for iid in &b.instrs {
            if matches!(f.nodes[iid.0].op, Op::Store { .. }) {
                if let Value::Const { bits, .. } = &f.nodes[iid.0].ops[1] {
                    assert_eq!(*bits, 3);
                    return;
                }
            }
        }
    }
    panic!("store not found");
}

#[test]
fn simplify_identity_add_zero() {
    let input = "\
func @f(i16 %x) -> i16 {
entry:
    %0 = add i16 %x, 0
    ret i16 %0
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::simplify::run(&mut m.functions[0]);
    assert!(changed);
    verify(&m);
    dampfr_mir::dead_code::run(&mut m.functions[0]);
    assert_eq!(count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Add))), 0);
    // ret's operand is now %x (a Param).
    let f = &m.functions[0];
    let last = *f.blocks[0].instrs.last().unwrap();
    assert!(matches!(&f.nodes[last.0].ops[0], Value::Param(_)));
}

#[test]
fn simplify_sub_becomes_add_negative() {
    // C1: x - c is x + (-c).
    let input = "\
func @f(i16 %x) -> i16 {
entry:
    %0 = sub i16 %x, 5
    ret i16 %0
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::simplify::run(&mut m.functions[0]);
    assert!(changed);
    verify(&m);
    dampfr_mir::dead_code::run(&mut m.functions[0]);
    assert_eq!(count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Sub))), 0);
    // There is now an add with %x and a constant.
    let adds = count_instrs(&m, |i| matches!(i.op, Op::Bin(BinOp::Add)));
    assert_eq!(adds, 1);
}

#[test]
fn simplify_commutes_constant_to_right() {
    // C2: 3 + %x → %x + 3.
    let input = "\
func @f(i16 %x) -> i16 {
entry:
    %0 = add i16 3, %x
    ret i16 %0
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::simplify::run(&mut m.functions[0]);
    assert!(changed);
    verify(&m);
    dampfr_mir::dead_code::run(&mut m.functions[0]);
    // The surviving add should have %x on the left and the constant on the right.
    let f = &m.functions[0];
    for b in &f.blocks {
        for iid in &b.instrs {
            if matches!(f.nodes[iid.0].op, Op::Bin(BinOp::Add)) {
                assert!(matches!(&f.nodes[iid.0].ops[0], Value::Param(_)));
                assert!(matches!(&f.nodes[iid.0].ops[1], Value::Const { .. }));
                return;
            }
        }
    }
    panic!("no add found after simplify");
}

#[test]
fn simplify_folds_constant_branch() {
    // A branch on `true` becomes an unconditional jump to the true side.
    let input = "\
func @f() -> void {
entry:
    br true, yes, no
yes:
    ret
no:
    ret
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::simplify::run(&mut m.functions[0]);
    assert!(changed);
    verify(&m);
    // `no` has become unreachable and been removed; merge folded `entry` + `yes` into one
    // block whose single terminator is the `ret` of the former `yes`.
    let f = &m.functions[0];
    assert!(f.blocks.iter().all(|b| b.name != "no"));
    assert_eq!(f.blocks.len(), 1);
    let tid = f.terminator(BlockId(0)).unwrap();
    assert!(matches!(f.nodes[tid.0].op, Op::Ret));
}

#[test]
fn simplify_cmp_eq_to_itself_true() {
    // `%x == %x` folds to true.
    let input = "\
func @f(i16 %x) -> i1 {
entry:
    %0 = cmp eq i16 %x, %x
    ret i1 %0
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::simplify::run(&mut m.functions[0]);
    assert!(changed);
    verify(&m);
    dampfr_mir::dead_code::run(&mut m.functions[0]);
    let f = &m.functions[0];
    let last = *f.blocks[0].instrs.last().unwrap();
    assert!(matches!(&f.nodes[last.0].ops[0], Value::Const { ty: MType::I1, bits: 1, .. }));
}

#[test]
fn simplify_canonical_gt_becomes_ge() {
    // C3: x > c is x >= c + 1.
    let input = "\
func @f(i16 %x) -> i1 {
entry:
    %0 = cmp sgt i16 %x, 4
    ret i1 %0
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::simplify::run(&mut m.functions[0]);
    assert!(changed);
    verify(&m);
    dampfr_mir::dead_code::run(&mut m.functions[0]);
    // The remaining cmp is sge with 5 on the right.
    let f = &m.functions[0];
    let mut found = false;
    for b in &f.blocks {
        for iid in &b.instrs {
            if let Op::Cmp(Pred::Sge) = &f.nodes[iid.0].op {
                if let Value::Const { bits: 5, .. } = &f.nodes[iid.0].ops[1] {
                    found = true;
                }
            }
        }
    }
    assert!(found, "expected sge with 5");
}

// =================================================================================
// Schedule
// =================================================================================

#[test]
fn schedule_moves_single_use_value_next_to_its_user() {
    // %0 = add; its user is `ret` at the end. After Schedule, add moves to just before ret.
    // Also exercises that a cmp before the branch keeps its slot.
    let input = "\
func @f(i16 %x) -> i16 {
entry:
    %0 = add i16 %x, 1
    %1 = add i16 %x, 2
    %2 = add i16 %0, %1
    ret i16 %2
}
";
    let mut m = parse(input);
    let _changed = dampfr_mir::passes::schedule::run(&mut m.functions[0]);
    verify(&m);
    // The ret's operand (%2) must be immediately above it.
    let f = &m.functions[0];
    let entry = &f.blocks[0];
    let last = *entry.instrs.last().unwrap();
    let prev = entry.instrs[entry.instrs.len() - 2];
    let Value::Instr(ret_operand) = &f.nodes[last.0].ops[0] else {
        panic!("ret operand should be an instr");
    };
    assert_eq!(*ret_operand, prev, "ret's operand must sit directly above it");
}

#[test]
fn schedule_moves_phi_only_value_to_end() {
    // %step is read only by the loop phi — it goes to the end of the head block, before the
    // cmp+br.
    let input = "\
func @loop(i16 %n) -> void {
pre:
    jump head
head:
    %0 = phi i16 [pre, 0], [head, %step]
    %step = add i16 %0, 1
    %1 = cmp ult i16 %0, %n
    br %1, head, exit
exit:
    ret
}
";
    let mut m = parse(input);
    let _changed = dampfr_mir::passes::schedule::run(&mut m.functions[0]);
    verify(&m);
    // The %step add sits right before the cmp (which is right before the br).
    let f = &m.functions[0];
    let head = f.blocks.iter().position(|b| b.name == "head").unwrap();
    let instrs = &f.blocks[head].instrs;
    let br_idx = instrs.len() - 1;
    let cmp_idx = br_idx - 1;
    let step_idx = cmp_idx - 1;
    assert!(matches!(f.nodes[instrs[br_idx].0].op, Op::Branch { .. }));
    assert!(matches!(f.nodes[instrs[cmp_idx].0].op, Op::Cmp(_)));
    assert!(matches!(f.nodes[instrs[step_idx].0].op, Op::Bin(BinOp::Add)));
}

// =================================================================================
// Licm
// =================================================================================

#[test]
fn licm_hoists_invariant_add() {
    // A loop reads a parameter %c and adds %c + 1 inside the loop; LICM should move the add
    // to the pre-header. `pre` is the only way into the head and jumps straight to it.
    let input = "\
func @f(i16 %c) -> void {
pre:
    jump head
head:
    %0 = phi i16 [pre, 0], [body, %3]
    %1 = cmp ult i16 %0, 10
    br %1, body, exit
body:
    %2 = add i16 %c, 1
    %3 = add i16 %0, %2
    jump head
exit:
    ret
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::licm::run(&mut m.functions[0]);
    assert!(changed);
    verify(&m);
    // `%c + 1` moved to `pre`.
    let f = &m.functions[0];
    let pre = f.blocks.iter().position(|b| b.name == "pre").unwrap();
    let body = f.blocks.iter().position(|b| b.name == "body").unwrap();
    let adds_in_pre = f.blocks[pre].instrs.iter().filter(|iid|
        matches!(f.nodes[iid.0].op, Op::Bin(BinOp::Add))).count();
    let adds_in_body = f.blocks[body].instrs.iter().filter(|iid|
        matches!(f.nodes[iid.0].op, Op::Bin(BinOp::Add))).count();
    assert_eq!(adds_in_pre, 1, "expected invariant add in pre");
    assert_eq!(adds_in_body, 1, "expected 1 add still in body (the %0+%2)");
}

#[test]
fn licm_leaves_loop_dependent_work_alone() {
    // No instruction is invariant.
    let input = "\
func @f() -> void {
pre:
    jump head
head:
    %0 = phi i16 [pre, 0], [head, %1]
    %1 = add i16 %0, 1
    %2 = cmp ult i16 %1, 10
    br %2, head, exit
exit:
    ret
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::licm::run(&mut m.functions[0]);
    assert!(!changed);
    verify(&m);
}

#[test]
fn licm_does_not_hoist_load() {
    // The no-load variant must leave a load in the loop even if its address is invariant.
    let input = "\
global @g : 2

func @f() -> void {
pre:
    jump head
head:
    %0 = phi i16 [pre, 0], [head, %2]
    %1 = load i16 @g
    %2 = add i16 %0, %1
    %3 = cmp ult i16 %2, 100
    br %3, head, exit
exit:
    ret
}
";
    let mut m = parse(input);
    let _changed = dampfr_mir::passes::licm::run(&mut m.functions[0]);
    // Whether something moved or not isn't the point; the load must still be in the loop.
    let f = &m.functions[0];
    let head = f.blocks.iter().position(|b| b.name == "head").unwrap();
    let loads_in_head = f.blocks[head].instrs.iter().filter(|iid|
        matches!(f.nodes[iid.0].op, Op::Load { .. })).count();
    assert_eq!(loads_in_head, 1, "load stays in the loop (no-load variant)");
}

#[test]
fn returns_duplicates_with_branch_predecessor() {
    // A predecessor that branches must get a shim `ret` block, not take its branch over.
    let input = "\
func @r(i1 %c, i16 %x) -> i16 {
entry:
    br %c, viaL, retblock
viaL:
    jump retblock
retblock:
    %0 = phi i16 [entry, %x], [viaL, 42]
    ret i16 %0
}
";
    let mut m = parse(input);
    let changed = dampfr_mir::passes::returns::duplicate(&mut m.functions[0]);
    assert!(changed);
    verify(&m);
    let f = &m.functions[0];
    // `retblock` is gone. A new "ret" block replaces entry's direct edge to it.
    assert!(f.blocks.iter().all(|b| b.name != "retblock"));
    let rets = count_instrs(&m, |i| matches!(i.op, Op::Ret));
    assert_eq!(rets, 2);
}

// =================================================================================
// Gvn
// =================================================================================

#[test]
fn gvn_replaces_redundant_add() {
    let input = "\
func @f(i16 %x, i16 %y) -> i16 {
entry:
    %0 = add i16 %x, %y
    %1 = add i16 %x, %y
    %2 = add i16 %0, %1
    ret i16 %2
}
";
    let mut m = parse(input);
    let writes = dampfr_mir::passes::gvn::writes_memory(&m);
    let changed = dampfr_mir::passes::gvn::run(&m.clone(), &mut m.functions[0], &writes);
    assert!(changed, "two identical adds should be numbered");
    verify(&m);
    // The two adds collapse: operand-replace sends %1's users to %0, so %2 = add %0, %0.
    let f = &m.functions[0];
    let ret = &f.nodes[f.blocks[0].instrs.last().unwrap().0];
    assert!(matches!(ret.op, Op::Ret));
}

#[test]
fn gvn_replaces_redundant_load() {
    let input = "\
global @g : 2

func @f() -> i16 {
entry:
    %0 = load i16 @g
    %1 = load i16 @g
    %2 = add i16 %0, %1
    ret i16 %2
}
";
    let mut m = parse(input);
    let writes = dampfr_mir::passes::gvn::writes_memory(&m);
    let changed = dampfr_mir::passes::gvn::run(&m.clone(), &mut m.functions[0], &writes);
    assert!(changed, "the second load should reuse the first");
    verify(&m);
}

#[test]
fn gvn_store_kills_overlapping_load() {
    let input = "\
global @g : 2

func @f(i16 %x) -> i16 {
entry:
    %0 = load i16 @g
    store i16 @g, %x
    %1 = load i16 @g
    ret i16 %1
}
";
    let mut m = parse(input);
    let writes = dampfr_mir::passes::gvn::writes_memory(&m);
    let _ = dampfr_mir::passes::gvn::run(&m.clone(), &mut m.functions[0], &writes);
    verify(&m);
    let f = &m.functions[0];
    // The second load becomes the stored value %x; the returned operand should be %x (Param).
    let ret_tid = *f.blocks[0].instrs.last().unwrap();
    let ret = &f.nodes[ret_tid.0];
    assert!(matches!(ret.ops[0], Value::Param(_)));
}

#[test]
fn gvn_commutative_canonicalisation() {
    let input = "\
func @f(i16 %x) -> i16 {
entry:
    %0 = add i16 %x, 3
    %1 = add i16 3, %x
    %2 = add i16 %0, %1
    ret i16 %2
}
";
    let mut m = parse(input);
    let writes = dampfr_mir::passes::gvn::writes_memory(&m);
    let changed = dampfr_mir::passes::gvn::run(&m.clone(), &mut m.functions[0], &writes);
    assert!(changed, "add is commutative; the two forms should alias");
    verify(&m);
}

#[test]
fn licm_hoists_load_of_global() {
    // A load of @g inside the loop body. Nothing in the loop writes memory, so it hoists to
    // the pre-header (slice-4 Licm load variant, Gvn-cleared).
    let input = "\
global @g : 2

func @f() -> void {
pre:
    jump head
head:
    %0 = phi i16 [pre, 0], [head, %2]
    %1 = load i16 @g
    %2 = add i16 %0, %1
    %3 = cmp ult i16 %2, 100
    br %3, head, exit
exit:
    ret
}
";
    let mut m = parse(input);
    let writes = dampfr_mir::passes::gvn::writes_memory(&m);
    let changed = dampfr_mir::passes::licm::run_with_loads(&m.clone(), &mut m.functions[0], &writes);
    assert!(changed, "the invariant load should hoist");
    verify(&m);
    let f = &m.functions[0];
    let head = f.blocks.iter().position(|b| b.name == "head").unwrap();
    let pre = f.blocks.iter().position(|b| b.name == "pre").unwrap();
    let loads_in_head = f.blocks[head].instrs.iter().filter(|iid|
        matches!(f.nodes[iid.0].op, Op::Load { .. })).count();
    let loads_in_pre = f.blocks[pre].instrs.iter().filter(|iid|
        matches!(f.nodes[iid.0].op, Op::Load { .. })).count();
    assert_eq!(loads_in_head, 0);
    assert_eq!(loads_in_pre, 1);
}

#[test]
fn licm_keeps_load_when_store_in_loop() {
    // A store to @g lives in the loop; the load must stay (Gvn/alias analysis: they overlap).
    let input = "\
global @g : 2

func @f(i16 %x) -> void {
pre:
    jump head
head:
    %0 = phi i16 [pre, 0], [head, %3]
    %1 = load i16 @g
    store i16 @g, %x
    %3 = add i16 %0, %1
    %4 = cmp ult i16 %3, 100
    br %4, head, exit
exit:
    ret
}
";
    let mut m = parse(input);
    let writes = dampfr_mir::passes::gvn::writes_memory(&m);
    let _ = dampfr_mir::passes::licm::run_with_loads(&m.clone(), &mut m.functions[0], &writes);
    verify(&m);
    let f = &m.functions[0];
    let head = f.blocks.iter().position(|b| b.name == "head").unwrap();
    let loads_in_head = f.blocks[head].instrs.iter().filter(|iid|
        matches!(f.nodes[iid.0].op, Op::Load { .. })).count();
    assert_eq!(loads_in_head, 1, "a store in the loop blocks the hoist");
}

/// One function per case of `licm_load_cases`: a loop whose load (`%2`, or `%7` through an
/// address made before the loop) either moves to the block before the loop or stays. The same
/// module is in dampf's `LicmTest`.
const LICM_LOAD_CASES: &str = "\
global @_g : 2
global @_t : 8

func @_writes() -> void {
b0_entry:
    store i16 @_g, 1
    ret
}

func @_reads() -> i16 {
b0_entry:
    %0 = load i16 @_g
    ret i16 %0
}

func @_call_head(i8 %n) -> i16 {
b0_entry:
    jump b1_head
b1_head:
    %0 = phi i8 [b0_entry, 0], [b2_body, %4]
    %1 = phi i16 [b0_entry, 0], [b2_body, %3]
    %2 = load i16 @_g
    %5 = cmp ult i8 %0, %n
    br %5, b2_body, b3_end
b2_body:
    call void @_writes()
    %3 = add i16 %1, %2
    %4 = add i8 %0, 1
    jump b1_head
b3_end:
    ret i16 %1
}

func @_call_body(i8 %n) -> i16 {
b0_entry:
    jump b1_head
b1_head:
    %0 = phi i8 [b0_entry, 0], [b2_body, %4]
    %1 = phi i16 [b0_entry, 0], [b2_body, %3]
    %5 = cmp ult i8 %0, %n
    br %5, b2_body, b3_end
b2_body:
    %2 = load i16 @_g
    call void @_writes()
    %3 = add i16 %1, %2
    %4 = add i8 %0, 1
    jump b1_head
b3_end:
    ret i16 %1
}

func @_call_of_reader(i8 %n) -> i16 {
b0_entry:
    jump b1_head
b1_head:
    %0 = phi i8 [b0_entry, 0], [b2_body, %4]
    %1 = phi i16 [b0_entry, 0], [b2_body, %3]
    %5 = cmp ult i8 %0, %n
    br %5, b2_body, b3_end
b2_body:
    %2 = load i16 @_g
    %6 = call i16 @_reads()
    %3 = add i16 %1, %2
    %4 = add i8 %0, 1
    jump b1_head
b3_end:
    ret i16 %1
}

func @_pointer_head(ptr %p, i8 %n) -> i16 {
b0_entry:
    jump b1_head
b1_head:
    %0 = phi i8 [b0_entry, 0], [b2_body, %4]
    %1 = phi i16 [b0_entry, 0], [b2_body, %3]
    %2 = load i16 %p
    %5 = cmp ult i8 %0, %n
    br %5, b2_body, b3_end
b2_body:
    %3 = add i16 %1, %2
    %4 = add i8 %0, 1
    jump b1_head
b3_end:
    ret i16 %1
}

func @_pointer_body(ptr %p, i8 %n) -> i16 {
b0_entry:
    jump b1_head
b1_head:
    %0 = phi i8 [b0_entry, 0], [b2_body, %4]
    %1 = phi i16 [b0_entry, 0], [b2_body, %3]
    %5 = cmp ult i8 %0, %n
    br %5, b2_body, b3_end
b2_body:
    %2 = load i16 %p
    %3 = add i16 %1, %2
    %4 = add i8 %0, 1
    jump b1_head
b3_end:
    ret i16 %1
}

func @_pointer_known_offset_body(ptr %p, i8 %n) -> i16 {
b0_entry:
    %6 = ptradd %p, i16 6
    jump b1_head
b1_head:
    %0 = phi i8 [b0_entry, 0], [b2_body, %4]
    %1 = phi i16 [b0_entry, 0], [b2_body, %3]
    %5 = cmp ult i8 %0, %n
    br %5, b2_body, b3_end
b2_body:
    %7 = load i8 %6
    %2 = zext i8 %7 to i16
    %3 = add i16 %1, %2
    %4 = add i8 %0, 1
    jump b1_head
b3_end:
    ret i16 %1
}

func @_slot_unknown_place_body(i16 %k, i8 %n) -> i16 {
    slot $s : 8
b0_entry:
    %6 = ptradd $s, i16 %k
    jump b1_head
b1_head:
    %0 = phi i8 [b0_entry, 0], [b2_body, %4]
    %1 = phi i16 [b0_entry, 0], [b2_body, %3]
    %5 = cmp ult i8 %0, %n
    br %5, b2_body, b3_end
b2_body:
    %7 = load i8 %6
    %2 = zext i8 %7 to i16
    %3 = add i16 %1, %2
    %4 = add i8 %0, 1
    jump b1_head
b3_end:
    ret i16 %1
}

func @_global_unknown_place_body(i16 %k, i8 %n) -> i16 {
b0_entry:
    %6 = ptradd @_t, i16 %k
    jump b1_head
b1_head:
    %0 = phi i8 [b0_entry, 0], [b2_body, %4]
    %1 = phi i16 [b0_entry, 0], [b2_body, %3]
    %5 = cmp ult i8 %0, %n
    br %5, b2_body, b3_end
b2_body:
    %7 = load i8 %6
    %2 = zext i8 %7 to i16
    %3 = add i16 %1, %2
    %4 = add i8 %0, 1
    jump b1_head
b3_end:
    ret i16 %1
}

func @_slot_known_place_body(i8 %n) -> i16 {
    slot $s : 8
b0_entry:
    %6 = ptradd $s, i16 2
    jump b1_head
b1_head:
    %0 = phi i8 [b0_entry, 0], [b2_body, %4]
    %1 = phi i16 [b0_entry, 0], [b2_body, %3]
    %5 = cmp ult i8 %0, %n
    br %5, b2_body, b3_end
b2_body:
    %7 = load i8 %6
    %2 = zext i8 %7 to i16
    %3 = add i16 %1, %2
    %4 = add i8 %0, 1
    jump b1_head
b3_end:
    ret i16 %1
}
";

/// Whether a load is left in the loop of `name` after Licm (anywhere but its entry block).
fn load_stays_in_loop(name: &str) -> bool {
    let mut m = parse(LICM_LOAD_CASES);
    let writes = dampfr_mir::passes::gvn::writes_memory(&m);
    let i = m.by_name[name];
    dampfr_mir::passes::licm::run_with_loads(&m.clone(), &mut m.functions[i], &writes);
    verify(&m);
    let f = &m.functions[i];
    f.blocks.iter().filter(|b| b.name != "b0_entry").flat_map(|b| b.instrs.iter())
        .any(|iid| matches!(f.nodes[iid.0].op, Op::Load { .. }))
}

#[test]
fn licm_load_cases() {
    // a call of a function that writes memory: the load stays, in the head as in the body; a
    // call of one that only reads lets it move
    assert!(load_stays_in_loop("_call_head"), "a call that writes @_g keeps the load in the head");
    assert!(load_stays_in_loop("_call_body"), "a call that writes @_g keeps the load in the body");
    assert!(!load_stays_in_loop("_call_of_reader"), "a call that only reads lets the load move");
    // in the head the load runs whenever the loop is entered: it moves, through any pointer
    assert!(!load_stays_in_loop("_pointer_head"), "a load in the head moves, even through a pointer");
    // outside the head the loop may not run, so the load moves only where reading changes
    // nothing: a global, or a known place of a frame slot (bank 0 has the hardware's registers)
    assert!(load_stays_in_loop("_pointer_body"), "outside the head a load through a pointer stays");
    assert!(load_stays_in_loop("_pointer_known_offset_body"), "a known offset from a pointer is no named place");
    assert!(load_stays_in_loop("_slot_unknown_place_body"), "an unknown place of a slot stays");
    assert!(!load_stays_in_loop("_global_unknown_place_body"), "any place of a global moves");
    assert!(!load_stays_in_loop("_slot_known_place_body"), "a known place of a slot moves");
}

// =================================================================================
// ExitEdges and PointerRemat (run just before code generation)
// =================================================================================

#[test]
fn exit_edge_into_a_phi_gets_its_own_block() {
    let input = "\
func @f(i16 %n) -> i16 {
b0_entry:
    %0 = cmp eq i16 %n, 0
    br %0, b3_end, b1_loop
b1_loop:
    %1 = phi i16 [b0_entry, 0], [b1_loop, %2]
    %2 = add i16 %1, 1
    %3 = cmp ult i16 %2, %n
    br %3, b1_loop, b3_end
b3_end:
    %4 = phi i16 [b0_entry, 7], [b1_loop, %2]
    ret i16 %4
}
";
    let mut m = parse(input);
    assert!(dampfr_mir::passes::exit_edges::split(&mut m.functions[0]));
    verify(&m);
    let f = &m.functions[0];
    let at = |name: &str| BlockId(f.blocks.iter().position(|b| b.name == name).unwrap());
    let exit = BlockId(f.blocks.iter().position(|b| b.name.ends_with("_exit")).unwrap());
    let jump = f.terminator(exit).unwrap();
    assert!(matches!(f.nodes[jump.0].op, Op::Jump { target } if target == at("b3_end")));
    // only the way out of the loop is split: the branch at the entry keeps its edge
    let phi = f.blocks[at("b3_end").0].instrs[0];
    match &f.nodes[phi.0].op {
        Op::Phi { from } => assert_eq!(from, &vec![at("b0_entry"), exit]),
        other => panic!("not a phi: {other:?}"),
    }
    assert!(!dampfr_mir::passes::exit_edges::split(&mut m.functions[0]), "nothing left to split");
}

#[test]
fn pointer_remat_gives_a_rare_use_its_own_copy() {
    // The sample of Java's PointerRematTest.
    let input = "\
global @_items : 48
global @_hits : 2

func @_touch(ptr %p) -> void {
b0_entry:
    %0 = load i16 %p
    %1 = add i16 %0, 1
    store i16 %p, %1
    ret
}

func @_run() -> void {
b0_entry:
    jump b1_for
b1_for:
    %0 = phi i16 [b0_entry, 0], [b4_step, %9]
    %1 = cmp ult i16 %0, 48
    br %1, b2_body, b5_end
b2_body:
    %2 = ptradd @_items, i16 %0
    %3 = load i8 %2
    %4 = cmp eq i8 %3, 0
    br %4, b3_rare, b4_step
b3_rare:
    %5 = ptradd %2, i16 2
    call void @_touch(ptr %5)
    jump b4_step
b4_step:
    %9 = add i16 %0, 6
    jump b1_for
b5_end:
    ret
}
";
    let mut m = parse(input);
    assert!(dampfr_mir::passes::pointer_remat::run(&mut m.functions[1]));
    verify(&m);
    let f = &m.functions[1];
    let rare = f.blocks.iter().position(|b| b.name == "b3_rare").unwrap();
    let defined_here = |v: &Value| matches!(v, Value::Instr(i) if f.blocks[rare].instrs.contains(i));
    let call = f.blocks[rare].instrs.iter().find(|i| matches!(f.nodes[i.0].op, Op::Call { .. })).unwrap();
    let sum = &f.nodes[call.0].ops[0];
    assert!(defined_here(sum));
    // and the sum it is made from no longer comes from the loop's body
    let Value::Instr(sum) = sum else { unreachable!() };
    let body = f.blocks.iter().position(|b| b.name == "b2_body").unwrap();
    let from_body = |v: &Value| matches!(v, Value::Instr(i) if f.blocks[body].instrs.contains(i));
    assert!(!f.nodes[sum.0].ops.iter().any(from_body));
}
