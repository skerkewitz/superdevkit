//! Golden-ish printer test. Builds a small MIR module by hand and checks the text exactly.
//! The real byte-for-byte proof vs Java runs from the Gradle `dampfrMirTextDiff` task; this
//! file catches regressions in the printer when the Java side is not available.

use dampfr_mir::mir::*;
use dampfr_mir::printer::print;
use dampfr_frontend::source::SourcePos;
use std::sync::Arc;

fn pos(line: u32) -> SourcePos {
    SourcePos::new(Arc::new("t.c".into()), line, 1)
}

#[test]
fn global_scalar_with_init() {
    let mut m = Module::default();
    m.globals.push(Global {
        symbol: "_x".to_string(),
        size: 2,
        init: vec![Datum { offset: 0, size: 2, value: -1, symbol: None }],
        read_only: false,
    });
    assert_eq!(print(&m), "global @_x : 2 = [0: i16 -1]\n");
}

#[test]
fn simple_function_text() {
    let mut m = Module::default();
    let mut f = Function::new("_f".to_string(), MType::I32, Some(pos(1)));
    let a = f.add_param("a".to_string(), MType::I32);
    let entry = f.new_block(Some("entry"));
    let add = Instr {
        op: Op::Bin(BinOp::Add),
        ty: MType::I32,
        ops: vec![Value::Param(a), Value::constant(MType::I32, 1)],
        pos: pos(2),
        block: None,
    };
    let aid = f.add(entry, add);
    let ret = Instr {
        op: Op::Ret,
        ty: MType::Void,
        ops: vec![Value::Instr(aid)],
        pos: pos(3),
        block: None,
    };
    f.add(entry, ret);
    m.push_function(f);

    let expected = "\nfunc @_f(i32 %a) -> i32 {\nb0_entry:\n    %0 = add i32 %a, 1                          ; t.c:2\n    ret i32 %0                                  ; t.c:3\n}\n";
    assert_eq!(print(&m), expected);
}
