//! MIR → ca65 asm text driver.
//!
//! The per-function LIR is built by [`crate::backend::mir_codegen`] (compared with Java's by
//! `rustLirDiff`). This module puts it, as [`crate::lir::printer`] text, into the assembly modules
//! that asm::assembler, asm::linker and rom make a ROM of (compared by `rustRomDiff`); the
//! variables and constant data come from [`globals`].

pub mod globals;

use std::collections::HashSet;
use std::fmt::Write;

use rust_mir::context_copies::Contexts;
use rust_mir::mir::Module;

use crate::backend::contexts::{self, Pages};
use crate::backend::mir_codegen::{self, CodegenError};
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
/// needs them in the ROM ([`rust_mir::reachable::need_code`]).
pub fn emit_module(
    module: &Module, entry: &str, without_code: &HashSet<String>, code: &Code, contexts: &Contexts,
) -> Result<Vec<String>, CodegenError> {
    if let Some(g) = module.globals.iter().find(|g| g.size > globals::MAX_OBJECT) {
        return Err(CodegenError::Fail(format!(
            "'{}' is {} bytes; objects can be at most 32 KB (docs/memory-map.md)", g.symbol, g.size)));
    }
    let globals = globals::emit(module, &code.ram_long.iter().cloned().collect());

    // the functions, then the constant objects: each in a segment of its own
    let mut segments: Vec<String> = Vec::new();
    // the whole module at once: a caller's frame lies above those of the functions it calls
    let emitted = mir_codegen::emit_module_functions(module, code, contexts)?;
    for (f, lf) in module.functions.iter().zip(emitted.functions) {
        if without_code.contains(&f.name) {
            continue;
        }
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
        let mut out = prelude(module, without_code, parts.len(), &emitted.pages);
        if m == 0 {
            out.push_str(&globals.ram);
            out.push('\n');
            out.push_str(&contexts::handler_exports(contexts, &emitted.pages));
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
fn prelude(module: &Module, without_code: &HashSet<String>, modules: usize, pages: &Pages) -> String {
    let mut out = String::new();
    writeln!(out, "        .p816").unwrap();
    writeln!(out, "        .smart  off").unwrap();
    writeln!(out, "        .a16").unwrap();
    writeln!(out, "        .i16").unwrap();
    writeln!(out, "        .importzp dampf_regs, dampf_ptr").unwrap();
    writeln!(out, "        .import dampf_mul16, dampf_mul32, dampf_udiv16, dampf_udiv32, dampf_sdiv32").unwrap();
    if !pages.is_empty() {
        writeln!(out, "        .import dampf_mul16_soft, dampf_mul32_soft").unwrap();
    }
    if modules > 1 {
        let all: Vec<&str> = module.functions.iter().map(|f| f.name.as_str()).filter(|n| !without_code.contains(*n))
            .chain(module.globals.iter().map(|g| g.symbol.as_str())).collect();
        for names in all.chunks(8) {
            writeln!(out, "        .global {}", names.join(", ")).unwrap();
        }
    }
    writeln!(out).unwrap();
    for r in (0..=14).step_by(2) {
        writeln!(out, "{:<3} = dampf_regs+{r}", format!("R{r}")).unwrap();
    }
    writeln!(out, "dampf_frame = ${:04X}", snes::FRAME_START).unwrap();
    out.push_str(&contexts::frame_equates(pages));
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
/// `unit` contains one `LFunction` per function in order — matches `java-side/LirDump`. A program
/// with interrupt handlers begins with the equates of its contexts' frames and direct pages.
///
/// Returns `Err(skip-reason)` when a feature outside slice-3c's scope is encountered.
pub fn emit_module_lir_text(module: &Module, code: &Code, contexts: &Contexts) -> Result<String, String> {
    let emitted = mir_codegen::emit_module_functions(module, code, contexts).map_err(skip_reason)?;
    let mut text = contexts::frame_equates(&emitted.pages);
    for (c, page) in &emitted.pages {
        writeln!(text, "dampf_{}_dp = ${page:04X}", c.key()).unwrap();
    }
    let unit = LUnit {
        items: emitted.functions.into_iter().map(LItem::Function).collect(),
    };
    text.push_str(&printer::print_with(&unit, code));
    Ok(text)
}
