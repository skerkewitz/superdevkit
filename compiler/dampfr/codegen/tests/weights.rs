//! How often blocks run without a profile: loops 8 times, a branch's ways share equally. The cases are those of
//! `dampf.backend.WeightsTest`.

use dampfr_codegen::weights;

const NESTED: &str = "func @_run(i16 %n) -> void {
b0_entry:
    jump b1_for
b1_for:
    %0 = phi i16 [b0_entry, 0], [b4_step, %9]
    %1 = cmp ult i16 %0, 48
    br %1, b2_body, b7_end
b2_body:
    %4 = cmp eq i16 %0, %n
    br %4, b3_rare, b5_inner
b3_rare:
    jump b4_step
b5_inner:
    %5 = phi i16 [b2_body, 0], [b6_in, %6]
    %7 = cmp ult i16 %5, 4
    br %7, b6_in, b4_step
b6_in:
    %6 = add i16 %5, 1
    jump b5_inner
b4_step:
    %9 = add i16 %0, 6
    jump b1_for
b7_end:
    ret
}
";

#[test]
fn branches_share_and_loops_run_eight_times() {
    let module = dampfr_mir::parser::parse(NESTED);
    let w = weights::estimated(module.function("_run").unwrap(), |_| None);
    assert_eq!(w["b0_entry"], 1.0);
    assert_eq!(w["b1_for"], 8.0);
    assert_eq!(w["b2_body"], 4.0); // the loop's test: half stays
    assert_eq!(w["b3_rare"], 2.0);
    assert_eq!(w["b5_inner"], 16.0); // entered 2 times per entry, 8 runs each
    assert_eq!(w["b6_in"], 8.0);
    assert_eq!(w["b4_step"], 4.0); // both ways of the body meet again
    assert_eq!(w["b7_end"], 1.0); // left once per entry
}

#[test]
fn a_profile_wins() {
    let module = dampfr_mir::parser::parse(NESTED);
    let w = weights::estimated(module.function("_run").unwrap(), |name| (name == "b3_rare").then_some(7));
    assert_eq!(w["b3_rare"], 7.0);
}
