//! From the source files to the program's assembly: the front end over all of them, then
//! [`program::compile`]. On the way it writes the timing report.

use dampfr_frontend::front_end::{self, Error, Source};
use dampfr_frontend::pp;
use dampfr_frontend::source::SourcePos;

use crate::driver::{Failure, arguments::Arguments, output, paths};
use crate::program::{self, Assembly, Options};
use dampfr_mir::pass_limit::PassLimit;

pub fn compile(args: &Arguments) -> Result<Assembly, Failure> {
    let defaults = pp::Options::default();
    let headers_dir = args.headers_dir.as_ref().unwrap_or(&defaults.headers_dir);
    let checked = front_end::program(&sources(args)).map_err(Failure::Program)?;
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
        // with slashes on Windows too, as dampf writes them
        _ => paths::relative(&folder, &paths::normalized(&paths::absolute(file))).replace('\\', "/"),
    };
    let write_report = |text: &str| output::write_timing(args, text);
    let mut assembly = program::compile(checked.program, &options, &debug_name, &write_report)?;
    assembly.warnings.splice(..0, checked.warnings.iter().map(|(pos, message)| format!("{pos}: warning: {message}")));
    Ok(assembly)
}

/// The source files with what their preprocessor gets.
pub fn sources(args: &Arguments) -> Vec<Source> {
    let defaults = pp::Options::default();
    let headers_dir = args.headers_dir.as_ref().unwrap_or(&defaults.headers_dir);
    args.sources.iter().map(|path| Source {
        path: path.clone(),
        options: pp::Options {
            headers_dir: headers_dir.clone(),
            include_dirs: args.include_dirs.clone(),
            defines: args.defines_for(path),
        },
    }).collect()
}

/// Where an error is that concerns the command line and the program as a whole.
fn start(args: &Arguments) -> SourcePos {
    SourcePos { file: args.sources[0].clone().into(), line: 1, col: 1 }
}

impl From<program::Error> for Failure {
    fn from(e: program::Error) -> Failure {
        match e {
            program::Error::Program(pos, message) => error(pos, message),
            program::Error::TooSlow(errors) => Failure::Program(errors.into_iter().map(|(pos, m)| Error::at(pos, m)).collect()),
            program::Error::NotPorted(what) => Failure::NotPorted(what),
            program::Error::Other(message) => Failure::Other(message),
        }
    }
}

fn error(pos: SourcePos, message: String) -> Failure {
    Failure::Program(vec![Error::at(pos, message)])
}
