//! `dampfr build`: the command line of `dampf build`, from the arguments to the ROM and the
//! files beside it. Port of the `build` half of `dampf.Main` and of `dampf.Compiler.compile`; and
//! `dampfr check`, which runs only the front end, as `dampf check` does.
//!
//! - [`arguments`] reads the command line and the argument file (`@file`);
//! - [`check`] is `check`;
//! - [`compiler`] makes the program's assembly from its source files;
//! - [`output`] assembles and links it and writes the files.
//!
//! Exit codes: 0 written, 1 an error in the program, 2 wrong arguments, all as Java's, and 3 for a
//! program with something that is not ported to dampfr yet, for which Java has no counterpart.

pub mod argument_file;
mod arguments;
mod check;
mod compiler;
mod output;
mod paths;

use std::process::ExitCode;

use dampfr_frontend::front_end;

/// Why there is no ROM.
#[derive(Debug)]
pub enum Failure {
    /// Wrong arguments: the message and whether the usage follows it.
    Arguments { message: Option<String>, usage: bool },
    /// Errors in the program.
    Program(Vec<front_end::Error>),
    /// The program is right, but needs a part of dampf that is not ported.
    NotPorted(String),
    /// A file that cannot be written, or a program that does not fit into the ROM or the RAM.
    Other(String),
}

const USAGE: &str = "\
usage: dampfr build @file ...   (or --config file: options from an argument file; a folder means its .c files)
       dampfr build [-I dir] [-D name[=value]] [--entry name] [--replace fn=file.s] [--slowrom] [--sram bytes] [--opt-limit n] [--headers-dir dir] -o out.sfc file.c ... [--lib file.c ...]
       (--lib: a library's file or folder, compiled without the -D defines;
        --headers-dir dir: where the debug information says that stdint.h, string.h and dampf.h are)
       dampfr check [-I dir] [-D name[=value]] file.c ... [--lib file.c ...]";

pub use check::check;

/// Runs `build` with the arguments after it.
pub fn build(args: &[String]) -> ExitCode {
    match compile(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("{}", failure.text());
            ExitCode::from(failure.exit_code())
        }
    }
}

fn compile(args: &[String]) -> Result<(), Failure> {
    let arguments = arguments::read(args)?;
    let assembly = compiler::compile(&arguments)?;
    let written = output::write(&arguments, &assembly).map_err(Failure::Other)?;
    assembly.check_asm()?;
    for warning in &assembly.warnings {
        eprintln!("{warning}");
    }
    eprintln!("wrote {} and {}", written.rom, written.dbg);
    Ok(())
}

impl Failure {
    fn exit_code(&self) -> u8 {
        match self {
            Failure::Program(_) | Failure::Other(_) => 1,
            Failure::Arguments { .. } => 2,
            Failure::NotPorted(_) => 3,
        }
    }

    fn text(&self) -> String {
        match self {
            Failure::Arguments { message, usage } =>
                message.as_deref().into_iter().chain(usage.then_some(USAGE)).collect::<Vec<_>>().join("\n"),
            Failure::Program(errors) => {
                let mut lines: Vec<String> = errors.iter().map(ToString::to_string).collect();
                if errors.iter().any(|e| e.subset) {
                    lines.push("note: dampf accepts a subset of C: docs/subset.md".to_string());
                }
                lines.join("\n")
            }
            Failure::NotPorted(what) => format!("dampf: not ported to dampfr yet: {what}"),
            Failure::Other(message) => format!("dampf: {message}"),
        }
    }
}

#[cfg(test)]
mod tests;
