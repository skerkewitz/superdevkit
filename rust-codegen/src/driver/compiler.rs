//! From the source files to the program's assembly: the front end over all of them, then
//! [`program::compile`].

use dampf_rs::front_end::{self, Checked, Error, Source};
use dampf_rs::pp;
use dampf_rs::source::SourcePos;

use crate::driver::{Failure, arguments::Arguments, paths};
use crate::program::{self, Assembly};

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
    let budgets = budget_warning(&checked);
    if !checked.program.functions.iter().find(|f| f.name == args.entry).is_some_and(|f| f.body.is_some()) {
        let start = SourcePos { file: args.sources[0].clone().into(), line: 1, col: 1 };
        return Err(error(start, format!("entry function '{}' is not defined", args.entry)));
    }
    // relative to the debug file, so that Mesen finds the sources wherever the ROM is opened
    let folder = paths::normalized(&args.output_folder());
    let debug_name = |file: &str| match &args.headers_dir {
        None if file.starts_with(headers_dir.as_str()) => file.to_string(), // a header that is in no folder
        _ => paths::relative(&folder, &paths::normalized(&paths::absolute(file))),
    };
    let mut assembly = program::compile(checked.program, &args.entry, args.fast_rom, &debug_name).map_err(|e| match e {
        program::Error::Program(pos, message) => error(pos, message),
        program::Error::NotPorted(what) => Failure::NotPorted(what),
        program::Error::Other(message) => Failure::Other(message),
    })?;
    let warnings = checked.warnings.iter().map(|(pos, message)| format!("{pos}: warning: {message}"));
    assembly.warnings.splice(..0, warnings.chain(budgets));
    Ok(assembly)
}

fn error(pos: SourcePos, message: String) -> Failure {
    Failure::Program(vec![Error::at(pos, message)])
}

/// dampf refuses a function whose worst case is above its budget. The report that knows the worst
/// cases is not ported, so a program with budgets is told that nobody checked them.
fn budget_warning(checked: &Checked) -> Option<String> {
    let mut budgets = checked.attributes.iter().filter(|a| a.name == "budget");
    let first = budgets.next()?;
    Some(format!("{}: warning: the budgets of {} function(s) (DAMPF_BUDGET) are not checked, and there is no timing report: \
        not ported to the Rust compiler yet", first.pos, 1 + budgets.count()))
}
