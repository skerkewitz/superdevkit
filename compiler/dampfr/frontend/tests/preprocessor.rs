//! The preprocessor and the parser behind it: a failing run is an error at its place, syntax errors are at the
//! original line, and no macro of the host is defined. The cases are those of `dampf.frontend.PreprocessorTest`
//! and `dampf.frontend.ParserTest`; the latter's ANTLR messages are dampf's own, and obsolete.

mod support;

use dampfr_frontend::pp;

/// The preprocessor's error on this file.
fn pp_error(test: &str, text: &str) -> pp::Error {
    let folder = support::folder(test);
    let path = support::write(&folder, "t.c", text);
    pp::preprocess(&path, &pp::Options::default()).expect_err("an error")
}

#[test]
fn a_missing_header_is_an_error_at_its_line() {
    let e = pp_error("pp_missing", "#include <stdint.h>\n#include <stdio.h>\n");
    assert_eq!(e.pos.as_ref().map(|p| p.line), Some(2), "{e:?}");
    assert!(e.msg.contains("stdio.h: No such file or directory"), "{e:?}");
}

#[test]
fn a_feature_outside_the_subset_is_named() {
    let e = pp_error("pp_line", "int x;\n#line 7\n");
    assert_eq!(e.msg, "#line is not supported by dampf's preprocessor");
    assert_eq!(e.pos.as_ref().map(|p| p.line), Some(2), "{e:?}");
}

#[test]
fn parses_typedefs_from_dampfs_stdint() {
    let checked = support::one("pp_stdint", "#include <stdint.h>
typedef int16_t fx8_8;
static uint8_t counter;
fx8_8 scale(fx8_8 v, uint8_t s) { return (fx8_8)((v * s) >> 8); }
");
    assert!(checked.is_ok(), "{:?}", checked.err());
}

#[test]
fn reports_syntax_errors_at_the_original_line() {
    let folder = support::folder("pp_original_line");
    support::write(&folder, "defs.h", "#define ONE 1\n#define TWO 2\n");
    let bad = support::write(&folder, "bad.c", "#include \"defs.h\"
#include <stdint.h>

uint8_t f(void) {
    return ONE + ;
}
");
    let Err(errors) = support::program(&folder, &[bad]) else { panic!("no error") };
    let pos = errors[0].pos.as_ref().expect("a place");
    assert!(pos.file.ends_with("bad.c"), "{pos}");
    assert_eq!(pos.line, 5);
}

#[test]
fn host_macros_are_not_defined() {
    let checked = support::one("pp_host", "#if defined(__x86_64__) || defined(__GNUC__) || !defined(__DAMPF__)
#error host leaked
#endif
");
    assert!(checked.is_ok(), "{:?}", checked.err());
}
