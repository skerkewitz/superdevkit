use super::*;
use dampfr_frontend::source::SourcePos;
use dampfr_mir::mir::{BlockId, Function, Instr, MType, Op};

fn pos() -> SourcePos {
    SourcePos::new(std::sync::Arc::new("t.c".to_string()), 1, 1)
}

fn build(m: &Module) -> ModuleLayout {
    let ranges: Vec<Ranges> = m.functions.iter().map(Ranges::analyze).collect();
    ModuleLayout::build(m, &ranges)
}

fn fresh_fn(name: &str) -> Function {
    let mut f = Function::new(name.to_string(), MType::Void, Some(pos()));
    f.new_block(Some("entry"));
    f
}

#[test]
fn leaf_has_base_zero() {
    let f = fresh_fn("leaf");
    let mut m = Module::default();
    m.push_function(f);
    let ml = build(&m);
    assert_eq!(ml.bases.get("leaf"), Some(&0));
    assert!(!ml.callees.contains_key("leaf"));
}

#[test]
fn caller_base_is_callee_frame_size() {
    // leaf with one slot of 4 bytes → frame_size 4; caller calls leaf → base(caller) = 4.
    let mut leaf = fresh_fn("leaf");
    leaf.add_slot("s0".into(), 4);
    let mut caller = fresh_fn("caller");
    caller.add(BlockId(0), Instr {
        op: Op::Call { callee: "leaf".into() }, ty: MType::Void,
        ops: vec![], pos: pos(), block: Some(BlockId(0)),
    });
    let mut m = Module::default();
    m.push_function(leaf);
    m.push_function(caller);
    let ml = build(&m);
    assert_eq!(ml.bases.get("leaf"), Some(&0));
    assert_eq!(ml.bases.get("caller"), Some(&4));
    assert_eq!(ml.frame_sizes.get("leaf"), Some(&4));
}

#[test]
fn two_callees_pick_max_base() {
    // leaf_a 2 bytes, leaf_b 6 bytes → caller calls both → base(caller) = max(0+2, 0+6) = 6.
    let mut a = fresh_fn("leaf_a");
    a.add_slot("s0".into(), 2);
    let mut b = fresh_fn("leaf_b");
    b.add_slot("s0".into(), 6);
    let mut caller = fresh_fn("caller");
    caller.add(BlockId(0), Instr {
        op: Op::Call { callee: "leaf_a".into() }, ty: MType::Void,
        ops: vec![], pos: pos(), block: Some(BlockId(0)),
    });
    caller.add(BlockId(0), Instr {
        op: Op::Call { callee: "leaf_b".into() }, ty: MType::Void,
        ops: vec![], pos: pos(), block: Some(BlockId(0)),
    });
    let mut m = Module::default();
    m.push_function(a);
    m.push_function(b);
    m.push_function(caller);
    let ml = build(&m);
    assert_eq!(ml.bases.get("caller"), Some(&6));
}

#[test]
fn chain_adds_frames() {
    // a (2b) ← b (4b) ← c; base(c) = base(b) + frame_size(b) = 2 + 4 = 6.
    let mut a = fresh_fn("a");
    a.add_slot("s0".into(), 2);
    let mut b = fresh_fn("b");
    b.add_slot("s0".into(), 4);
    b.add(BlockId(0), Instr {
        op: Op::Call { callee: "a".into() }, ty: MType::Void,
        ops: vec![], pos: pos(), block: Some(BlockId(0)),
    });
    let mut c = fresh_fn("c");
    c.add(BlockId(0), Instr {
        op: Op::Call { callee: "b".into() }, ty: MType::Void,
        ops: vec![], pos: pos(), block: Some(BlockId(0)),
    });
    let mut m = Module::default();
    m.push_function(a);
    m.push_function(b);
    m.push_function(c);
    let ml = build(&m);
    assert_eq!(ml.bases.get("a"), Some(&0));
    assert_eq!(ml.bases.get("b"), Some(&2));
    assert_eq!(ml.bases.get("c"), Some(&6));
}

#[test]
fn callees_dedup_and_order() {
    let mut leaf_a = fresh_fn("leaf_a");
    leaf_a.add_slot("s0".into(), 2);
    let mut leaf_b = fresh_fn("leaf_b");
    leaf_b.add_slot("s0".into(), 2);
    let mut caller = fresh_fn("caller");
    for name in ["leaf_b", "leaf_a", "leaf_b"] {
        caller.add(BlockId(0), Instr {
            op: Op::Call { callee: name.into() }, ty: MType::Void,
            ops: vec![], pos: pos(), block: Some(BlockId(0)),
        });
    }
    let mut m = Module::default();
    m.push_function(leaf_a);
    m.push_function(leaf_b);
    m.push_function(caller);
    let ml = build(&m);
    assert_eq!(ml.callees.get("caller").unwrap(), &vec!["leaf_b".to_string(), "leaf_a".to_string()]);
}

#[test]
fn calls_to_unknown_callee_ignored() {
    // Asm/import callees not in the module are absent from `callees` (and so from the
    // base recursion). base(f) stays 0.
    let mut f = fresh_fn("f");
    f.add(BlockId(0), Instr {
        op: Op::Call { callee: "unknown".into() }, ty: MType::Void,
        ops: vec![], pos: pos(), block: Some(BlockId(0)),
    });
    let mut m = Module::default();
    m.push_function(f);
    let ml = build(&m);
    assert_eq!(ml.bases.get("f"), Some(&0));
    assert!(!ml.callees.contains_key("f"));
}
