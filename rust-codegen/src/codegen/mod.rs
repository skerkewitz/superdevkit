//! MIR → ca65 asm text driver.
//!
//! Slice-3c: the per-function LIR is built by [`crate::backend::mir_codegen`]
//! (byte-identical to `dampf.backend.MirCodeGen` on the shape `tiny.c` lowers to; covered by
//! `rustLirDiff`). This module wraps the per-function LIR into a module-level ca65 asm text —
//! prelude + globals + functions + `dampf_entry = <label>` — that assembles to the same bytes
//! as Java's output (covered by `rustRomDiff`).
//!
//! The LIR structures for a function round-trip through [`crate::lir::printer`] to text, which
//! the asm pipeline (asm::assembler → asm::linker → rom) reads. The slice-2 codegen emitted
//! ca65 text directly without ever constructing LIR structures; slice-3c unifies the two paths
//! so the LIR and ROM harnesses exercise the same selector.
//!
//! Scope — same as the slice-2 codegen it replaces, same as the floor-option
//! [`crate::backend::mir_codegen`]:
//! * Globals: scalar 1 or 2 bytes, BSS (zero-init) or DATA (constant byte/word init).
//! * One function: `void test_main(void)`, single block, body = `store i8 @g, <const>` + `ret`.
//!
//! Anything else → `Err`, propagated to the CLI as exit 2 (skip).

use std::collections::HashSet;
use std::fmt::Write;

use rust_mir::mir::{self, Module};

use crate::backend::mir_codegen::{self, CodegenError};
use crate::lir::{LItem, LUnit, printer};
use crate::target::master_cycles::Code;

/// Emit the module's full ca65 asm text (prelude + globals + functions + entry equate).
///
/// The functions in `without_code` are compiled but left out: inlined at every call, nothing
/// needs them in the ROM ([`rust_mir::reachable::need_code`]).
///
/// Returns `Err(skip-reason)` when a feature outside slice-3c's scope is encountered, matching
/// the slice-2 behaviour (the CLI turns these into exit 2).
pub fn emit_module(module: &Module, entry: &str, without_code: &HashSet<String>, code: &Code) -> Result<String, String> {
    let mut out = String::new();

    writeln!(out, "        .p816").unwrap();
    writeln!(out, "        .smart  off").unwrap();
    writeln!(out, "        .a16").unwrap();
    writeln!(out, "        .i16").unwrap();
    writeln!(out, "        .importzp dampf_regs, dampf_ptr").unwrap();
    writeln!(out, "        .import dampf_mul16, dampf_mul32, dampf_udiv16, dampf_udiv32, dampf_sdiv32").unwrap();
    writeln!(out).unwrap();
    writeln!(out, "R0  = dampf_regs+0").unwrap();
    writeln!(out, "R2  = dampf_regs+2").unwrap();
    writeln!(out, "R4  = dampf_regs+4").unwrap();
    writeln!(out, "R6  = dampf_regs+6").unwrap();
    writeln!(out, "R8  = dampf_regs+8").unwrap();
    writeln!(out, "R10 = dampf_regs+10").unwrap();
    writeln!(out, "R12 = dampf_regs+12").unwrap();
    writeln!(out, "R14 = dampf_regs+14").unwrap();
    writeln!(out, "dampf_frame = $0020").unwrap();
    writeln!(out).unwrap();

    for g in &module.globals {
        emit_global(&mut out, g)?;
    }
    writeln!(out).unwrap();

    writeln!(out, "        .export dampf_entry").unwrap();
    writeln!(out, "dampf_entry = {entry}").unwrap();
    writeln!(out).unwrap();

    // the whole module at once: a caller's frame lies above those of the functions it calls
    let functions = mir_codegen::emit_module_functions(module, code).map_err(skip_reason)?;
    for (f, lf) in module.functions.iter().zip(functions) {
        if without_code.contains(&f.name) {
            continue;
        }
        let name = f.name.strip_prefix('_').unwrap_or(&f.name);
        writeln!(out, "        .segment \"C_{name}\"").unwrap();
        let unit = LUnit { items: vec![LItem::Function(lf)] };
        out.push_str(&printer::print_with(&unit, code));
        writeln!(out).unwrap();
    }
    Ok(out)
}

fn emit_global(out: &mut String, g: &mir::Global) -> Result<(), String> {
    if g.read_only {
        return Err(format!("read-only global '{}' not supported", g.symbol));
    }
    if g.size != 1 && g.size != 2 {
        return Err(format!(
            "global '{}' is {} bytes (only 1 or 2 supported)", g.symbol, g.size));
    }
    if g.init.is_empty() {
        writeln!(out, "        .segment \"BSS\"").unwrap();
        writeln!(out, "{}:     .res    {}", g.symbol, g.size).unwrap();
        writeln!(out).unwrap();
        Ok(())
    } else {
        writeln!(out, "        .segment \"DATA\"").unwrap();
        writeln!(out, "{}:", g.symbol).unwrap();
        for d in &g.init {
            if d.symbol.is_some() {
                return Err(format!("symbolic init for '{}' not supported", g.symbol));
            }
            match d.size {
                1 => writeln!(out, "        .byte   ${:02X}", d.value as u8).unwrap(),
                2 => writeln!(out, "        .word   ${:04X}", d.value as u16).unwrap(),
                n => return Err(format!("init datum size {n} not supported")),
            }
        }
        writeln!(out).unwrap();
        Ok(())
    }
}

fn skip_reason(e: CodegenError) -> String {
    match e {
        CodegenError::Unsupported(m) => m,
        CodegenError::Fail(m) => m,
    }
}

/// Emit the LIR text of every function in `module` (for the `rustLirDiff` harness). The output
/// is byte-identical to Java's `dampf.lir.LPrinter.print(unit, code)` on the same MIR, where
/// `unit` contains one `LFunction` per function in order — matches `java-side/LirDump`.
///
/// Returns `Err(skip-reason)` when a feature outside slice-3c's scope is encountered.
pub fn emit_module_lir_text(module: &Module, code: &Code) -> Result<String, String> {
    let lfs = mir_codegen::emit_module_functions(module, code).map_err(skip_reason)?;
    let unit = LUnit {
        items: lfs.into_iter().map(LItem::Function).collect(),
    };
    Ok(printer::print_with(&unit, code))
}
