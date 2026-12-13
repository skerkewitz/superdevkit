//! What the fixtures `data_layout`, `data_second_bank` and `many_objects` do not cover: they are
//! compared with dampf's ROMs by `rustRomDiff`. The expected text is what
//! `dampf.backend.MirCodeGen.globals` writes.

use rust_mir::pass_limit::PassLimit;
use std::collections::HashMap;

use super::*;
use crate::backend::mir_codegen::CodegenError;
use crate::codegen::emit_module;
use rust_mir::context_copies::Contexts;
use crate::target::master_cycles::Code;
use rust_mir::parser::parse;

fn global(symbol: &str, size: i32, init: Vec<Datum>, read_only: bool) -> Global {
    Global { symbol: symbol.to_string(), size, init, read_only }
}

fn address(offset: i32, symbol: &str, value: i64) -> Datum {
    Datum { offset, size: 4, value, symbol: Some(symbol.to_string()) }
}

fn number(offset: i32, size: i32, value: i64) -> Datum {
    Datum { offset, size, value, symbol: None }
}

#[test]
fn an_address_carries_the_bank_of_what_it_points_to() {
    let module = Module {
        globals: vec![
            global("_rom", 2, vec![], true),
            global("_far", 2, vec![], false),
            global("_near", 2, vec![], false),
            global("_p", 13, vec![address(0, "_rom", 4), address(5, "_far", -2), address(9, "_near", -2)], false),
        ],
        ..Module::default()
    };
    let g = emit(&module, &HashSet::from(["_far".to_string()]));
    assert!(g.ram.ends_with("
        .segment \"DATA\"
_p:
        .word   .loword(_rom+4)
        .byte   ^(_rom+4), 0
        .byte   $00
        .word   .loword(_far-2)
        .byte   ^(_far-2), 0
        .word   _near-2
        .byte   $7E, 0                  ; bank $7E: RAM
"), "{}", g.ram);
    assert!(g.ram.contains("        .segment \"BSS7F\"\n_far:"));
    assert_eq!(g.rom, ["\n        .segment \"R_rom\"\n_rom:\n        .byte   $00,$00\n"]);
}

#[test]
fn numbers_are_little_endian_at_their_offsets_and_the_rest_is_zero() {
    let module = Module {
        globals: vec![global("_v", 18, vec![number(17, 1, -1), number(1, 4, 0x89AB_CDEF), number(6, 2, -2)], false)],
        ..Module::default()
    };
    assert_eq!(emit(&module, &HashSet::new()).ram, "
        .segment \"DATA\"
_v:
        .byte   $00,$EF,$CD,$AB,$89,$00,$FE,$FF,$00,$00,$00,$00,$00,$00,$00,$00
        .byte   $00,$FF
");
}

fn program(globals: &str) -> Module {
    parse(&format!("{globals}func @_main() -> void {{\nentry:\n    ret\n}}\n"))
}

#[test]
fn an_object_may_fill_a_bank_but_not_more() {
    let emit = |size: i32| emit_module(&program(&format!("global @_v : {size}\n")), "_main", &HashSet::new(), &Code::fast(), &Contexts::default(), &HashMap::new(), &str::to_string, &PassLimit::none());
    assert!(emit(0x8000).is_ok());
    assert!(matches!(emit(0x8001), Err(CodegenError::Fail(m)) if m.starts_with("'_v' is 32769 bytes")));
}

#[test]
fn two_hundred_segments_fill_a_module() {
    let with = |constants: i32| {
        let mut m = program("");
        m.globals = (0..constants).map(|i| global(&format!("_c{i}"), 1, vec![], true)).collect();
        emit_module(&m, "_main", &HashSet::new(), &Code::fast(), &Contexts::default(), &HashMap::new(), &str::to_string, &PassLimit::none()).unwrap().modules
    };
    let one = with(199);
    assert_eq!(one.len(), 1);
    assert!(!one[0].contains(".global"));
    let two = with(200);
    assert_eq!(two.len(), 2);
    // both know every symbol, and the code is in the first only
    assert!(two.iter().all(|m| m.contains("        .global _main, _c0, _c1,")));
    assert!(two[0].contains(".export dampf_entry") && !two[1].contains(".export dampf_entry"));
}
