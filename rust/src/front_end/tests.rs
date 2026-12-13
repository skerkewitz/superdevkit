use std::fs;
use std::path::PathBuf;

use super::*;
use crate::ast::Type;

/// The files `a.c`, `b.c`, ... with these contents in a folder of the test's own.
fn check(test: &str, files: &[&str]) -> Result<Program, Vec<String>> {
    let folder: PathBuf = std::env::temp_dir().join(format!("dampf-front-end-{}-{test}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let sources: Vec<Source> = files.iter().zip('a'..).map(|(text, name)| {
        let path = folder.join(format!("{name}.c"));
        fs::write(&path, text).unwrap();
        Source { path: path.to_str().unwrap().to_string(), options: pp::Options::default() }
    }).collect();
    let result = program(&sources).map(|c| c.program);
    fs::remove_dir_all(&folder).unwrap();
    let here = format!("{}/", folder.display());
    result.map_err(|errors| errors.iter().map(|e| e.to_string().replace(&here, "")).collect())
}

fn error(test: &str, files: &[&str]) -> String {
    check(test, files).expect_err("the program must be refused").join("\n")
}

fn labels(p: &Program) -> (Vec<&str>, Vec<&str>) {
    (p.functions.iter().map(|f| f.label.as_str()).collect(), p.globals.iter().map(|g| g.label.as_str()).collect())
}

#[test]
fn a_static_name_belongs_to_its_file() {
    let file = |n: i32| format!("static int count = {n}; static int next(void) {{ return count; }} int f{n}(void) {{ return next(); }}");
    let p = check("static", &[&file(1), &file(2)]).unwrap();
    assert_eq!(labels(&p), (vec!["_f_next", "_f_f1", "_f_next_2", "_f_f2"], vec!["_g_count", "_g_count_2"]));
}

#[test]
fn a_declaration_in_one_file_is_the_definition_in_another() {
    let p = check("extern", &[
        "extern int speed; extern int table[]; int g(void); int f(void) { return g() + speed + table[1]; }",
        "int table[3]; int speed = 2; int g(void) { return 1; }",
    ]).unwrap();
    // in the order of the first declarations
    assert_eq!(labels(&p), (vec!["_f_g", "_f_f"], vec!["_g_speed", "_g_table"]));
    assert!(p.functions[0].body.is_some());
    assert!(matches!(p.globals[1].ty, Type::Array { length: 3, .. }));
}

#[test]
fn a_name_is_defined_in_one_file() {
    assert_eq!(error("twice", &["int f(void) { return 1; }", "int f(void) { return 2; }"]),
        "b.c:1:5: error: redefinition of 'f' (first defined at a.c:1:5)");
    assert_eq!(error("twice-global", &["int v;", "int v;"]),
        "b.c:1:5: error: redefinition of 'v' (first defined at a.c:1:5); declare it extern in all files but one");
    // within one file C takes both for the same variable
    assert!(check("tentative", &["int v; int v;"]).is_ok());
}

#[test]
fn a_name_has_one_type_in_all_files() {
    assert_eq!(error("types", &["int f(int x) { return x; }", "short f(int x);"]).split(" (").next(),
        Some("b.c:1:7: error: conflicting types for 'f'"));
    assert_eq!(error("types-global", &["int v;", "extern short v;"]),
        "b.c:1:14: error: conflicting types for 'v' (first declared at a.c:1:5)");
}

#[test]
fn types_of_one_name_in_two_files_are_two_types() {
    let p = check("structs", &[
        "struct s { char a; int b; }; enum e { A, B }; struct s x; int f(void) { return x.b + B; }",
        "struct s { short b; }; enum e { B = 7 }; struct s y; int g(void) { return y.b + B; }",
    ]).unwrap();
    let size = |i: usize| match &p.globals[i].ty {
        Type::Struct { name } => p.struct_sizes[name],
        other => panic!("{other:?}"),
    };
    assert_eq!((size(0), size(1)), (5, 2));
    // the same struct in both files, as from a header, is one type
    let header = "struct s { int a; }; extern struct s x;";
    assert!(check("header", &[&format!("{header} struct s x;"), &format!("{header} int f(void) {{ return x.a; }}")]).is_ok());
}

#[test]
fn the_errors_of_every_file_are_listed() {
    let e = error("errors", &["int f(void) { return nothing; }", "int g(void) { return 1; }", "int h(void) { return none; }"]);
    let lines: Vec<&str> = e.lines().map(|l| l.split(':').next().unwrap()).collect();
    assert_eq!(lines, ["a.c", "c.c"], "{e}");
}

#[test]
fn what_no_file_defines_is_an_error() {
    assert_eq!(error("undefined", &["int g(void); int f(void) { return g(); }"]),
        "a.c:1:35: error: function 'g' is called but never defined");
    assert_eq!(error("undefined-global", &["extern int v; int f(void) { return v; }"]),
        "a.c:1:12: error: 'v' is declared extern but never defined");
}

#[test]
fn recursion_is_found_across_files() {
    assert_eq!(error("recursion", &["int g(void); int f(void) { return g(); }", "int f(void); int g(void) { return 1 + f(); }"]),
        "a.c:1:35: error: recursion is not supported: g → f → g");
    assert!(program(&[]).is_ok_and(|c| c.program.functions.is_empty()));
}
