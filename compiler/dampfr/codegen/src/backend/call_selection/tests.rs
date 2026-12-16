use super::*;
use crate::backend::frame_layout::FrameLayout;
use dampfr_frontend::source::SourcePos;
use dampfr_mir::analysis::ranges::Ranges;
use dampfr_mir::mir::{BlockId, Function, Instr, Op, Value};

fn pos() -> SourcePos {
    SourcePos::new(std::sync::Arc::new("t.c".to_string()), 1, 1)
}

fn fresh_fn(name: &str, result: MType) -> Function {
    let mut f = Function::new(name.to_string(), result, Some(pos()));
    f.new_block(Some("entry"));
    f
}

fn mk(function: Function) -> Selection {
    let ranges = Ranges::analyze(&function);
    let layout = FrameLayout::new(&function, &ranges);
    let mut s = Selection::new(function, ranges, layout);
    for (k, v) in s.layout.offset.clone() {
        s.place.insert(k, v);
    }
    s
}

fn mnemonics(s: &Selection) -> Vec<String> {
    s.out.unit.items.iter().filter_map(|i| match i {
        crate::lir::LItem::Instr(ii) => Some(ii.mnemonic.to_string()),
        _ => None,
    }).collect()
}

fn mod_with_callee(callee: Function) -> Module {
    let mut m = Module::default();
    m.push_function(callee);
    m
}

#[test]
fn call_void_no_args_emits_jsl() {
    let mut callee = Function::new("callee".into(), MType::Void, Some(pos()));
    callee.new_block(Some("e"));
    let m = mod_with_callee(callee);
    let mut caller = fresh_fn("main", MType::Void);
    let iid = caller.add(BlockId(0), Instr {
        op: Op::Call { callee: "callee".into() }, ty: MType::Void,
        ops: vec![],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(caller);
    let mut bases = CalleeFrames::new();
    bases.set("callee", 0);
    call(&mut s, &m, iid, &bases);
    assert_eq!(mnemonics(&s), vec!["jsl"]);
}

#[test]
fn call_i16_arg_emits_lda_sta_jsl() {
    let mut callee = Function::new("callee".into(), MType::Void, Some(pos()));
    callee.add_param("x".into(), MType::I16);
    callee.new_block(Some("e"));
    let m = mod_with_callee(callee);
    let mut caller = fresh_fn("main", MType::Void);
    let iid = caller.add(BlockId(0), Instr {
        op: Op::Call { callee: "callee".into() }, ty: MType::Void,
        ops: vec![Value::constant(MType::I16, 42)],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(caller);
    let mut bases = CalleeFrames::new();
    bases.set("callee", 0x40);
    call(&mut s, &m, iid, &bases);
    assert_eq!(mnemonics(&s), vec!["lda", "sta", "jsl"]);
}

#[test]
fn call_i32_arg_emits_two_words() {
    let mut callee = Function::new("callee".into(), MType::Void, Some(pos()));
    callee.add_param("x".into(), MType::I32);
    callee.new_block(Some("e"));
    let m = mod_with_callee(callee);
    let mut caller = fresh_fn("main", MType::Void);
    let iid = caller.add(BlockId(0), Instr {
        op: Op::Call { callee: "callee".into() }, ty: MType::Void,
        ops: vec![Value::constant(MType::I32, 0x10203040)],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(caller);
    let mut bases = CalleeFrames::new();
    bases.set("callee", 0x40);
    call(&mut s, &m, iid, &bases);
    assert_eq!(mnemonics(&s), vec!["lda", "sta", "lda", "sta", "jsl"]);
}

#[test]
fn call_asm_i8_result_masks() {
    // Assembly callee: no blocks. i8 result → mask with AND #$00FF after JSL.
    let mut callee = Function::new("asm".into(), MType::I8, Some(pos()));
    callee.is_asm = true;
    // intentionally no blocks → isAsm()
    let m = mod_with_callee(callee);
    let mut caller = fresh_fn("main", MType::I8);
    let iid = caller.add(BlockId(0), Instr {
        op: Op::Call { callee: "asm".into() }, ty: MType::I8,
        ops: vec![],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(caller);
    // Give the result instruction a place so sta can land somewhere.
    s.place.insert(FrameKey::Instr(iid), 0x10);
    let mut bases = CalleeFrames::new();
    bases.set("asm", 0);
    call(&mut s, &m, iid, &bases);
    let mnems = mnemonics(&s);
    assert!(mnems.contains(&"jsl".into()));
    assert!(mnems.contains(&"and".into()), "expected AND #$00FF for asm i8 result: {:?}", mnems);
}

#[test]
fn call_i32_result_stores_both_words() {
    let mut callee = Function::new("c".into(), MType::I32, Some(pos()));
    callee.new_block(Some("e"));
    let m = mod_with_callee(callee);
    let mut caller = fresh_fn("main", MType::I32);
    let iid = caller.add(BlockId(0), Instr {
        op: Op::Call { callee: "c".into() }, ty: MType::I32,
        ops: vec![],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut s = mk(caller);
    s.place.insert(FrameKey::Instr(iid), 0x20);
    let mut bases = CalleeFrames::new();
    bases.set("c", 0);
    call(&mut s, &m, iid, &bases);
    let mnems = mnemonics(&s);
    // jsl; sta <dest+0>; stx <dest+2>
    assert!(mnems.windows(3).any(|w| w == ["jsl", "sta", "stx"]), "{:?}", mnems);
}
