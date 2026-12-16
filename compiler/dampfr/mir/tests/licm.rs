//! What leaves a loop and what stays (`passes::licm`): cheap invariant code moves before the loop, expensive
//! and conditional code stays unless a `DAMPF_LIKELY` puts it on the hot path, and a load moves where nothing
//! in the loop writes it; each checked in the interpreter. These are the cases of `dampf.mir.LicmTest` that
//! `passes.rs` does not have; its load cases are `licm_load_cases` there.

mod support;

use dampfr_mir::interpret::Interpreter;
use dampfr_mir::mir::{BlockId, BranchHint, Module, Op};
use dampfr_mir::passes::{gvn, licm};
use support::*;

const PROGRAM: &str = "\
func @_main(i16 %a, i16 %b) -> i16 {
b0_entry:
    jump b1_head
b1_head:
    %0 = phi i16 [b0_entry, 0], [b4_latch, %9]
    %1 = phi i16 [b0_entry, 0], [b4_latch, %8]
    %2 = add i16 %a, %b
    %3 = shl i16 %2, 2
    %4 = udiv i16 %a, 3
    %5 = cmp ult i16 %0, 10
    br %5, b2_body, b5_end
b2_body:
    %6 = cmp eq i16 %0, 7
    br %6, b3_rare, b4_latch
b3_rare:
    %7 = xor i16 %a, 255
    jump b4_latch
b4_latch:
    %10 = phi i16 [b2_body, 0], [b3_rare, %7]
    %11 = add i16 %3, %4
    %12 = add i16 %1, %11
    %8 = add i16 %12, %10
    %9 = add i16 %0, 1
    jump b1_head
b5_end:
    ret i16 %1
}
";

/// The printed entry block of `name`: what Licm moved there.
fn entry_text(m: &Module, name: &str) -> String {
    let text = function_text(m, name);
    text[..text.find("b1_head:").expect("a loop head")].to_string()
}

fn same_results(plain: &Module, m: &Module) {
    let mut want = Interpreter::new(plain, 10_000);
    let mut got = Interpreter::new(m, 10_000);
    for a in [0, 5, 1000, 65535] {
        for b in [0, 3, 40000] {
            assert_eq!(want.call("_main", vec![a, b]), got.call("_main", vec![a, b]), "a={a} b={b}");
        }
    }
}

#[test]
fn invariant_code_moves_before_the_loop() {
    let plain = parse(PROGRAM);
    let mut m = parse(PROGRAM);
    assert!(licm::run(function(&mut m, "_main")));
    verify(&m);
    let moved = entry_text(&m, "_main");
    assert!(moved.contains("add i16 %a, %b") && moved.contains("shl i16"), "{moved}");
    assert!(!moved.contains("udiv") && !moved.contains("xor"), "{moved}"); // expensive, and conditional
    same_results(&plain, &m);
}

#[test]
fn a_likely_branch_lets_invariant_code_move_from_the_rare_successor() {
    // the same program, but `br %6, b3_rare, b4_latch` is tagged TRUE: DAMPF_LIKELY on the condition, so b3_rare
    // is on the hot path, and Licm moves the xor it kept in the loop before
    let plain = parse(PROGRAM);
    let mut m = parse(PROGRAM);
    let f = function(&mut m, "_main");
    let rare = BlockId(f.blocks.iter().position(|b| b.name == "b3_rare").expect("b3_rare"));
    for b in 0..f.blocks.len() {
        let Some(t) = f.terminator(BlockId(b)) else { continue };
        if let Op::Branch { if_true, hint, .. } = &mut f.nodes[t.0].op
            && *if_true == rare
        {
            *hint = BranchHint::True;
        }
    }
    assert!(licm::run(f));
    verify(&m);
    let moved = entry_text(&m, "_main");
    assert!(moved.contains("xor"), "expected the xor moved when the rare branch is LIKELY: {moved}");
    same_results(&plain, &m);
}

#[test]
fn a_load_nothing_in_the_loop_writes_moves_out() {
    // the bound in a global moves; the one the loop stores to stays; a call of a function that writes memory
    // keeps every load in its loop
    let text = "\
global @_n : 2
global @_m : 2
global @_t : 64

func @_w() -> void {
b0_entry:
    store i16 @_t, 1
    ret
}

func @_main() -> i16 {
b0_entry:
    jump b1_head
b1_head:
    %0 = phi i16 [b0_entry, 0], [b2_body, %5]
    %1 = load i16 @_n
    %2 = load i16 @_m
    %4 = cmp ult i16 %0, %1
    br %4, b2_body, b3_end
b2_body:
    %6 = ptradd @_t, i16 %0
    store i8 %6, 1
    store i16 @_m, %0
    %5 = add i16 %0, 1
    jump b1_head
b3_end:
    ret i16 %2
}

func @_calls() -> i16 {
b0_entry:
    jump b1_head
b1_head:
    %0 = phi i16 [b0_entry, 0], [b2_body, %5]
    %1 = load i16 @_n
    %4 = cmp ult i16 %0, %1
    br %4, b2_body, b3_end
b2_body:
    call void @_w()
    %5 = add i16 %0, 1
    jump b1_head
b3_end:
    ret i16 %0
}
";
    let mut m = parse(text);
    let writes = gvn::writes_memory(&m);
    assert!(with_module(&mut m, "_main", |m, f| licm::run_with_loads(m, f, &writes)));
    assert!(!with_module(&mut m, "_calls", |m, f| licm::run_with_loads(m, f, &writes)));
    verify(&m);
    let entry = entry_text(&m, "_main");
    assert!(entry.contains("load i16 @_n") && !entry.contains("load i16 @_m"), "{}", function_text(&m, "_main"));
    let plain = parse(text);
    let mut want = Interpreter::new(&plain, 100_000);
    let mut got = Interpreter::new(&m, 100_000);
    want.call("_main", vec![]);
    got.call("_main", vec![]);
    for a in 0..2 {
        assert_eq!(want.load(want.address_of("_m") + a, 1), got.load(got.address_of("_m") + a, 1), "byte {a} of _m");
    }
}
