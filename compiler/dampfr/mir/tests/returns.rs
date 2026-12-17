//! A block that only returns a phi is copied into each predecessor, a switch among them, and every path
//! returns what it returned (`passes::returns`). The case is that of `dampf.mir.ReturnsTest`; `passes.rs` has
//! the jump and the branch alone.

mod support;

use dampfr_mir::interpret::Interpreter;
use dampfr_mir::mir::Op;
use dampfr_mir::passes::returns;
use support::*;

const PROGRAM: &str = "\
func @_main(i16 %a, i16 %b) -> i16 {
b0_entry:
    %0 = cmp ult i16 %a, 10
    br %0, b5_ret, b1_more
b1_more:
    %1 = and i16 %a, 3
    switch i16 %1, b4_other [0: b5_ret, 1: b2_one, 2: b5_ret]
b2_one:
    %2 = add i16 %b, 7
    jump b5_ret
b4_other:
    %3 = cmp eq i16 %b, 0
    br %3, b6_keep, b5_ret
b6_keep:
    jump b5_ret
b5_ret:
    %4 = phi i16 [b0_entry, 1], [b1_more, %a], [b1_more, %a], [b2_one, %2], [b4_other, %b], [b6_keep, 99]
    ret i16 %4
}
";

#[test]
fn every_path_returns_its_own_value() {
    let plain = parse(PROGRAM);
    let mut m = parse(PROGRAM);
    assert!(returns::duplicate(function(&mut m, "_main")));
    verify(&m);
    let f = function(&mut m, "_main");
    assert!(!f.blocks.iter().any(|b| b.name == "b5_ret"), "the shared return is gone");
    assert!(f.blocks.iter().flat_map(|b| &b.instrs).all(|i| !matches!(f.nodes[i.0].op, Op::Phi { .. })));
    let mut want = Interpreter::new(&plain, 10_000);
    let mut got = Interpreter::new(&m, 10_000);
    for a in [0, 9, 10, 11, 12, 13, 40000] {
        for b in [0, 3, 65535] {
            assert_eq!(want.call("_main", vec![a, b]), got.call("_main", vec![a, b]), "a={a} b={b}");
        }
    }
    drop(got); // (it borrows m)
    assert!(!returns::duplicate(function(&mut m, "_main")), "nothing left to copy");
}
