//! MIR → ca65 asm text driver.
//!
//! The per-function LIR is built by [`crate::backend::mir_codegen`] (compared with Java's by
//! `rustLirDiff`). This module puts it, as [`crate::lir::printer`] text, into the assembly modules
//! that asm::assembler, asm::linker and rom make a ROM of (compared by `rustRomDiff`); the
//! variables and constant data come from [`globals`].

pub mod asm_frames;
pub mod debug_info;
pub mod globals;

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use rust_mir::context_copies::Contexts;
use rust_mir::mir::Module;
use rust_mir::pass_limit::PassLimit;

use crate::backend::contexts::{self, Pages};
use crate::backend::mir_codegen::{self, CodegenError};
use crate::backend::module_timing::ModuleTiming;
use crate::backend::timing::Bound;
use crate::codegen::debug_info::SourceFiles;
use crate::lir::{LItem, LUnit, printer};
use crate::snes;
use crate::target::master_cycles::Code;

/// At most this many segments per assembly module, as Java has it (ca65 allows about 256).
const SEGMENTS_PER_MODULE: usize = 200;

/// The assembly of a program.
pub struct Modules {
    /// What goes into the ROM.
    pub modules: Vec<String>,
    /// The C bodies of the functions written in assembly, for the check of the assembly: one more
    /// module for a ROM of its own. `None` without such functions. Port of `MirCodeGen.checkModule`.
    pub check: Option<String>,
    /// [`mir_codegen::Emitted::checked_params`].
    pub checked_params: HashMap<String, Vec<i32>>,
    /// How long the functions take, also those without code.
    pub timing: ModuleTiming,
}

/// The program as ca65 text, in one module or, with more than 200 functions and constant objects,
/// in several: each starts with the prelude, the first has the variables. Port of the end of
/// `dampf.backend.MirCodeGen.generate`.
///
///
/// The functions in `without_code` are compiled but left out: inlined at every call, nothing
/// needs them in the ROM ([`rust_mir::reachable::need_code`]). `contexts`: which functions
/// interrupt handlers reach. `asm`: the best and worst case of each function written in assembly.
/// `debug_name` makes the name of a C file in the debug information from its path. `limit`: how many
/// applications of the passes may run.
pub fn emit_module(
    module: &Module,
    entry: &str,
    without_code: &HashSet<String>,
    code: &Code,
    contexts: &Contexts,
    asm: &HashMap<String, Bound>,
    debug_name: &dyn Fn(&str) -> String,
    limit: &PassLimit,
) -> Result<Modules, CodegenError> {
    if let Some(g) = module.globals.iter().find(|g| g.size > globals::MAX_OBJECT) {
        return Err(CodegenError::Fail(format!(
            "'{}' is {} bytes; objects can be at most 32 KB (docs/memory-map.md)", g.symbol, g.size)));
    }
    let globals = globals::emit(module, &code.ram_long.iter().cloned().collect());

    // the functions, then the constant objects: each in a segment of its own
    let mut segments: Vec<String> = Vec::new();
    let mut check_code = String::new();
    // the whole module at once: a caller's frame lies above those of the functions it calls
    let emitted = mir_codegen::emit_module_functions(module, code, contexts, asm, limit)?;
    let mut files = SourceFiles::default();
    for (f, lf) in module.functions.iter().zip(emitted.functions) {
        let Some(mut lf) = lf else { continue };
        files.rename(&mut lf, debug_name);
        if without_code.contains(&f.name) {
            continue;
        }
        let mut text = String::new();
        if f.name == entry {
            writeln!(text, "\n        .export dampf_entry").unwrap();
            writeln!(text, "dampf_entry = {entry}             ; the runtime calls this after start-up").unwrap();
        }
        writeln!(text).unwrap();
        if let Some(pos) = &f.pos {
            writeln!(text, "; ---- {}    ({pos})", f.name).unwrap();
        }
        writeln!(text, "        .segment \"C{}\"", f.name).unwrap();
        let unit = LUnit { items: vec![LItem::Function(lf)] };
        text.push_str(&printer::print_with(&unit, code));
        // (the C body of an assembly function is only for dampf's check of the assembly)
        if f.check_of.is_some() { check_code += &text } else { segments.push(text) }
    }
    segments.extend(globals.rom);

    let parts: Vec<&[String]> = segments.chunks(SEGMENTS_PER_MODULE).collect();
    let check = (!check_code.is_empty()).then(|| check_prelude(module, without_code) + &check_code);
    let modules = parts.iter().enumerate().map(|(m, part)| {
        let mut out = heading(m, parts.len(), code);
        out.push_str(&prelude(module, without_code, parts.len(), &files, &emitted.pages));
        if m == 0 {
            out.push_str(&asm_frames::emit(module));
            out.push_str(&globals.ram);
            out.push('\n');
            out.push_str(&contexts::handler_exports(contexts, &emitted.pages));
        }
        for segment in *part {
            out.push_str(segment);
            out.push('\n');
        }
        out
    }).collect();
    Ok(Modules { modules, check, checked_params: emitted.checked_params, timing: emitted.timing })
}

