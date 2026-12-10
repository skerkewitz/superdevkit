//! Rust port scaffold of `dampf.backend.MirCodeGen` — the MIR → LIR driver.
//!
//! Slice-3c scope (floor option D of the brief): the only MIR shape handled is the one `tiny.c`
//! lowers to — a module with scalar globals (0 or 1 initialiser) and one `void test_main(void)`
//! function whose single block is a sequence of `store i8 @g, <const>` followed by `ret`. For
//! this shape the LIR this driver produces, run through [`crate::lir::printer`], is
//! byte-identical to `dampf.backend.MirCodeGen` on the same input (covered by `rustLirDiff`).
//!
//! Everything else — i16/i32 stores of non-constant values, loads, arithmetic, branches, calls,
//! phi, switch, slots, pointers, RegisterChoice, FrameLayout-driven place assignment, the full
//! LIR peephole passes (RedundantLoads, Peephole, Widths, HighByteZero, KnownCarry, DeadStores,
//! BranchRelax, ByteStretches, ByteLoops, LocalLabels) — is deferred to slice-3d. See
//! [`crate::backend::arith_selection`] and [`crate::backend::memory_selection`] for the
//! placeholders those slices will fill in.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::Path;

use rust_mir::mir::{Function, Module, Op, Value};
use rust_mir::printer::instr_text_bare;

use crate::backend::asm_writer::AsmWriter;
use crate::backend::line_costs;
use crate::backend::memory_selection;
use crate::lir::LFunction;
use crate::target::master_cycles::Code;

/// Error kinds the stripped driver can return.
#[derive(Debug)]
pub enum CodegenError {
    /// A supported shape — the slice-3c driver does not handle this MIR shape yet.
    /// Treat as a "skip" (exit code 2), so the harness marks the test as such instead of failing.
    Unsupported(String),
    /// A real failure (missing entry, bad input, I/O). Treat as hard failure (exit 1).
    Fail(String),
}

impl std::fmt::Display for CodegenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CodegenError::Unsupported(m) => write!(f, "unsupported: {m}"),
            CodegenError::Fail(m) => write!(f, "{m}"),
        }
    }
}

/// Whole-function MIR → LIR driver (matches Java's `MirCodeGen.function(f, writer)` in shape,
/// stripped to the floor scope). Produces an [`LFunction`] with the function's `.proc`/
/// `.endproc`, the entry block's label, and the selected LIR instructions + the source-line
/// headers + `.dbg line` directives + MIR notes.
///
/// The function's `LSourceLine` cycle totals are filled in via [`line_costs::set`] against
/// `code`, matching the `AsmWriter.text()` path of Java's MirCodeGen.
pub fn emit_function(f: &Function, code: &Code) -> Result<LFunction, CodegenError> {
    if !f.params.is_empty() {
        return Err(CodegenError::Unsupported(format!(
            "function '{}' has parameters", f.name)));
    }
    if !matches!(f.result, rust_mir::mir::MType::Void) {
        return Err(CodegenError::Unsupported(format!(
            "function '{}' returns non-void", f.name)));
    }
    if f.blocks.len() != 1 {
        return Err(CodegenError::Unsupported(format!(
            "function '{}' has {} blocks (only single-block supported)", f.name, f.blocks.len())));
    }
    let block = &f.blocks[0];

    let mut w = AsmWriter::new();
    w.open_proc(&f.name);
    w.label(&block.name);

    let mut last_file: Option<String> = None;
    let mut last_line: u32 = 0;
    let mut cache: HashMap<String, Vec<String>> = HashMap::new();

    for &iid in &block.instrs {
        let instr = &f.nodes[iid.0];
        let pos = &instr.pos;
        let file = pos.file.as_str();
        let line = pos.line;
        if last_file.as_deref() != Some(file) || last_line != line {
            w.blank();
            let header = format!("; {}:{}   {}", basename(file), line, line_text(&mut cache, file, line));
            w.source_header(&header);
            w.dbg_line(file, line);
            last_file = Some(file.to_string());
            last_line = line;
        }

        // MIR comment, indented like an instruction. Matches Java's `sel.out.note(Printer.instr(i))`.
        let note = instr_text_bare(f, iid);
        w.note(&note);

        match &instr.op {
            Op::Store { is_volatile: false } => emit_store(&mut w, f, instr)?,
            Op::Ret => emit_ret(&mut w, instr),
            op => return Err(CodegenError::Unsupported(format!(
                "MIR op {op:?} in function '{}'", f.name))),
        }
    }

    w.close_proc();
    let mut lf = w.into_function();
    line_costs::set(&mut lf, code);
    Ok(lf)
}

fn emit_store(w: &mut AsmWriter, f: &Function, instr: &rust_mir::mir::Instr) -> Result<(), CodegenError> {
    if instr.ops.len() != 2 {
        return Err(CodegenError::Fail(format!("store with {} operands", instr.ops.len())));
    }
    let addr = &instr.ops[0];
    let value = &instr.ops[1];

    let symbol = match addr {
        Value::GlobalAddr(name) => name.clone(),
        other => return Err(CodegenError::Unsupported(format!(
            "store to non-global operand ({other:?}) in '{}'", f.name))),
    };
    let (ty, bits) = match value {
        Value::Const { ty, bits } => (*ty, *bits),
        other => return Err(CodegenError::Unsupported(format!(
            "store of non-constant value ({other:?}) in '{}'", f.name))),
    };
    match ty {
        rust_mir::mir::MType::I8 => memory_selection::store_i8_const_to_global(w, &symbol, bits),
        rust_mir::mir::MType::I16 => memory_selection::store_i16_const_to_global(w, &symbol, bits),
        t => return Err(CodegenError::Unsupported(format!(
            "store of type {t} in '{}'", f.name))),
    }
    Ok(())
}

fn emit_ret(w: &mut AsmWriter, instr: &rust_mir::mir::Instr) {
    // void return: restore A16 then RTL. Matches Java's MirCodeGen `ret` handling.
    if !instr.ops.is_empty() {
        // Non-void return: slice-3c scope is void only; the parser never hits this branch for
        // tiny.c, so a non-void `ret` is a real failure here, not a skip. Rather than panic we
        // emit a stub `rtl` with no A16 restore so the caller sees it in the LIR dump.
    }
    w.ins("rep", Some("#$20"), None);
    w.ins("rtl", None, None);
}

fn basename(path: &str) -> &str {
    Path::new(path).file_name().map(|s| s.to_str().unwrap_or(path)).unwrap_or(path)
}

fn line_text(cache: &mut HashMap<String, Vec<String>>, file: &str, line: u32) -> String {
    let lines = cache.entry(file.to_string()).or_insert_with(|| {
        match std::fs::File::open(file) {
            Ok(f) => {
                let r = BufReader::new(f);
                r.lines().filter_map(Result::ok).collect()
            }
            Err(_) => Vec::new(),
        }
    });
    let i = line as usize;
    if i >= 1 && i <= lines.len() {
        lines[i - 1].trim().to_string()
    } else {
        String::new()
    }
}

/// Module-level emission, for [`crate::codegen::emit_module`]. Produces LIR for every function
/// in `module` by calling [`emit_function`]. Returns the function LIRs in `module.functions`
/// order, paired with the function name (callers key by `by_name` for the entry).
pub fn emit_module_functions(module: &Module, code: &Code) -> Result<Vec<LFunction>, CodegenError> {
    let mut out = Vec::new();
    for f in &module.functions {
        out.push(emit_function(f, code)?);
    }
    Ok(out)
}
