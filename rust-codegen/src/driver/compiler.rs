//! From the source files to the program's assembly: the front end over all of them, then
//! [`program::compile`].

use dampf_rs::front_end::{self, Checked, Error, Source};
use dampf_rs::pp;
use dampf_rs::source::SourcePos;

use crate::driver::{Failure, arguments::Arguments, paths};
use crate::program::{self, Assembly, Options};
use rust_mir::pass_limit::PassLimit;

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
    let options = Options {
        entry: args.entry.clone(),
        fast_rom: args.fast_rom,
        replacements: args.replacements.iter().cloned().collect(),
        pass_limit: PassLimit::new(args.pass_limit, args.base_name()),
    };
    let defined = |name: &str| checked.program.functions.iter().find(|f| f.name == name).is_some_and(|f| f.body.is_some());
    if !defined(&args.entry) {
        return Err(error(start(args), format!("entry function '{}' is not defined", args.entry)));
    }
    if let Some((name, _)) = args.replacements.iter().find(|(name, _)| !defined(name)) {
        return Err(error(start(args), format!("--replace {name}: there is no function '{name}' to replace")));
    }
    // relative to the debug file, so that Mesen finds the sources wherever the ROM is opened
    let folder = paths::normalized(&args.output_folder());
    let debug_name = |file: &str| match &args.headers_dir {
        None if file.starts_with(headers_dir.as_str()) => file.to_string(), // a header that is in no folder
        _ => paths::relative(&folder, &paths::normalized(&paths::absolute(file))),
    };
    let mut assembly = program::compile(checked.program, &options, &debug_name)?;
    assembly.warnings.extend(budgets);
    Ok(assembly)
}

/// Where an error is that concerns the command line and the program as a whole.
fn start(args: &Arguments) -> SourcePos {
    SourcePos { file: args.sources[0].clone().into(), line: 1, col: 1 }
}

impl From<program::Error> for Failure {
    fn from(e: program::Error) -> Failure {
        match e {
            program::Error::Program(pos, message) => error(pos, message),
            program::Error::NotPorted(what) => Failure::NotPorted(what),
            program::Error::Other(message) => Failure::Other(message),
        }
    }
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
