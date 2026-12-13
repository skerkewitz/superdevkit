//! From the source files to the program's assembly: the front end over all of them, then
//! [`program::compile`]. On the way it writes the timing report.

use dampf_rs::front_end::{self, Error, Source};
use dampf_rs::pp;
use dampf_rs::source::SourcePos;

use crate::driver::{Failure, arguments::Arguments, output, paths};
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
    let write_report = |text: &str| output::write_timing(args, text);
    program::compile(checked.program, &args.entry, args.fast_rom, &debug_name, &write_report).map_err(|e| match e {
        program::Error::Program(pos, message) => error(pos, message),
        program::Error::TooSlow(errors) => Failure::Program(errors.into_iter().map(|(pos, m)| Error::at(pos, m)).collect()),
        program::Error::NotPorted(what) => Failure::NotPorted(what),
        program::Error::Other(message) => Failure::Other(message),
    })
}

fn error(pos: SourcePos, message: String) -> Failure {
    Failure::Program(vec![Error::at(pos, message)])
}
