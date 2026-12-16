//! When a switch becomes a jump table (ADR-6FM7MWGX): the plans for its case values. The cases are the first four
//! of `dampf.backend.SwitchTableTest`; its fifth, the tables of `exec/switch_table.c`, needs the execution tests'
//! runner (batch 3).

use dampfr_codegen::backend::switch_selection::{plan_cases, Table};
use dampfr_mir::range::Range;


/// `n` case values from `first` on, as 16-bit values.
fn from(first: i32, n: i32) -> Vec<i32> { (0..n).map(|k| (first + k) & 0xFFFF).collect() }

/// The plan for a 16-bit value of any range.
fn plan(cases: &[i32]) -> Option<Table> {
    plan_cases(cases, Some(Range::new(0, 0xFFFF)), Some(Range::new(-0x8000, 0x7FFF)))
}

#[test]
fn a_table_from_six_cases_from_0_with_an_upper_check() {
    assert_eq!(plan(&from(0, 5)), None);
    let t = plan(&from(0, 6)).unwrap();
    assert_eq!(t.cycles, 15); // CMP/BCS, ASL, TAX, JMP (abs,X)
    assert!(t.zero_first && !t.subtract && !t.below && t.above, "{t:?}");
}

#[test]
fn a_table_from_four_cases_when_the_range_needs_no_check() {
    let r = Range::new(0, 3);
    assert_eq!(plan_cases(&from(0, 3), Some(r), Some(r)), None); // (the 4th value goes to default)
    let t = plan_cases(&from(0, 4), Some(r), Some(r)).unwrap();
    assert_eq!(t.cycles, 10);
    assert!(!(t.below || t.above), "{t:?}");
    // widened to the value's range, 0..7, to drop the check
    let seven = Range::new(0, 7);
    let w = plan_cases(&[1, 2, 3, 4], Some(seven), Some(seven)).unwrap();
    assert_eq!(w.size, 8);
    assert_eq!(w.cycles, 10);
}

#[test]
fn a_table_from_seven_cases_far_from_0_or_negative() {
    assert_eq!(plan(&from(100, 6)), None);
    assert_eq!(plan(&from(100, 7)).unwrap().cycles, 20);
    assert_eq!(plan(&from(-3, 6)), None);
    let s = plan(&from(-3, 7)).unwrap();
    assert!(s.subtract, "{s:?}");
    assert_eq!(s.lo, 0xFFFD);
    assert_eq!(s.size, 7);
}

#[test]
fn no_table_for_sparse_cases() {
    // 8 cases over 33 values: more than four entries per case
    assert_eq!(plan(&[0, 1, 2, 3, 4, 5, 6, 32]), None);
    assert!(plan(&[0, 1, 2, 3, 4, 5, 6, 31]).is_some());
}
