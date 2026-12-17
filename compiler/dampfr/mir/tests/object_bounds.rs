//! The MIR interpreter stops a program that reads or writes outside the global or frame slot an address is based
//! on, as it stops one whose hint does not hold: such an access is undefined in C, and the code generator may rely
//! on it never happening (ADR-6F8NBESR). The cases of `dampf.mir.ObjectBoundsTest`.

mod support;

use dampfr_mir::interpret::Interpreter;
use support::*;

const PROGRAM: &str = "\
global @_t : 10
global @_u : 2

func @_get(i16 %i) -> i8 {
b0_entry:
    %0 = ptradd @_t, i16 %i
    %1 = load i8 %0
    ret i8 %1
}

func @_put(i16 %i) -> void {
b0_entry:
    %0 = ptradd @_t, i16 %i
    %1 = ptradd %0, i16 1
    store i16 %1, 7
    ret
}
";

#[test]
fn an_access_inside_its_object_runs() {
    let m = parse(PROGRAM);
    let mut interpreter = Interpreter::new(&m, 1000);
    assert_eq!(interpreter.call("_get", vec![9]), 0);
    interpreter.call("_put", vec![7]); // bytes 8 and 9
    assert_eq!(interpreter.call("_get", vec![8]), 7);
}

/// The message of the panic of `name(i)`.
fn stops(name: &str, i: i64) -> String {
    let m = parse(PROGRAM);
    let e = std::panic::catch_unwind(|| Interpreter::new(&m, 1000).call(name, vec![i])).unwrap_err();
    e.downcast_ref::<String>().cloned().unwrap_or_default()
}

#[test]
fn an_access_outside_its_object_stops() {
    for i in [10, 0xFFFF, 400] {
        let message = stops("_get", i);
        assert!(message.contains("outside its object"), "{message}");
    }
    // a 16-bit store whose second byte is past the end
    assert_eq!(stops("_put", 8), "an access outside its object: store i16 %1, 7 at offset 9 of 10 bytes (:0:0)");
}
