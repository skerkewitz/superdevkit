//! From the source files to the program's assembly: the order of the steps in
//! `dampf.Compiler.compile`.

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};

use dampf_rs::ast::{Function, I32, Type};
use dampf_rs::front_end::{self, Checked, Error, Source};
use dampf_rs::pp;
use dampf_rs::source::SourcePos;
use rust_mir::lower::{lower_with_assembly, mir_label};
use rust_mir::{optimizer, reachable};

use crate::asm::asm_function::SourceError;
use crate::asm_functions;
use crate::backend::mir_codegen::CodegenError;
use crate::backend::variable_banks;
use crate::codegen;
use crate::driver::{Failure, arguments::Arguments, paths};
use crate::target::master_cycles::Code;

/// The assembly modules of a program, and what to tell about it on standard error.
pub struct Assembly {
    pub modules: Vec<String>,
    pub warnings: Vec<String>,
}

pub fn compile(args: &Arguments) -> Result<Assembly, Failure> {
    let defaults = pp::Options::default();
    let headers_dir = args.headers_dir.as_ref().unwrap_or(&defaults.headers_dir);
    let sources: Vec<Source> = args.sources.iter().map(|path| Source {
        path: path.clone(),
        options: pp::Options {
            headers_dir: headers_dir.clone(),
            include_dirs: args.include_dirs.clone(),
            defines: args.defines_for(path),
        },
    }).collect();
    let checked = front_end::program(&sources).map_err(Failure::Program)?;
    let program = &checked.program;
    let entry = program.functions.iter().find(|f| f.name == args.entry && f.body.is_some()).ok_or_else(|| error(
        SourcePos { file: args.sources[0].clone().into(), line: 1, col: 1 },
        format!("entry function '{}' is not defined", args.entry)))?;
    let assembly_error = |e: SourceError| error(e.pos, e.message);
    let asm = asm_functions::collect(program, &args.entry, args.fast_rom).map_err(assembly_error)?;
    check_ported(&checked)?;
    asm_functions::check_interrupts(&asm, program).map_err(assembly_error)?;
    check_entry(entry)?;
    let entry = mir_label(&entry.label);

    let locals = asm_functions::locals(&asm);
    let mut module = catch_unwind(AssertUnwindSafe(|| lower_with_assembly(program, &locals)))
        .map_err(|_| Failure::NotPorted("a construct that the step from C to MIR does not know (see above)".to_string()))?;
    let from_asm = asm_functions::roots(&asm);
    let roots: Vec<&str> = from_asm.iter().map(String::as_str).chain([entry.as_str()]).collect();
    reachable::run(&mut module, &roots);
    optimizer::run(&mut module);
    // a function inlined at every call has no code in the ROM
    let need_code = reachable::need_code(&module, &roots);
    let without_code: HashSet<String> =
        module.functions.iter().map(|f| f.name.clone()).filter(|n| !need_code.contains(n)).collect();
    let code = Code::with_ram_long(args.fast_rom, variable_banks::second_bank(&module, &asm_functions::named(&asm)).map_err(Failure::Other)?);
    // relative to the debug file, so that Mesen finds the sources wherever the ROM is opened
    let folder = paths::normalized(&args.output_folder());
    let debug_name = |file: &str| match &args.headers_dir {
        None if file.starts_with(headers_dir.as_str()) => file.to_string(), // a header that is in no folder
        _ => paths::relative(&folder, &paths::normalized(&paths::absolute(file))),
    };
    let bounds = asm_functions::bounds(&asm);
    let mut modules = codegen::emit_module(&module, &entry, &without_code, &code, &bounds, &debug_name).map_err(|e| match e {
        CodegenError::Unsupported(what) => Failure::NotPorted(what),
        CodegenError::Fail(message) => Failure::Other(message),
    })?;
    let mut warnings: Vec<String> = budget_warning(&checked).into_iter().collect();
    for a in asm {
        warnings.push(format!("{}: warning: the assembly of '{}', {}, is not checked against its C body: not ported to the \
            Rust compiler yet", a.pos, a.name, a.file));
        modules.extend(a.text); // (a file with several functions once)
    }
    Ok(Assembly { modules, warnings })
}

fn error(pos: SourcePos, message: String) -> Failure {
    Failure::Program(vec![Error::at(pos, message)])
}

/// Refuses what would be compiled to wrong code: the parser reads over these attributes.
fn check_ported(checked: &Checked) -> Result<(), Failure> {
    match checked.attributes.iter().find(|a| a.name == "interrupt") {
        Some(a) => Err(Failure::NotPorted(format!("an interrupt handler (DAMPF_INTERRUPT), at {}", a.pos))),
        None => Ok(()),
    }
}

/// The runtime calls the entry without arguments and ignores a result.
fn check_entry(entry: &Function) -> Result<(), Failure> {
    let name = &entry.name;
    let int_main = name == "main" && entry.return_type == Type::Int(I32);
    if (entry.return_type == Type::Void || int_main) && entry.param_types.is_empty() {
        return Ok(());
    }
    Err(error(entry.pos.clone(), format!(
        "the entry function '{name}' must be 'void {name}(void)' (or 'int main(void)', whose result is ignored)")))
}

/// dampf refuses a function whose worst case is above its budget. The report that knows the worst
/// cases is not ported, so a program with budgets is told that nobody checked them.
fn budget_warning(checked: &Checked) -> Option<String> {
    let mut budgets = checked.attributes.iter().filter(|a| a.name == "budget");
    let first = budgets.next()?;
    Some(format!("{}: warning: the budgets of {} function(s) (DAMPF_BUDGET) are not checked, and there is no timing report: \
        not ported to the Rust compiler yet", first.pos, 1 + budgets.count()))
}
