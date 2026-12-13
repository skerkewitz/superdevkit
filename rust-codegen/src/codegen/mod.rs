//! MIR → ca65 asm text driver.
//!
//! The per-function LIR is built by [`crate::backend::mir_codegen`] (compared with Java's by
//! `rustLirDiff`). This module puts it, as [`crate::lir::printer`] text, into the assembly modules
//! that asm::assembler, asm::linker and rom make a ROM of (compared by `rustRomDiff`); the
//! variables and constant data come from [`globals`].

pub mod asm_frames;
pub mod globals;

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use rust_mir::mir::Module;

use crate::backend::mir_codegen::{self, CodegenError};
use crate::backend::timing::Bound;
use crate::lir::{LItem, LUnit, printer};
use crate::snes;
use crate::target::master_cycles::Code;

/// At most this many segments per assembly module, as Java has it (ca65 allows about 256).
const SEGMENTS_PER_MODULE: usize = 200;

/// The program as ca65 text, in one module or, with more than 200 functions and constant objects,
/// in several: each starts with the prelude, the first has the variables. Port of the end of
/// `dampf.backend.MirCodeGen.generate`.
///
/// The functions in `without_code` are compiled but left out: inlined at every call, nothing
/// needs them in the ROM ([`rust_mir::reachable::need_code`]). `asm`: the best and worst case of
/// each function written in assembly.
pub fn emit_module(
    module: &Module,
    entry: &str,
    without_code: &HashSet<String>,
    code: &Code,
    asm: &HashMap<String, Bound>,
) -> Result<Vec<String>, CodegenError> {
    if let Some(g) = module.globals.iter().find(|g| g.size > globals::MAX_OBJECT) {
        return Err(CodegenError::Fail(format!(
            "'{}' is {} bytes; objects can be at most 32 KB (docs/memory-map.md)", g.symbol, g.size)));
    }
    let globals = globals::emit(module, &code.ram_long.iter().cloned().collect());

    // the functions, then the constant objects: each in a segment of its own
    let mut segments: Vec<String> = Vec::new();
    // the whole module at once: a caller's frame lies above those of the functions it calls
    let functions = mir_codegen::emit_module_functions(module, code, asm)?;
    for (f, lf) in module.functions.iter().zip(functions) {
        // (the C body of an assembly function is only for dampf's check of the assembly)
        let Some(lf) = lf.filter(|_| f.check_of.is_none() && !without_code.contains(&f.name)) else { continue };
        let mut text = String::new();
        if f.name == entry {
            writeln!(text, "\n        .export dampf_entry").unwrap();
            writeln!(text, "dampf_entry = {entry}             ; the runtime calls this after start-up").unwrap();
        }
        writeln!(text, "\n        .segment \"C{}\"", f.name).unwrap();
        let unit = LUnit { items: vec![LItem::Function(lf)] };
        text.push_str(&printer::print_with(&unit, code));
        segments.push(text);
    }
    segments.extend(globals.rom);

    let parts: Vec<&[String]> = segments.chunks(SEGMENTS_PER_MODULE).collect();
    Ok(parts.iter().enumerate().map(|(m, part)| {
        let mut out = prelude(module, without_code, parts.len());
        if m == 0 {
            out.push_str(&asm_frames::emit(module));
            out.push_str(&globals.ram);
            out.push('\n');
        }
        for segment in *part {
            out.push_str(segment);
            out.push('\n');
        }
        out
    }).collect())
}

/// What every assembly module starts with. Port of `MirCodeGen.prelude`, without the comments and
/// the debug information.
fn prelude(module: &Module, without_code: &HashSet<String>, modules: usize) -> String {
    let mut out = String::new();
    writeln!(out, "        .p816").unwrap();
    writeln!(out, "        .smart  off").unwrap();
    writeln!(out, "        .a16").unwrap();
    writeln!(out, "        .i16").unwrap();
    writeln!(out, "        .importzp dampf_regs, dampf_ptr").unwrap();
    writeln!(out, "        .import dampf_mul16, dampf_mul32, dampf_udiv16, dampf_udiv32, dampf_sdiv32").unwrap();
    if modules > 1 || module.functions.iter().any(|f| f.is_asm) {
        // (the assembly of DAMPF_ASM imports the globals and the places of its parameters)
        let all: Vec<String> = module.functions.iter()
            .filter(|f| f.check_of.is_none() && !without_code.contains(&f.name)).map(|f| f.name.clone())
            .chain(module.globals.iter().map(|g| g.symbol.clone()))
            .chain(module.functions.iter().filter(|f| f.is_asm).flat_map(asm_frames::places).map(|(symbol, _)| symbol))
            .collect();
        for names in all.chunks(8) {
            writeln!(out, "        .global {}", names.join(", ")).unwrap();
        }
    }
    writeln!(out).unwrap();
    for r in (0..=14).step_by(2) {
        writeln!(out, "{:<3} = dampf_regs+{r}", format!("R{r}")).unwrap();
    }
    writeln!(out, "dampf_frame = ${:04X}", snes::FRAME_START).unwrap();
    out
}

fn skip_reason(e: CodegenError) -> String {
    match e {
        CodegenError::Unsupported(m) => m,
        CodegenError::Fail(m) => m,
    }
}

/// Emit the LIR text of every function in `module` (for the `rustLirDiff` harness). The output
/// is byte-identical to Java's `dampf.lir.LPrinter.print(unit, code)` on the same MIR, where
/// `unit` contains one `LFunction` per function in order, without those written in assembly but
/// with their C bodies — matches `java-side/LirDump`.
///
/// Returns `Err(skip-reason)` when a feature outside slice-3c's scope is encountered.
pub fn emit_module_lir_text(module: &Module, code: &Code, asm: &HashMap<String, Bound>) -> Result<String, String> {
    let lfs = mir_codegen::emit_module_functions(module, code, asm).map_err(skip_reason)?;
    let unit = LUnit {
        items: lfs.into_iter().flatten().map(LItem::Function).collect(),
    };
    Ok(printer::print_with(&unit, code))
}
