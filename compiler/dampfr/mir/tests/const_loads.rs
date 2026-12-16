//! A load from a constant global at a constant place becomes the value there (`passes::const_loads`). The
//! cases are those of `dampf.mir.ConstLoadsTest`.

mod support;

use dampfr_mir::dead_code;
use dampfr_mir::passes::const_loads;
use support::*;

const GLOBALS: &str = "\
global @_t : 6 const = [0: i8 1, 1: i8 -56, 2: i16 -2, 4: i8 7]
global @_l : 8 const = [0: i32 305419896, 6: i8 255]
global @_p : 4 const = [0: ptr @_t+2]
global @_v : 2 = [0: i16 1000]
";

/// A function `_f() -> type` that returns the load at `address`.
fn load(ty: &str, address: &str, is_volatile: bool) -> String {
    let volatile = if is_volatile { "volatile " } else { "" };
    format!("{GLOBALS}\nfunc @_f() -> {ty} {{\nb0_entry:\n    %0 = ptradd {address}\n    %1 = load {volatile}{ty} %0\n    ret {ty} %1\n}}\n")
}

fn folds(text: &str, folded: bool) {
    let plain = parse(text);
    let mut changed = parse(text);
    assert_eq!(folded, with_module(&mut changed, "_f", const_loads::run), "{text}");
    dead_code::run(function(&mut changed, "_f"));
    verify(&changed);
    assert_eq!(!folded, has_load(&changed.functions[0]), "{}", print(&changed));
    assert_eq!(call(&plain, "_f", &[], u64::MAX), call(&changed, "_f", &[], u64::MAX), "{}", print(&changed));
}

/// The pass leaves the load alone (out of bounds the interpreter would refuse to run it).
fn stays(text: &str) {
    let mut m = parse(text);
    assert!(!with_module(&mut m, "_f", const_loads::run), "{}", print(&m));
    assert!(has_load(&m.functions[0]));
}

#[test]
fn every_width_and_sign() {
    folds(&load("i8", "@_t, i16 1", false), true);
    folds(&load("i16", "@_t, i16 2", false), true);
    folds(&load("i16", "@_t, i16 1", false), true); // the high byte of one datum, the low of the next
    folds(&load("i32", "@_l, i32 0", false), true);
    folds(&load("i32", "@_l, i16 4", false), true); // bytes no datum gives are 0
    folds(&load("i16", "@_t, i16 4", false), true);
}

#[test]
fn what_stays() {
    stays(&load("i16", "@_t, i16 5", false)); // past the end
    stays(&load("i8", "@_t, i16 -1", false)); // before the start
    folds(&load("i8", "@_t, i16 0", true), false); // volatile
    folds(&load("i16", "@_v, i16 0", false), false); // not constant
    folds(&load("i16", "@_p, i16 0", false), false); // an address
}

#[test]
fn chains_of_constant_offsets() {
    folds(&format!("{GLOBALS}
func @_f() -> i8 {{
b0_entry:
    %0 = ptradd @_t, i16 2
    %1 = ptradd %0, i32 2
    %2 = load i8 %1
    ret i8 %2
}}
"), true);
}

#[test]
fn a_variable_index_stays() {
    stays(&format!("{GLOBALS}
func @_f(i16 %i) -> i8 {{
b0_entry:
    %0 = ptradd @_t, i16 %i
    %1 = load i8 %0
    ret i8 %1
}}
"));
}
