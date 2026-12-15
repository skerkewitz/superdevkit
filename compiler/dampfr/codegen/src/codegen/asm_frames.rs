//! The frames of the functions written in assembly (DAMPF_ASM): equates for their parameters and
//! locals, which the assembly imports. Port of `MirCodeGen.asmFrames`.

use std::fmt::Write;

use dampfr_mir::mir::{Function, Module};

use crate::asm::asm_function::{LOCALS, param_bytes};
use crate::asm_functions::param_symbol;

/// The places of an assembly function: the symbol and the offset from dampf_frame of each
/// parameter, and of the locals last. The function is a leaf, so its frame starts at dampf_frame;
/// the parameters lie there in their order, 2 bytes for 8 and 16 bits, 4 for 32 bits and pointers.
pub fn places(f: &Function) -> Vec<(String, i32)> {
    let mut at = 0;
    let mut out = Vec::new();
    for p in &f.params {
        out.push((param_symbol(&f.name, &p.name), at));
        at += param_bytes(p.ty.size());
    }
    out.push((format!("{}{LOCALS}", f.name), at));
    out
}

/// The equates of every assembly function of `module`.
pub fn emit(module: &Module) -> String {
    let mut out = String::new();
    for f in module.functions.iter().filter(|f| f.is_asm) {
        writeln!(out, "\n{:36}; {}: hand-written assembly (DAMPF_ASM); its frame", "", f.name).unwrap();
        let notes = f.params.iter().map(|p| format!("parameter {} %{}", p.ty, p.name)).chain(["its locals".to_string()]);
        for ((symbol, at), note) in places(f).into_iter().zip(notes) {
            writeln!(out, "{symbol} = dampf_frame+{at}           ; {note}").unwrap();
        }
    }
    out
}
