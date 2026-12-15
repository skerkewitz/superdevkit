//! A comparison is computed again in each block whose branch tests it, and the function returns what it did
//! (`passes::sink_compares`). The case is that of `dampf.mir.SinkComparesTest`; `passes.rs` has three more.

mod support;

use dampfr_mir::interpret::Interpreter;
use dampfr_mir::mir::{BlockId, Op, Value};
use dampfr_mir::passes::sink_compares;
use support::*;

const PROGRAM: &str = "\
func @_main(i16 %a) -> i16 {
b0_entry:
    %0 = cmp slt i16 %a, 0
    br %0, b1_neg, b2_pos
b1_neg:
    %1 = sub i16 0, %a
    jump b3_join
b2_pos:
    jump b3_join
b3_join:
    %2 = phi i16 [b1_neg, %1], [b2_pos, %a]
    br %0, b4_left, b5_right
b4_left:
    %3 = add i16 %2, 100
    ret i16 %3
b5_right:
    ret i16 %2
}
";

#[test]
fn a_comparison_is_computed_at_each_branch_that_uses_it() {
    let plain = parse(PROGRAM);
    let mut m = parse(PROGRAM);
    assert!(sink_compares::run(function(&mut m, "_main")));
    verify(&m);
    let f = function(&mut m, "_main");
    for b in 0..f.blocks.len() {
        let Some(t) = f.terminator(BlockId(b)) else { continue };
        if matches!(f.nodes[t.0].op, Op::Branch { .. }) {
            let own = matches!(f.nodes[t.0].ops[0], Value::Instr(c)
                if matches!(f.nodes[c.0].op, Op::Cmp(_)) && f.nodes[c.0].block == Some(BlockId(b)));
            assert!(own, "the branch of {} tests a comparison of its own block", f.blocks[b].name);
        }
    }
    assert!(!sink_compares::run(function(&mut m, "_main")), "nothing more to do");
    let mut want = Interpreter::new(&plain, 1000);
    let mut got = Interpreter::new(&m, 1000);
    for a in [0, 1, 5, 32767, 32768, 65535] {
        assert_eq!(want.call("_main", vec![a]), got.call("_main", vec![a]), "a={a}");
    }
}
