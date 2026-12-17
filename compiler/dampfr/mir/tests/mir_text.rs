//! MIR text: printed, parsed back and printed again gives the same text; parsed MIR verifies and runs. The cases of
//! `dampf.mir.MirTextTest`; its round trip of the examples waits for the example tests.

mod support;

use std::path::{Path, PathBuf};

use dampfr_frontend::front_end::{self, Source};
use dampfr_frontend::pp;
use dampfr_mir::interpret::Interpreter;
use dampfr_mir::{lower, verifier};
use support::*;

fn top() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// The MIR of one program, with the kit's public headers, as the execution tests give them (exec/published.c
/// includes one).
fn lowered(source: &Path) -> dampfr_mir::mir::Module {
    let source = Source {
        path: source.display().to_string(),
        options: pp::Options { include_dirs: vec![top().join("lib/include").display().to_string()], ..pp::Options::default() },
    };
    let checked = front_end::program(&[source]).unwrap_or_else(|errors| {
        panic!("{}", errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n"))
    });
    lower::lower(&checked.program)
}

/// What is wrong with the round trip of one program, if anything.
fn round_trip(source: &Path) -> Option<String> {
    let text = print(&lowered(source));
    let back = parse(&text);
    let errors = verifier::check(&back);
    if !errors.is_empty() {
        return Some(format!("parsed MIR does not verify: {errors:?}"));
    }
    let again = print(&back);
    (again != text).then(|| {
        let line = text.lines().zip(again.lines()).position(|(a, b)| a != b).unwrap_or(text.lines().count().min(again.lines().count()));
        format!("printed again, it differs from line {}: {:?} became {:?}", line + 1,
            text.lines().nth(line), again.lines().nth(line))
    })
}

#[test]
fn every_execution_program_round_trips() {
    let mut programs: Vec<PathBuf> = std::fs::read_dir(top().join("compiler/dampf/src/test/resources/exec")).unwrap()
        .map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "c")).collect();
    programs.sort();
    assert!(programs.len() >= 100, "only {} programs", programs.len());
    let failures: Vec<String> = std::thread::scope(|s| {
        let runs: Vec<_> = programs.iter().map(|p| s.spawn(move || round_trip(p).map(|e| format!("{}: {e}", p.display())))).collect();
        runs.into_iter().filter_map(|r| r.join().unwrap_or_else(|_| Some("a panic".to_string()))).collect()
    });
    assert!(failures.is_empty(), "{} of {} programs:\n{}", failures.len(), programs.len(), failures.join("\n"));
}

#[test]
fn hand_written_mir_runs() {
    // the sum 1..n with a loop: a phi on the back edge uses %3, defined after its first use
    let m = parse("\
global @_out : 4

func @_sum(i16 %n) -> i32 {
b0_entry:
    %0 = zext i16 %n to i32
    jump b1_loop
b1_loop:
    %1 = phi i32 [b0_entry, 0], [b2_body, %3]
    %2 = phi i32 [b0_entry, 1], [b2_body, %4]
    %5 = cmp ule i32 %2, %0
    br %5, b2_body, b3_exit
b2_body:
    %3 = add i32 %1, %2
    %4 = add i32 %2, 1
    jump b1_loop
b3_exit:
    store i32 @_out, %1
    ret i32 %1
}
");
    verify(&m);
    let mut interpreter = Interpreter::new(&m, 100_000);
    assert_eq!(interpreter.call("_sum", vec![100]), 5050);
    assert_eq!(interpreter.load(interpreter.address_of("_out"), 4), 5050);
}

#[test]
fn the_verifier_rejects_a_use_before_its_definition() {
    let errors = verifier::check(&parse("\
func @_bad(i16 %a) -> i16 {
b0_entry:
    %0 = add i16 %1, %a
    %1 = add i16 %a, 1
    ret i16 %0
}
"));
    assert!(errors.iter().any(|e| e.contains("uses %1 where its definition does not dominate")), "{errors:?}");
}
