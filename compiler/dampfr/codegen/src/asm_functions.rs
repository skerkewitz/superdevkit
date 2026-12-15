//! The functions of a program written in assembly (DAMPF_ASM): where their files are, what
//! [`asm_function`] found in them, and what the rest of the compiler needs to know of them. Port of
//! `dampf.AsmFunctions` and of what `dampf.Compiler` does with them.
//! The check of the assembly against its C body is [`crate::asm_check`].

use dampfr_frontend::collections::{HashMap, HashSet};
use dampfr_frontend::paths;
use std::path::PathBuf;

use dampfr_frontend::ast::{Function, Kind, Program, Type};
use dampfr_frontend::source::SourcePos;
use dampfr_mir::context_copies::Contexts;
use dampfr_mir::lower::{CHECK_PREFIX, mir_label};

use crate::asm::asm_function::{self, Analysis, LOCALS, Param, SourceError, Spec};
use crate::asm_check::{Param as CheckedParam, of_program};
use crate::backend::timing::Bound;

/// One function written in assembly.
#[derive(Debug)]
pub struct AsmFunction {
    /// Its name in C, and its label in MIR and in the assembly.
    pub name: String,
    pub label: String,
    /// Where the C file defines it.
    pub pos: SourcePos,
    /// Its file, as messages name it.
    pub file: String,
    /// The file's text; `None` where an earlier function has the same file.
    pub text: Option<String>,
    pub analysis: Analysis,
    /// What the check against the C body calls the function with, the bytes of its result, and the
    /// labels of the variables the C body reads or writes.
    pub params: Vec<CheckedParam>,
    pub result_size: usize,
    pub reads: HashSet<String>,
}

/// Finds, reads and analyses the program's assembly functions, in the program's order: those that
/// DAMPF_ASM declares, and those with a file in `replacements` (C name to file, `--replace`).
pub fn collect(
    program: &Program, entry: &str, fast_rom: bool, replacements: &HashMap<String, String>,
) -> Result<Vec<AsmFunction>, SourceError> {
    let mut out = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::default();
    for f in program.functions.iter().filter(|f| f.body.is_some()) {
        let error = |message: String| SourceError { pos: f.definition_pos.clone(), message };
        // as dampf shows it: the C file's folder resolved with the name, or the name as written
        let in_folder = |file: &String| paths::parent(&f.definition_pos.file).map_or_else(|| file.clone(), |p| paths::in_folder(&p, file));
        let (shown, hint) = match (replacements.get(&f.name), &f.asm_file) {
            (Some(file), _) => (file.clone(), ""),
            (None, Some(file)) => (in_folder(file), " (DAMPF_ASM names it relative to the C file)"),
            (None, None) => continue,
        };
        let path = PathBuf::from(&shown);
        check(f, entry)?;
        if !path.is_file() {
            return Err(error(format!("the assembly of '{}', {shown}, does not exist{hint}", f.name)));
        }
        let text = std::fs::read_to_string(&path).map_err(|e| error(format!("{shown}: {e}")))?;
        let spec = spec(program, f);
        let analysis = asm_function::analyse(&shown, &text, &spec, fast_rom)?;
        let first = seen.insert(path.canonicalize().unwrap_or(path));
        out.push(AsmFunction {
            name: f.name.clone(),
            label: spec.label,
            pos: f.definition_pos.clone(),
            file: shown,
            text: first.then_some(text),
            analysis,
            params: of_program::params(program, f),
            result_size: of_program::size_of(program, &f.return_type),
            reads: of_program::globals_of(program, f),
        });
    }
    Ok(out)
}

