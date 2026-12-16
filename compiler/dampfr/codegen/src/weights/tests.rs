use super::*;
use dampfr_frontend::source::SourcePos;
use dampfr_mir::mir::{BranchHint, Instr, MType, Op, Value};
use std::sync::Arc;

fn mk_fn(name: &str) -> Function {
    Function::new(name.to_string(), MType::Void, None)
}

fn pos() -> SourcePos {
    SourcePos { file: Arc::new("t.c".to_string()), line: 1, col: 1 }
}

fn jump(target: BlockId) -> Instr {
    Instr { op: Op::Jump { target }, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None }
}

fn ret() -> Instr {
    Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None }
}

fn branch(if_true: BlockId, if_false: BlockId, cond: Value) -> Instr {
    Instr {
        op: Op::Branch { if_true, if_false, hint: BranchHint::None },
        ty: MType::Void,
        ops: vec![cond],
        pos: pos(),
        block: None,
    }
}

#[test]
fn single_block_has_weight_one() {
    let mut f = mk_fn("f");
    let b0 = f.new_block(Some("entry"));
    assert_eq!(b0, BlockId(0));
    f.add(b0, ret());
    let w = of(&f, |_| None);
    assert_eq!(w.get("b0_entry"), Some(&1.0));
}

#[test]
fn simple_loop_gets_depth_one_weight() {
    // entry -> head <-> body, head -> exit.
    let mut f = mk_fn("f");
    let entry = f.new_block(Some("entry"));
    let head = f.new_block(Some("head"));
    let body = f.new_block(Some("body"));
    let exit = f.new_block(Some("exit"));
    let cond = Value::constant(MType::I1, 1);
    f.add(entry, jump(head));
    f.add(head, branch(body, exit, cond));
    f.add(body, jump(head));
    f.add(exit, ret());
    let w = of(&f, |_| None);
    assert_eq!(w.get(&f.blocks[entry.0].name.clone() as &str), Some(&1.0));
    assert_eq!(w.get(&f.blocks[head.0].name.clone() as &str), Some(&8.0));
    assert_eq!(w.get(&f.blocks[body.0].name.clone() as &str), Some(&8.0));
    assert_eq!(w.get(&f.blocks[exit.0].name.clone() as &str), Some(&1.0));
}

#[test]
fn profile_count_overrides_depth_weight() {
    let mut f = mk_fn("f");
    let entry = f.new_block(Some("entry"));
    f.add(entry, ret());
    let w = of(&f, |n| if n == "b0_entry" { Some(42) } else { None });
    assert_eq!(w.get(&f.blocks[entry.0].name.clone() as &str), Some(&42.0));
}

#[test]
fn estimate_on_straight_line_is_one() {
    let mut f = mk_fn("f");
    let entry = f.new_block(None);
    let mid = f.new_block(None);
    let end = f.new_block(None);
    f.add(entry, jump(mid));
    f.add(mid, jump(end));
    f.add(end, ret());
    let e = estimate(&f);
    assert_eq!(e[&entry], 1.0);
    assert_eq!(e[&mid], 1.0);
    assert_eq!(e[&end], 1.0);
}

#[test]
fn estimate_branch_shares_entry_weight_equally() {
    let mut f = mk_fn("f");
    let entry = f.new_block(None);
    let yes = f.new_block(None);
    let no = f.new_block(None);
    let join = f.new_block(None);
    let cond = Value::constant(MType::I1, 1);
    f.add(entry, branch(yes, no, cond));
    f.add(yes, jump(join));
    f.add(no, jump(join));
    f.add(join, ret());
    let e = estimate(&f);
    assert_eq!(e[&entry], 1.0);
    assert!((e[&yes] - 0.5).abs() < 1e-9);
    assert!((e[&no] - 0.5).abs() < 1e-9);
    assert!((e[&join] - 1.0).abs() < 1e-9);
}

#[test]
fn estimated_loop_head_runs_trips_times() {
    // Same shape as simple_loop_gets_depth_one_weight.
    let mut f = mk_fn("f");
    let entry = f.new_block(None);
    let head = f.new_block(None);
    let body = f.new_block(None);
    let exit = f.new_block(None);
    let cond = Value::constant(MType::I1, 1);
    f.add(entry, jump(head));
    f.add(head, branch(body, exit, cond));
    f.add(body, jump(head));
    f.add(exit, ret());
    let w = estimated(&f, |_| None);
    // head runs TRIPS times, body shares TRIPS/2 per entry (since head has 2 successors: body
    // + exit). Entry stays at 1.
    assert!((w[&f.blocks[entry.0].name] - 1.0).abs() < 1e-9);
    assert!((w[&f.blocks[head.0].name] - TRIPS).abs() < 1e-9);
    // body = (TRIPS trips of head) * (prob 0.5 from head -> body) = TRIPS * 0.5 = 4.
    assert!((w[&f.blocks[body.0].name] - TRIPS * 0.5).abs() < 1e-9);
    // exit stays at 1 (the loop's exits share the loop's runs).
    assert!((w[&f.blocks[exit.0].name] - 1.0).abs() < 1e-9);
}
