//! One C file on its way to MIR, for `dampfr compile` and for `dampfr-dump`. `dampfr build`, which takes
//! whole programs and reports every error as dampf does, has its own way ([`crate::driver`]).

use std::process::ExitCode;
use std::sync::Arc;

use dampfr_frontend::ast::Program;
use dampfr_frontend::{check, lex, parse, pp};

use crate::program::{self, Lowered, Options};

/// Preprocessor, front end and [`program::lower`] of one file. What the port cannot do yet is a skip;
/// a program dampf refuses fails.
pub fn lowered(path: &str, options: &pp::Options, entry: &str) -> Result<Lowered, CompileError> {
    Ok(program::lower(front_end(path, options, entry)?, &Options::new(entry))?)
}

/// Preprocessor, lexer, parser and checker of one file, which must define `entry`.
pub fn front_end(path: &str, options: &pp::Options, entry: &str) -> Result<Program, CompileError> {
    let src = pp::preprocess(path, options).map_err(|e| CompileError::Fail(e.to_string()))?;
    let toks = lex::lex(&src, Arc::new(path.to_string())).map_err(|e| CompileError::Skip(format!("{}: lex: {}", e.pos, e.msg)))?;
    let mut prog = parse::parse(toks).map_err(|e| CompileError::Skip(format!("{}: parse: {}", e.pos, e.msg)))?;
    check::check(&mut prog).map_err(|e| CompileError::Skip(format!("{}: check: {}", e.pos, e.msg)))?;
    if !prog.functions.iter().any(|f| f.name == entry && f.body.is_some()) {
        return Err(CompileError::Skip(format!("no {entry} defined")));
    }
    Ok(prog)
}

/// Why a file was not compiled.
pub enum CompileError {
    /// It needs something that is not ported.
    Skip(String),
    /// It is wrong, or could not be read or written.
    Fail(String),
}

impl CompileError {
    /// Exit code 2 only for what is not ported: the gates count it as skipped, and must not count
    /// a program whose code would be wrong among those.
    pub fn report(self) -> ExitCode {
        match self {
            CompileError::Skip(msg) => {
                eprintln!("skip: {msg}");
                ExitCode::from(2)
            }
            CompileError::Fail(msg) => {
                eprintln!("{msg}");
                ExitCode::from(1)
            }
        }
    }
}

impl From<program::Error> for CompileError {
    fn from(e: program::Error) -> CompileError {
        match e {
            program::Error::Program(pos, message) => CompileError::Fail(format!("{pos}: error: {message}")),
            program::Error::TooSlow(errors) => CompileError::Fail(
                errors.iter().map(|(pos, message)| format!("{pos}: error: {message}")).collect::<Vec<_>>().join("\n")),
            program::Error::NotPorted(what) => CompileError::Skip(what),
            program::Error::Other(message) => CompileError::Fail(message),
        }
    }
}