/// What an assembly function can be: not the entry, integers and pointers in and out.
fn check(f: &Function, entry: &str) -> Result<(), SourceError> {
    let error = |pos: &SourcePos, message: String| Err(SourceError { pos: pos.clone(), message });
    let number = |t: &Type| matches!(t, Type::Int(_) | Type::Enum { .. } | Type::Pointer { .. });
    if f.name == entry {
        return error(&f.definition_pos, format!("the entry function '{}' cannot be written in assembly", f.name));
    }
    if !number(&f.return_type) && !matches!(f.return_type, Type::Void) {
        return error(&f.definition_pos, format!("'{}' returns {}; a function written in assembly returns an integer, a \
            pointer or nothing", f.name, f.return_type.name()));
    }
    for p in &f.params {
        if !number(&p.ty) {
            return error(&p.pos, format!("the parameter '{}' is {}; a function written in assembly takes integers and \
                pointers", p.name, p.ty.name()));
        }
        let symbol = param_symbol(&mir_label(&f.label), &p.name);
        if symbol == format!("{}{LOCALS}", mir_label(&f.label)) {
            return error(&p.pos, format!("the parameter '{}' has the name of the locals' symbol {symbol} of an assembly \
                function; rename it", p.name));
        }
    }
    Ok(())
}

/// The symbol of the place of the parameter `name` of the function `label`.
pub fn param_symbol(label: &str, name: &str) -> String {
    format!("{label}__{name}")
}

fn spec(program: &Program, f: &Function) -> Spec {
    let label = mir_label(&f.label);
    let params = f.params.iter()
        .map(|p| Param { symbol: param_symbol(&label, &p.name), bytes: asm_function::param_bytes(of_program::size_of(program, &p.ty) as i32) }).collect();
    let mut other_frames = HashSet::default();
    for g in program.functions.iter().filter(|g| g.label != f.label && g.body.is_some()) {
        let other = mir_label(&g.label);
        other_frames.extend(g.params.iter().map(|p| param_symbol(&other, &p.name)));
        other_frames.extend(g.locals.iter().filter(|v| v.kind != Kind::StaticLocal).map(|v| mir_label(&v.label)));
        other_frames.insert(format!("{other}{LOCALS}"));
    }
    Spec { name: f.name.clone(), label, params, other_frames }
}

/// A function written in assembly may not be reached from an interrupt handler: its convention
/// (ADR-6FMATG2V) assumes the direct page 0 and its frame at dampf_frame in the main code's area,
/// where an interrupt context has its own page and frames, and its code may use the CPU's
/// multiplier, which interrupt code must not touch (ADR-6FM9TXV4).
pub fn check_interrupts(asm: &[AsmFunction], contexts: &Contexts, program: &Program) -> Result<(), SourceError> {
    for a in asm {
        let Some(kind) = contexts.reached_from.get(&a.label) else { continue };
        let handler = program.functions.iter().find(|h| h.interrupt == Some(*kind)).map_or("", |h| &h.name);
        return Err(SourceError { pos: a.pos.clone(), message: format!("'{}' is written in assembly ({}) and reached from the \
            {} handler '{handler}': an assembly function assumes the direct page 0 and the main code's frames and may use \
            the CPU's multiplier, so interrupt code cannot call it yet (docs/hints.md, DAMPF_ASM)",
            a.name, a.file, kind.name()) });
    }
    Ok(())
}

/// The bytes of locals of each function, by label, for [`dampfr_mir::lower::lower_with_assembly`].
pub fn locals(asm: &[AsmFunction]) -> HashMap<String, i32> {
    asm.iter().map(|a| (a.label.clone(), a.analysis.locals_bytes)).collect()
}

/// The best and worst case of each function, by label, for the code of its callers.
pub fn bounds(asm: &[AsmFunction]) -> HashMap<String, Bound> {
    asm.iter().map(|a| (a.label.clone(), Bound::new(a.analysis.best, a.analysis.worst))).collect()
}

/// What the program starts from besides its entry: the functions, their C bodies, and every C
/// symbol their assembly names.
pub fn roots(asm: &[AsmFunction]) -> HashSet<String> {
    let mut out = named(asm);
    for a in asm {
        out.insert(a.label.clone());
        out.insert(format!("{CHECK_PREFIX}{}", a.label));
    }
    out
}

/// The C symbols the assembly names. Such a variable stays in bank $7E, where a 16-bit address
/// reaches it.
pub fn named(asm: &[AsmFunction]) -> HashSet<String> {
    let symbol = |word: &&str| word.starts_with('_') && word[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    asm.iter().filter_map(|a| a.text.as_deref())
        .flat_map(|text| text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_'))
        .filter(symbol).map(str::to_string).collect()
}
