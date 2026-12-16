//! A 16-bit load of which only one byte is used becomes a byte load (`passes::byte_loads`). The cases are those
//! of `dampf.mir.ByteLoadsTest`.

mod support;

use dampfr_mir::dead_code;
use dampfr_mir::passes::byte_loads;
use support::*;

const PROGRAM: &str = "\
global @_v : 6

func @_main() -> i16 {
b0_entry:
    %0 = ptradd @_v, i16 2
    store i16 @_v, -12345
    store i16 %0, 30000
    %1 = load i16 @_v
    %2 = lshr i16 %1, 8
    %3 = load i16 %0
    %4 = ashr i16 %3, 11
    %5 = load volatile i16 @_v
    %6 = lshr i16 %5, 8
    %7 = xor i16 %2, %4
    %8 = add i16 %7, %6
    ret i16 %8
}
";

#[test]
fn a_shifted_load_becomes_a_byte_load() {
    let plain = parse(PROGRAM);
    let mut m = parse(PROGRAM);
    assert!(byte_loads::run(function(&mut m, "_main")));
    verify(&m);
    let text = print(&m);
    assert!(text.contains("load i8"), "{text}");
    assert!(text.contains("sext i8"), "{text}");
    assert!(text.contains("load volatile i16"), "{text}"); // left alone
    dead_code::run(function(&mut m, "_main"));
    assert!(!byte_loads::run(function(&mut m, "_main"))); // nothing left to do
    assert_eq!(call(&plain, "_main", &[], 1000), call(&m, "_main", &[], 1000));
}

const BOTH_BYTES: &str = "\
global @_v : 2
global @_out : 2

func @_main() -> i16 {
b0_entry:
    store i16 @_v, 4660
    %0 = load i16 @_v
    %1 = trunc i16 %0 to i8
    %2 = ptradd @_out, i16 1
    store volatile i8 @_out, %1
    %3 = lshr i16 %0, 8
    %4 = trunc i16 %3 to i8
    store volatile i8 %2, %4
    %5 = load i16 @_out
    ret i16 %5
}
";

#[test]
fn a_value_read_for_both_its_bytes_becomes_two_byte_loads() {
    let plain = parse(BOTH_BYTES);
    let mut m = parse(BOTH_BYTES);
    assert!(byte_loads::run(function(&mut m, "_main")));
    dead_code::run(function(&mut m, "_main"));
    verify(&m);
    let text = print(&m);
    assert_eq!(2, count(&text, "load i8"), "{text}");
    assert!(!text.contains("load i16 @_v"), "{text}");
    assert_eq!(call(&plain, "_main", &[], 1000), call(&m, "_main", &[], 1000));
}
