//! Rust port of `dampf.backend.CallSelection` (44 LOC Java) — instruction selection for
//! function calls.
//!
//! For each argument word the selector either skips (argument was computed directly into the
//! callee's parameter place) or emits `lda` + `sta` into that place. Then `jsl <callee>`; if
//! the callee is an assembly function returning i8, mask the result to the low byte
//! (DAMPF_ASM convention); for non-void results, store the primary word (A) and, for i32/ptr,
//! store the high word from X.
//!
//! The Rust port takes an explicit `Module` reference; Java accesses the module through
//! `sel.gen.module` and `MirCodeGen`'s back-pointer.

use dampfr_mir::mir::{InstrId, MType, Module, Op, Value};

use crate::backend::arith_selection;
use crate::backend::frame_layout::{FrameKey, FrameLayout};
use crate::backend::selection::{self as sel_mod, Selection};
use crate::lir::{LOperand, Mem};

/// Select the LIR for a call. Java: `CallSelection.call(Instr.Call c)`.
pub fn call(sel: &mut Selection, module: &Module, iid: InstrId, callee_bases: &CalleeFrames) {
    let instr = sel.function.nodes[iid.0].clone();
    let callee_name = match &instr.op {
        Op::Call { callee } => callee.clone(),
        _ => panic!("call_selection::call on non-call op"),
    };
    let callee = module.function(&callee_name)
        .unwrap_or_else(|| panic!("call of '{callee_name}', which has no MIR"));

    // Pre-compute each parameter's absolute frame offset at the callee's base.
    let callee_base = callee_bases.base_of(&callee_name)
        .unwrap_or_else(|| panic!("no base for callee '{callee_name}'"));

    for (k, arg) in instr.ops.iter().cloned().enumerate() {
        let p = &callee.params[k];
        let p_type = p.ty;
        let words_p = sel_mod::words(p_type) as i32;
        for w in 0..words_p {
            let param_place = param_place_of(sel, callee, callee_base, k, w);
            let arg_op = sel.operand_of(&arg, w);
            // Skip if the arg is a stored instruction whose place is already the callee's
            // param place (the "arguments-in-place" fast path). Match Java's `.equals`
            // (structural Mem compare ignoring the per-operand `Owner`): the caller's own
            // place for an argumentOf-marked value uses the caller's `Owner` key `i<iid>`
            // and the callee's param uses `c_<callee>_p<k>`, but both name the same frame
            // byte and the copy is redundant.
            if let Value::Instr(aiid) = &arg {
                if arith_selection::stored(*aiid, sel) {
                    if let LOperand::Mem(arg_mem) = &arg_op {
                        if arg_mem == &param_place {
                            continue;
                        }
                    }
                }
            }
            sel.ins("lda", Some(arg_op));
            sel.ins("sta", Some(LOperand::Mem(param_place)));
        }
    }

    sel.ins("jsl", Some(LOperand::Label(crate::lir::Label::new(callee_name.clone()))));

    if callee.is_asm && instr.ty == MType::I8 {
        // Assembly functions put their i8 result in the low byte of A; mask the high byte.
        sel.ins("and", Some(LOperand::Imm(sel_mod::imm(0xFF))));
    }
    if instr.ty != MType::Void {
        sel.result(iid, 0);
        if sel_mod::words(instr.ty) == 2 {
            let hi = sel.dest_of(iid, 1);
            sel.ins("stx", Some(LOperand::Mem(hi)));
        }
    }
}

/// Where a callee's parameter lives: its own callee frame base offset plus the parameter's
/// offset inside that frame. Java computes this through `sel.placeOf(p, w)` because the
/// Selection sees every function's places in one combined map; our Rust Selection only holds
/// the current function's places, so we take the callee's frame layout as an argument.
fn param_place_of(sel: &Selection, callee: &dampfr_mir::mir::Function, callee_base: i32, k: usize, w: i32) -> Mem {
    // Use the callee's own FrameLayout to find the param's offset within its frame, then add
    // the callee's base.
    let ranges = dampfr_mir::analysis::ranges::Ranges::analyze(callee);
    let layout = FrameLayout::new(callee, &ranges);
    let pid = dampfr_mir::mir::ParamId(k);
    let pin = *layout.offset.get(&FrameKey::Param(pid))
        .unwrap_or_else(|| panic!("no param place in callee '{}'", callee.name));
    let off = callee_base + pin + 2 * w;
    // Owner key must be globally unique (callee name + param index); Java keys by
    // `Value.Param` identity. A plain `"p{pi}"` would collide with the caller's own `p<pi>`
    // and confuse `PlaceColouring.analyse`, which maps every owner key to one `Place`.
    sel.at(off).owned(crate::lir::Owner {
        key: format!("c_{}_p{}", callee.name, pid.0).into(),
        incoming: false,
        word: 2 * w,
    })
}

/// Where each callee function's frame begins (byte offset from the entry function's frame
/// base). The MirCodeGen driver computes this from the call graph (`MirCodeGen.base`); the
/// test harness here uses a precomputed map.
#[derive(Default, Debug, Clone)]
pub struct CalleeFrames {
    bases: dampfr_frontend::collections::HashMap<String, i32>,
}

impl CalleeFrames {
    pub fn new() -> Self { Self::default() }
    pub fn set(&mut self, callee: &str, base: i32) { self.bases.insert(callee.to_string(), base); }
    pub fn base_of(&self, callee: &str) -> Option<i32> { self.bases.get(callee).copied() }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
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
}
