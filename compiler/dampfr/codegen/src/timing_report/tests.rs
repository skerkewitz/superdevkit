use std::cell::RefCell;

use dampfr_frontend::pp::Options;

use crate::program::{self, Error};

/// The timing report of a program, and its warnings or the messages with their lines.
fn compile(source: &str) -> (String, Result<Vec<String>, Vec<(u32, String)>>) {
    let name = std::sync::Arc::new("t.c".to_string());
    let path = std::env::temp_dir().join(format!("dampfr-timing-{}-{:?}.c", std::process::id(), std::thread::current().id()));
    std::fs::write(&path, source).unwrap();
    let text = dampfr_frontend::pp::preprocess(path.to_str().unwrap(), &Options::default());
    std::fs::remove_file(&path).unwrap();
    let tokens = dampfr_frontend::lex::lex(&text.unwrap_or_else(|e| panic!("{e}")), name).unwrap_or_else(|e| panic!("{}", e.msg));
    let mut program = dampfr_frontend::parse::parse(tokens).unwrap_or_else(|e| panic!("{}", e.msg));
    dampfr_frontend::check::check(&mut program).unwrap_or_else(|e| panic!("{}", e.msg));
    let report = RefCell::new(String::new());
    let write = |text: &str| { *report.borrow_mut() = text.to_string(); Ok(()) };
    let checked = match program::compile(program, &program::Options::new("test_main"), &str::to_string, &write) {
        Ok(assembly) => Ok(assembly.warnings),
        Err(Error::TooSlow(errors)) => Err(errors.into_iter().map(|(pos, message)| (pos.line, message)).collect()),
        Err(_) => panic!("does not compile"),
    };
    (report.into_inner(), checked)
}

/// `clear` with this budget, and the two functions after it without one.
fn with_budget(budget: &str) -> String {
    format!("#include <stdint.h>\n#include <dampf.h>\nuint16_t a[64], n;\n\
        {budget} void clear(void)\n{{ for (uint16_t i = 0; i < 64; i++) {{ a[i] = 0; }} }}\n\
        void seek(void) {{ while (a[n]) {{ n += a[1]; }} }}\n\
        void test_main(void) {{ clear(); seek(); }}\n")
}

/// The columns of a function in the report.
fn columns(report: &str, label: &str) -> (String, String) {
    let line = report.lines().find(|l| l.split_whitespace().nth(2) == Some(label)).unwrap_or_else(|| panic!("{label}\n{report}"));
    let mut words = line.split_whitespace().map(str::to_string);
    (words.next().unwrap(), words.next().unwrap())
}

#[test]
fn a_budget_holds_up_to_the_worst_case_itself() {
    let (report, none) = compile(&with_budget(""));
    assert_eq!(none.unwrap(), Vec::<String>::new());
    let worst: i64 = columns(&report, "_clear").1.parse().unwrap();
    let check = |budget: i64| compile(&with_budget(&format!("DAMPF_BUDGET({budget})"))).1;

    let full = check(worst).unwrap();
    assert!(full.len() == 1 && full[0].contains(&format!(
        "warning: 'clear' takes up to {worst} master cycles, 100 % of its budget of {worst} (DAMPF_BUDGET)")), "{full:?}");
    let above = check(worst + 1).unwrap();
    assert!(above.len() == 1 && above[0].contains(&format!("100 % of its budget of {}", worst + 1)), "{above:?}");
    let below = check(worst - 1).unwrap_err();
    assert!(below.len() == 1 && below[0].1.starts_with(&format!(
        "'clear' takes up to {worst} master cycles, over its budget of {} (DAMPF_BUDGET); best case ", worst - 1)), "{below:?}");

    // the warning ends at nine tenths
    let quiet = worst * 10 / 9 + 1;
    assert_eq!(check(quiet).unwrap(), Vec::<String>::new());
    assert_eq!(check(quiet - 2).unwrap().len(), 1);
}

#[test]
fn a_budget_in_cpu_cycles_is_recognised_up_to_eight_times() {
    let worst: i64 = columns(&compile(&with_budget("")).0, "_clear").1.parse().unwrap();
    let hint = |budget: i64| compile(&with_budget(&format!("DAMPF_BUDGET({budget})"))).1.unwrap_err()[0].1
        .contains("; DAMPF_BUDGET counts master cycles now");
    let eighth = (worst + 7) / 8;
    assert_eq!([hint(eighth), hint(eighth - 1), hint(0)], [true, false, false]);
}

