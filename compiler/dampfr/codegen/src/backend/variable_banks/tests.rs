use super::*;
use dampfr_mir::mir::Global;

fn module(sizes: &[(&str, i32, bool)]) -> Module {
    let globals = sizes.iter().map(|&(symbol, size, read_only)| Global {
        symbol: symbol.to_string(), size, init: vec![], read_only,
    });
    Module { globals: globals.collect(), ..Module::default() }
}

#[test]
fn all_stay_in_the_data_bank_while_they_fit() {
    // $7E:2000-$FFFE is 57,343 bytes; constant data does not count
    let m = module(&[("_a", 57_000, false), ("_b", 343, false), ("_rom", 30_000, true)]);
    assert_eq!(second_bank(&m, &HashSet::default()), Ok(vec![]));
}

#[test]
fn the_largest_go_first_until_the_rest_fits() {
    let m = module(&[("_near", 2, false), ("_mid", 30_000, false), ("_big", 31_000, false), ("_also", 30_000, false)]);
    assert_eq!(second_bank(&m, &HashSet::default()), Ok(vec!["_big".to_string(), "_mid".to_string()]));
    // what the assembly names stays, however large
    let pinned = HashSet::from_iter(["_big".to_string()]);
    assert_eq!(second_bank(&m, &pinned), Ok(vec!["_mid".to_string(), "_also".to_string()]));
}

#[test]
fn more_than_both_banks_hold_is_an_error() {
    let m = module(&[("_a", 60_000, false), ("_b", 60_000, false), ("_c", 60_000, false)]);
    assert_eq!(second_bank(&m, &HashSet::default()), Err(Overflow {
        symbol: Some("_b".to_string()),
        message: "the variables need 180,000 bytes, more than RAM holds: 57,343 in bank $7E and 65,535 in bank $7F".to_string(),
    }));
}