/// The comment on top of the assembly module `m` of `modules`.
fn heading(m: usize, modules: usize, code: &Code) -> String {
    let which = if modules > 1 { format!(" (module {} of {modules})", m + 1) } else { String::new() };
    let rom = if code.fast_rom { "FastROM" } else { "SlowROM" };
    format!("\
; Generated by dampf from MIR{which}.
; A/X/Y are 16 bit (A goes to 8 bit where SEP #$20 says so), DBR = ${:02X}; every value has a fixed place in dampf_frame.
; The column on the right: master cycles, the code in {rom} (a branch: not taken/taken; through a pointer: best-worst); a C line's sum as [ n mc ].

", snes::DATA_BANK)
}

const MODES_AND_RUNTIME: &str = "        .p816
        .smart  off
        .a16
        .i16
        .importzp dampf_regs, dampf_ptr
        .import dampf_mul16, dampf_mul32, dampf_udiv16, dampf_udiv32, dampf_sdiv32
";

fn global_directives(names: &[String]) -> String {
    names.chunks(8).map(|names| format!("        .global {}\n", names.join(", "))).collect()
}

fn scratch_registers() -> String {
    (0..=14).step_by(2).map(|r| format!("{:<3} = dampf_regs+{r}\n", format!("R{r}"))).collect()
}

/// What the module with the C bodies of the functions in assembly starts with.
fn check_prelude(module: &Module, without_code: &HashSet<String>) -> String {
    let all: Vec<String> = module.functions.iter().map(|f| &f.name).filter(|n| !without_code.contains(*n))
        .chain(module.globals.iter().map(|g| &g.symbol)).cloned().collect();
    format!("{MODES_AND_RUNTIME}{}{}dampf_frame = ${:04X}\n", global_directives(&all), scratch_registers(), snes::FRAME_START)
}

/// What every assembly module starts with, after the heading. Port of `MirCodeGen.prelude`.
fn prelude(module: &Module, without_code: &HashSet<String>, modules: usize, files: &SourceFiles, pages: &Pages) -> String {
    let mut out = MODES_AND_RUNTIME.to_string();
    if !pages.is_empty() {
        writeln!(out, "        .import dampf_mul16_soft, dampf_mul32_soft").unwrap();
    }
    if modules > 1 || module.functions.iter().any(|f| f.is_asm) {
        // (the assembly of DAMPF_ASM imports the globals and the places of its parameters)
        let all: Vec<String> = module.functions.iter()
            .filter(|f| f.check_of.is_none() && !without_code.contains(&f.name)).map(|f| f.name.clone())
            .chain(module.globals.iter().map(|g| g.symbol.clone()))
            .chain(module.functions.iter().filter(|f| f.is_asm).flat_map(asm_frames::places).map(|(symbol, _)| symbol))
            .collect();
        out.push_str(&global_directives(&all));
    }
    out.push_str(&files.directives());
    writeln!(out).unwrap();
    out.push_str(&scratch_registers());
    writeln!(out, "dampf_frame = ${0:04X}            ; the frames (compiled stack), ${0:04X}-${1:04X}; below $0100 in the direct page",
        snes::FRAME_START, snes::STACK - 1).unwrap();
    for (equate, (c, page)) in contexts::frame_equates(pages).lines().zip(pages) {
        writeln!(out, "{equate}        ; the {} context's frames, absolute; its direct page is ${page:04X}", c.name()).unwrap();
    }
    out
}

/// Emit the LIR text of every function in `module` (for the `rustLirDiff` harness). The output
/// is byte-identical to Java's `dampf.lir.LPrinter.print(unit, code)` on the same MIR, where
/// `unit` contains one `LFunction` per function in order, without those written in assembly but
/// with their C bodies — matches `java-side/LirDump`. A program with interrupt handlers begins with
/// the equates of its contexts' frames and direct pages.
///
/// [`CodegenError::Unsupported`] for a feature that is not ported, [`CodegenError::Fail`] for code
/// that would be wrong.
pub fn emit_module_lir_text(
    module: &Module, code: &Code, contexts: &Contexts, asm: &HashMap<String, Bound>,
) -> Result<String, CodegenError> {
    let emitted = mir_codegen::emit_module_functions(module, code, contexts, asm, &PassLimit::none())?;
    let mut text = contexts::frame_equates(&emitted.pages);
    for (c, page) in &emitted.pages {
        writeln!(text, "dampf_{}_dp = ${page:04X}", c.key()).unwrap();
    }
    let unit = LUnit {
        items: emitted.functions.into_iter().flatten().map(LItem::Function).collect(),
    };
    text.push_str(&printer::print_with(&unit, code));
    Ok(text)
}
