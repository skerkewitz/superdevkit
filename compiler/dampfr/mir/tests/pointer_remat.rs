//! A pointer sum on a rare path gets its own copy there, and the program does what it did
//! (`passes::pointer_remat`). This is the interpreter comparison of `dampf.mir.PointerRematTest`; the shape of
//! the copy is checked in `passes.rs` (`pointer_remat_gives_a_rare_use_its_own_copy`).

mod support;

use dampfr_mir::interpret::Interpreter;
use dampfr_mir::passes::pointer_remat;
use support::*;

const LOOP: &str = "\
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

#[test]
fn a_rare_use_gets_its_own_copy_and_memory_ends_the_same() {
    let plain = parse(LOOP);
    let mut remat = parse(LOOP);
    assert!(pointer_remat::run(function(&mut remat, "_run")));
    verify(&remat);
    let mut a = Interpreter::new(&plain, 1_000_000);
    let mut b = Interpreter::new(&remat, 1_000_000);
    a.call("_run", vec![]);
    b.call("_run", vec![]);
    for at in (0..48).step_by(2) {
        assert_eq!(a.load(a.address_of("_items") + at, 2), b.load(b.address_of("_items") + at, 2), "byte {at}");
    }
}
