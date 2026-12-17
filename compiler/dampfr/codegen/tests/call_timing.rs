//! The measurement of calls in the emulator (`runner::timing`) on a program whose budgeted function keeps its own
//! code (too big to inline, called three times): every call is measured, lies within its static bounds and its
//! DAMPF_BUDGET, and a call over its budget or outside its bounds is reported. The execution tests' only budgeted
//! function (`exec/hint_range.c`) is inlined, so there the budget is only checked by the compiler.

mod runner;

use std::collections::HashMap;
use std::path::PathBuf;

use runner::{snes, timing};

const PROGRAM: &str = "#include <stdint.h>
#include <dampf.h>

uint16_t out[3];
uint8_t data[8] = {3, 1, 4, 1, 5, 9, 2, 6};

DAMPF_BUDGET(30000) static uint16_t mix(uint8_t k)
{
    uint16_t s = k;
    for (uint8_t i = 0; i < 8; i++) {
        s = (uint16_t)(s * 3u + (uint16_t)(data[i] ^ k));
        if (s & 1u) {
            s ^= 0x5A5Au;
        } else {
            s = (uint16_t)(s >> 1);
        }
        if (s > 40000u) {
            s = (uint16_t)(s - 12345u);
        }
        data[i] = (uint8_t)(data[i] + (uint8_t)s);
    }
    for (uint8_t j = 0; j < 4; j++) {
        uint16_t t = (uint16_t)(data[j] * 7u + data[j + 4]);
        if (t > s) {
            s = (uint16_t)(t - s);
        } else {
            s = (uint16_t)(s - t + 3u);
        }
        switch (s & 3u) {
        case 0: s = (uint16_t)(s + 11u); break;
        case 1: s = (uint16_t)(s ^ 0x0F0Fu); break;
        case 2: s = (uint16_t)(s << 2); break;
        default: s = (uint16_t)(s >> 3); break;
        }
        data[j + 4] = (uint8_t)(data[j + 4] ^ (uint8_t)(s >> 8));
    }
    return s;
}

void test_main(void)
{
    out[0] = mix(1);
    out[1] = mix(2);
    out[2] = mix(3);
}
";

/// The program built in a folder of the test's own, its bounds and its budgets.
fn built(test: &str) -> (snes::Built, HashMap<String, (i64, i64)>, HashMap<String, i64>) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("call_timing").join(test);
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("budget.c");
    std::fs::write(&source, PROGRAM).unwrap();
    let built = snes::build(&source, &dir).unwrap();
    let bounds = timing::bounds(&std::fs::read_to_string(built.rom.with_extension("timing.txt")).unwrap());
    let budgets = timing::budgets(&runner::front_end(&source).unwrap());
    (built, bounds, budgets)
}

#[test]
fn every_call_lies_within_its_bounds_and_budget() {
    let (built, bounds, budgets) = built("within");
    assert_eq!(budgets.get("_mix"), Some(&30000));
    let (best, worst) = bounds["_mix"];
    assert!(0 < best && best <= worst && worst <= 30000, "_mix: {best}..{worst}");
    let measured = timing::measure(&built, &bounds, &budgets).unwrap();
    assert!(measured.wrong.is_empty(), "{:?}", measured.wrong);
    // the three calls of _mix, and the runtime's of test_main
    assert!(measured.calls >= 3, "{} calls", measured.calls);
    let main = measured.test_main.unwrap() as i64;
    let (best, worst) = bounds["_test_main"];
    assert!(best <= main && main <= worst, "test_main took {main}, bounds {best}..{worst}");
}

#[test]
fn a_call_over_its_budget_or_outside_its_bounds_is_reported() {
    let (built, mut bounds, mut budgets) = built("reported");
    budgets.insert("_mix".into(), 100);
    let measured = timing::measure(&built, &bounds, &budgets).unwrap();
    assert_eq!(measured.wrong.len(), 3, "{:?}", measured.wrong);
    assert!(measured.wrong.iter().all(|w| w.starts_with("_mix took ") && w.ends_with("over its budget of 100 (DAMPF_BUDGET)")));
    budgets.remove("_mix");
    bounds.insert("_mix".into(), (1, 2));
    let measured = timing::measure(&built, &bounds, &budgets).unwrap();
    assert_eq!(measured.wrong.len(), 3, "{:?}", measured.wrong);
    assert!(measured.wrong.iter().all(|w| w.starts_with("_mix took ") && w.ends_with("bounds 1..2")));
}
