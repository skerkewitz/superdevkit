//! `runner/hoisted_load.rs` tells the one known false alarm of the object check, a load that Licm moves out of a
//! loop that never runs, from an access outside its object that the program makes or whose value it uses. The
//! random tests (batch 5) count the first apart, as dampf's RandomProgramTest does.

mod runner;

use std::path::PathBuf;

use runner::hoisted_load::{explain, MESSAGE};
use runner::{mir, observed, pc};

const HEAD: &str = "#include <stdint.h>\nuint16_t k = 400;\nuint8_t n;\nuint16_t s;\n";

/// What `explain` says of the program with this declaration of t and this `test_main` body, and the message it
/// was asked about. Every global is 0 but k (400) on the PC: the access outside t gets no value there.
fn explained(name: &str, t: &str, body: &str) -> (Option<String>, String) {
    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("hoisted_load");
    std::fs::create_dir_all(&work).unwrap();
    let source = work.join(format!("{name}.c"));
    std::fs::write(&source, format!("{HEAD}{t}\nvoid test_main(void) {{\n{body}\n}}\n")).unwrap();
    let program = runner::front_end(&source).unwrap();
    let globals = observed::of(&program);
    let on_pc: pc::Values = globals.iter().map(|g| (g.path.clone(), if g.path == "k" { 400 } else { 0 })).collect();
    let message = mir::run(&program, &globals, true).expect_err("the optimised run stops");
    assert!(message.starts_with(MESSAGE), "{message}");
    (explain(&message, &program, &globals, &on_pc), message)
}

#[test]
fn a_load_that_licm_moves_out_of_a_loop_that_never_runs_is_the_known_one() {
    let (explained, message) = explained("hoisted", "uint8_t t[10];", "for (uint8_t i = 0; i < n; i++) s += t[k];");
    assert_eq!(explained.as_deref(), Some("Licm on _test_main"), "{message}");
}

#[test]
fn a_load_whose_value_is_used_is_not() {
    let (explained, message) = explained("used", "uint8_t t[10];", "s = t[k];");
    assert_eq!(explained, None, "{message}");
}

#[test]
fn a_load_the_program_itself_makes_is_not() {
    // (the value decides only whether s gets the 0 it holds)
    let (explained, message) = explained("itself", "uint8_t t[10];", "if (t[k] == 7) s = 0;");
    assert_eq!(explained, None, "{message}");
}

#[test]
fn another_message_is_not() {
    let program = runner::front_end(&runner::top().join("compiler/dampf/src/test/resources/exec/pair_loops.c")).unwrap();
    assert_eq!(explain("range analysis is wrong: ...", &program, &observed::of(&program), &Vec::new()), None);
}
