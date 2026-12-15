//! What the interface promises, without the disk or with the crate's own files. That the text is
//! Java's is the Gradle task `dampfrPreprocessDiff`.

use super::*;

const FILES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/preprocess/files");

#[test]
fn the_built_in_headers_are_all_that_java_has() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../dampf/src/main/resources/dampf/include");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir).unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    on_disk.sort();
    let mut built_in: Vec<&str> = HEADERS.iter().map(|(name, _)| *name).collect();
    built_in.sort();
    assert_eq!(on_disk, built_in);
}

#[test]
fn an_include_gives_line_markers_and_the_lexer_reads_them() {
    let source = format!("{FILES}/outer.h");
    let error = preprocess(&source, &Options::default()).unwrap_err();
    assert_eq!(error.to_string(), format!("{FILES}/bad.h:3:4: error: missing binary operator before token \"(\""));

    let g = format!("{FILES}/inc/g.h");
    let options = Options { include_dirs: vec![format!("{FILES}/inc/")], ..Options::default() };
    let text = preprocess(&g, &options).unwrap();
    assert!(text.contains(&format!("# 1 \"{FILES}/inc/h.h\" 1\n")), "{text}");
    assert!(text.contains("# 1 \"<dampf>/stdint.h\" 1\n"), "{text}");
    let tokens = crate::lex::lex(&text, Arc::new(g.clone())).unwrap();
    let place = |name: &str| {
        let t = tokens.iter().find(|t| t.kind == crate::lex::TokKind::Ident(name.into())).unwrap();
        t.pos.to_string()
    };
    assert_eq!(place("in_h"), format!("{FILES}/inc/h.h:2:5"));
    assert_eq!(place("in_g"), format!("{g}:5:9"));
}

#[test]
fn the_options_come_out_of_a_commands_arguments() {
    let args = ["lir-dump", "-I", "a", "-Ib", "--raw-mir", "-D", "N=1", "-DM", "x.c", "--headers-dir", "/kit/include"];
    let (options, rest) = Options::from_args(args.map(String::from)).unwrap();
    assert_eq!(options.include_dirs, ["a", "b"]);
    assert_eq!(options.defines, ["N=1", "M"]);
    assert_eq!(options.headers_dir, "/kit/include");
    assert_eq!(rest, ["lir-dump", "--raw-mir", "x.c"]);
    assert!(Options::from_args(["-I".to_string()]).is_err());
}

#[test]
fn errors_outside_the_subset_and_files_that_cannot_be_read() {
    let options = |define: &str| Options { defines: vec![define.into()], ..Options::default() };
    let e = preprocess("no/such.c", &Options::default()).unwrap_err();
    assert!(e.pos.is_none() && e.msg.starts_with("cannot read no/such.c: "), "{e}");
    assert!(!e.outside_subset());
    let e = preprocess("no/such.c", &options("V(...)=__VA_OPT__(,)")).unwrap_err();
    assert_eq!(e.to_string(), "<command-line>:1:1: error: __VA_OPT__ is not supported by dampf's preprocessor");
    assert!(e.outside_subset());
}
