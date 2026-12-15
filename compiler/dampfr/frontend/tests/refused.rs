//! What the frontend refuses, with the message. Lower relies on it: each of these used to become
//! code that guessed a type or a size, or a panic. These are a few that need no Java to run; the gate
//! `dampfrRefusedDiff` compares every error with Java's.

use std::sync::Arc;

/// The error of a program: `main` is the body of `test_main`, `file` stands in front of it.
fn refused(file: &str, main: &str) -> String {
    let src = format!("{file}\nvoid test_main(void) {{ {main} }}");
    let toks = dampfr_frontend::lex::lex(&src, Arc::new("t.c".to_string())).unwrap();
    let (pos, msg) = match dampfr_frontend::parse::parse(toks) {
        Err(e) => (e.pos, e.msg),
        Ok(mut prog) => match dampfr_frontend::check::check(&mut prog) {
            Err(e) => (e.pos, e.msg),
            Ok(()) => panic!("not refused: {src}"),
        },
    };
    assert_eq!(pos.line, if main.is_empty() { 1 } else { 2 }, "{src}: {msg}");
    msg
}

fn all(cases: &[(&str, &str, &str)]) {
    for (file, main, want) in cases {
        let got = refused(file, main);
        assert!(got.contains(want), "{file} {main}\n  got:  {got}\n  want: {want}");
    }
}

#[test]
fn arrays_and_initialisers() {
    all(&[
        ("uint8_t a[0];", "", "an array size must be a positive integer constant"),
        ("uint8_t n; uint8_t a[n];", "", "an array size must be a positive integer constant"),
        ("uint8_t a[];", "", "the size of 'a' is unknown"),
        ("uint8_t a[][] = { 1 };", "", "only the first dimension of an array may be left out"),
        ("uint8_t a[2] = { 1, 2, 3 };", "", "too many initializers"),
        ("uint8_t a[2] = \"abc\";", "", "string literal does not fit"),
        ("uint8_t a[2] = { [1] = 3 };", "", "designated initializers"),
        ("struct s { uint8_t x; }; struct s v = { .x = 1 };", "", "designated initializers"),
        ("uint8_t x = { 1, 2 };", "", "a scalar needs exactly one initializer"),
        ("uint8_t x[2] = 3;", "", "an array or struct needs a brace initializer"),
        ("", "uint8_t x[];", "the size of 'x' is unknown"),
        ("struct s; struct s v;", "", "the size of 'v' is unknown"),
        ("extern uint8_t e;", "", "'e' is declared extern but never defined"),
        // dampf does not end here (Java fault h)
        ("struct s; struct s v[] = { 1 };", "", "too many initializers"),
        ("struct s; struct s *p;", "*p = *p;", "the size of struct s is unknown"),
    ]);
}

#[test]
fn constants() {
    all(&[
        ("uint8_t x; uint8_t y = x;", "", "the initializer of a static object must be a constant"),
        ("uint8_t y = 1 / 0;", "", "the initializer of a static object must be a constant"),
        ("uint8_t y = 1 << 40;", "", "the initializer of a static object must be a constant"),
        ("uint8_t *p = (uint8_t *)0x1234;", "", "must be a constant address"),
        ("uint8_t *p = 5;", "", "an integer cannot be assigned to a pointer"),
        ("uint8_t x; uint16_t y = &x;", "", "a pointer cannot be assigned to an integer without a cast"),
        ("static_assert(1 == 2, \"no\");", "", "static assertion failed: no"),
        ("uint8_t x; static_assert(x);", "", "static_assert needs a compile-time constant condition"),
        ("uint8_t x;", "switch (x) { case x: break; }", "a case label must be an integer constant"),
        ("uint8_t x;", "switch (x) { case 1: break; case 2 - 1: break; }", "duplicate case value 1"),
        ("", "uint8_t y = 1; __dampf_range(y, 1, 300);", "300 is outside the range of uint8_t"),
    ]);
}

#[test]
fn names() {
    all(&[
        ("", "nope();", "implicit declaration of function 'nope'"),
        ("uint8_t x;", "x = nope;", "'nope' is not declared"),
        ("uint8_t x;", "x();", "'x' is not a function"),
        ("void v(uint8_t a) { }", "v();", "'v' takes 1 argument(s), not 0"),
        ("uint8_t f(void) { return 1; } uint8_t *p;", "p = f;", "function pointers"),
        ("struct s { uint8_t x; }; struct s v;", "v.y = 1;", "struct s has no field 'y'"),
        ("uint8_t x; uint16_t x;", "", "conflicting types for 'x'"),
        ("uint8_t x; void x(void) { }", "", "'x' is already declared as a variable"),
        ("void x(void) { } void x(void) { }", "", "redefinition of 'x'"),
        ("", "uint8_t x; uint8_t x;", "redeclaration of 'x'"),
    ]);
}

#[test]
fn what_lower_has_no_code_for() {
    let s = "struct s { uint8_t x; }; struct s v, w; uint8_t x; uint8_t *p; uint8_t a[2], b[2]; void f(void) { }";
    all(&[
        (s, "x = f();", "a void value is used"),
        (s, "if (f()) x = 1;", "a number or a pointer is needed here, not void"),
        (s, "a[f()] = 1;", "a void value is used"),
        (s, "return 1;", "'return' with a value in a void function"),
        (s, "x = v;", "a number is needed here, not struct s"),
        (s, "v = 1;", "incompatible struct types"),
        (s, "v = (w = v);", "the value of a struct assignment"),
        (s, "x = (v = w).x;", "'.' needs a struct"),
        (s, "a = b;", "arrays cannot be assigned"),
        (s, "a++;", "arrays cannot be assigned"),
        (s, "--a;", "arrays cannot be assigned"),
        (s, "(void)x = 1;", "unexpected Assign"),
        (s, "++x++;", "the left side of an assignment must be a variable or an element"),
        (s, "x + 1 = 2;", "unexpected Assign"),
        (s, "p = &5;", "'&' needs a variable or an element"),
        (s, "*x = 1;", "'*' needs a pointer"),
        (s, "x[1] = 1;", "'[]' needs an array or a pointer"),
        (s, "p = p * 2;", "operator '*' does not work on pointers"),
        (s, "x = p == 1;", "a pointer can only be compared with a pointer or 0"),
        (s, "break;", "'break' outside a loop or switch"),
        (s, "switch (x) { case 1: continue; }", "'continue' outside a loop"),
        (s, "case 1: x = 1;", "labels that are not directly in the switch body"),
        (s, "x = a[x++] += 1;", "compound assignment to an lvalue with side effects"),
        ("void *p;", "p++;", "arithmetic on a pointer to an incomplete type"),
        ("enum e { A, B }; enum e v;", "v++;", "it takes only its enumerators"),
        ("struct s { uint8_t x; }; struct s f(void);", "f();", "return a struct by value"),
    ]);
}
