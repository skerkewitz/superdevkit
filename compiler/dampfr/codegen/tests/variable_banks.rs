//! Which variables go to bank $7F (ADR-6FVM9QWS), and the error when both banks are full. The cases are those of
//! `dampf.backend.VariableBanksTest`, with Java's items as the globals of a module.

use std::process::Command;

use dampfr_codegen::backend::variable_banks::second_bank;
use dampfr_frontend::collections::HashSet;
use dampfr_mir::mir::{Global, Module};

/// A module with these variables, of their sizes in bytes.
fn module(variables: &[(&str, i32)]) -> Module {
    let globals = variables.iter()
        .map(|&(symbol, size)| Global { symbol: symbol.to_string(), size, init: vec![], read_only: false });
    Module { globals: globals.collect(), ..Module::default() }
}

/// The variables that go to $7F, in the order they were chosen; those in `pinned` stay in $7E.
fn second(variables: &[(&str, i32)], pinned: &[&str]) -> Vec<String> {
    let pinned: HashSet<String> = pinned.iter().map(|s| s.to_string()).collect();
    second_bank(&module(variables), &pinned).expect("they fit")
}

#[test]
fn everything_stays_in_bank_7e_while_it_fits() {
    // $7E holds $2000-$FFFE: 57,343 bytes
    assert!(second(&[("a", 30000), ("b", 27343)], &[]).is_empty());
}

#[test]
fn the_largest_go_first_until_the_rest_fits() {
    assert_eq!(second(&[("x", 2), ("mid", 20000), ("big", 30000), ("small", 10000)], &[]), ["big"]);
    // after the largest, the rest still does not fit: the next largest goes too
    assert_eq!(second(&[("c", 28000), ("a", 32000), ("b", 30000)], &[]), ["a", "b"]);
    // equal sizes: the program's order
    assert_eq!(second(&[("first", 30000), ("second", 30000)], &[]), ["first"]);
}

#[test]
fn pinned_variables_stay_and_one_too_large_for_what_is_left_is_passed_over() {
    assert_eq!(second(&[("a", 32000), ("b", 30000)], &["a"]), ["b"]);
    // after a and b, $7F has 1,535 bytes left: c and e do not fit there, d does, and then the rest fits into $7E
    assert_eq!(second(&[("a", 32000), ("b", 32000), ("c", 30000), ("d", 1500), ("e", 26000)], &[]), ["a", "b", "d"]);
}

#[test]
fn variables_that_fit_into_neither_bank_are_an_error() {
    let full = module(&[("a", 32000), ("b", 32000), ("c", 32000), ("d", 32000)]);
    assert_eq!(second_bank(&full, &HashSet::default()).unwrap_err().symbol.as_deref(), Some("c"));

    // the compiler's message, at the largest variable left over
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("variable_banks");
    std::fs::create_dir_all(&folder).unwrap();
    let source = folder.join("full.c");
    std::fs::write(&source, "#include <stdint.h>
uint8_t a[32000];
uint8_t b[32000];
uint8_t c[32000];
uint8_t d[32000];
void test_main(void) { a[1] = b[2]; c[3] = d[4]; }
").unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_dampfr"))
        .args(["compile", "--entry", "test_main", "-o"]).arg(folder.join("full.sfc")).arg(&source)
        .output().expect("dampfr runs");
    let message = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(1), "{message}");
    let first = message.lines().next().unwrap_or_default();
    assert!(first.ends_with("full.c:4:9: error: the variables need 128,000 bytes, more than RAM holds: 57,343 in bank \
        $7E and 65,535 in bank $7F ('c', 32000 bytes, finds no room in either)"), "{message}");
}