#[test]
fn a_budget_needs_a_worst_case() {
    let source = with_budget("").replace("void seek", "DAMPF_BUDGET(1000000) void seek");
    let (report, checked) = compile(&source);
    assert_eq!(columns(&report, "_seek").1, "unbounded");
    let errors = checked.unwrap_err();
    assert!(errors.len() == 1 && errors[0].1.starts_with("'seek' has no worst case (loop at "), "{errors:?}");
    assert!(errors[0].1.ends_with("so its budget of 1000000 master cycles cannot be guaranteed (DAMPF_BUDGET)"), "{errors:?}");
}

#[test]
fn every_function_over_its_budget_is_named() {
    let source = with_budget("DAMPF_BUDGET(1)").replace("void test_main", "DAMPF_BUDGET(1u) void test_main");
    let names: Vec<String> = compile(&source).1.unwrap_err().iter().map(|(_, m)| m.split('\'').nth(1).unwrap().to_string()).collect();
    assert_eq!(names, ["clear", "test_main"]);
}

/// Nothing calls it, so there is no code whose time could be too long.
#[test]
fn a_function_nothing_reaches_has_no_time() {
    let source = with_budget("DAMPF_BUDGET(1)").replace("{ clear(); seek(); }", "{ seek(); }");
    let (report, checked) = compile(&source);
    assert_eq!(checked.unwrap(), Vec::<String>::new());
    assert!(!report.contains("_clear"));
}

/// A copy for an interrupt has the budget of the function, and its own time.
#[test]
fn the_copy_for_an_interrupt_has_the_budget_too() {
    let source = with_budget("DAMPF_BUDGET(1)").replace("void test_main", "DAMPF_INTERRUPT(nmi) void on_nmi(void) { clear(); }\nvoid test_main");
    let errors = compile(&source).1.unwrap_err();
    let names: Vec<&str> = errors.iter().map(|(_, m)| m.split('\'').nth(1).unwrap()).collect();
    assert_eq!(names, ["clear", "clear@nmi"]);
}

/// Interrupt code multiplies in software, in routines of the runtime that only it has.
#[test]
fn a_handler_that_multiplies_has_a_worst_case() {
    let source = with_budget("").replace("void test_main", "DAMPF_INTERRUPT(irq) void on_irq(void) { a[2] = a[0] * a[1]; }\nvoid test_main");
    let (report, _) = compile(&source);
    let (best, worst) = columns(&report, "_on_irq");
    assert_eq!(worst.parse::<i64>().unwrap() - best.parse::<i64>().unwrap(), 3526 - 146);
}

#[test]
fn the_nmi_is_taken_from_the_frame() {
    let source = with_budget("").replace("void test_main", "DAMPF_INTERRUPT(nmi) void on_nmi(void) { n = 1; }\nvoid test_main");
    let (report, _) = compile(&source);
    let nmi: i64 = columns(&report, "dampf_nmi").1.parse().unwrap();
    assert!(report.contains(&format!("{:>12} {:>12}  dampf_nmi once per frame\n", -nmi, "")), "{report}");
    assert!(report.ends_with(&format!("{:>12} {:>12}  for the game's code, before IRQ invocations and HDMA\n", 346_888 - nmi, "")), "{report}");
    assert!(report.contains("  dampf_mul16_soft\n"));
}

/// Java's `%n` ends the rows (on Windows `\r\n`), the comments' text has `\n`: the report on Windows is
/// the one on Linux with `\r\n` after every row.
#[test]
fn the_rows_end_with_the_systems_line_end_and_the_comments_with_a_newline() {
    use crate::backend::{module_timing::ModuleTiming, timing::Bound};
    let mut timing = ModuleTiming::default();
    timing.bounds.insert("test_main".to_string(), Bound { best: 10, worst: 20 });
    timing.bounds.insert("dampf_nmi".to_string(), Bound { best: 100, worst: 200 });
    let report = |nl| super::text_ending(&timing, &[], &Default::default(), &[], &Default::default(), nl);
    let (unix, windows) = (report("\n"), report("\r\n"));
    let expected: String = unix.split_inclusive('\n')
        .map(|l| if l.starts_with('#') || l == "\n" { l.to_string() } else { l.replace('\n', "\r\n") }).collect();
    assert_eq!(windows, expected);
    assert!(windows.contains("test_main\r\n") && windows.contains("\n# The frame") && windows.contains("HDMA\r\n"), "{windows}");
}
