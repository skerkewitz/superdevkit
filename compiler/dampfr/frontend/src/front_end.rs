//! The whole front end: the source files of a program in, one typed [`Program`] out. Port of
//! `dampf.Compiler.frontEnd`.

use crate::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::ast::Program;
use crate::calls;
use crate::lex::{self, Tok};
use crate::parse::{Files, ParseError, Warning};
use crate::pp;
use crate::source::SourcePos;

/// One source file, and what its preprocessor gets.
#[derive(Clone, Debug)]
pub struct Source {
    pub path: String,
    pub options: pp::Options,
}

/// An error, printed as dampf prints it: `file:line:column: error: message`.
#[derive(Clone, Debug)]
pub struct Error {
    /// `None` when a file cannot be read.
    pub pos: Option<SourcePos>,
    pub msg: String,
    /// The program uses something that dampf's subset of C leaves out, after which dampf points to
    /// docs/subset.md.
    pub subset: bool,
}

impl Error {
    pub fn at(pos: SourcePos, msg: impl Into<String>) -> Error {
        Error { pos: Some(pos), msg: msg.into(), subset: false }
    }
}

impl From<ParseError> for Error {
    fn from(e: ParseError) -> Error {
        Error { subset: e.subset, ..Error::at(e.pos, e.msg) }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.pos {
            Some(pos) => write!(f, "{pos}: error: {}", self.msg),
            None => f.write_str(&self.msg),
        }
    }
}

/// A program without errors, and dampf's warnings about it.
pub struct Checked {
    pub program: Program,
    /// In the order they were found.
    pub warnings: Vec<Warning>,
}

/// The program of these files: what a file declares `static`, its types and its enumerators are its
/// own, everything else is the program's. Functions and variables are in the order the files declare
/// them first, which is their order in ROM and RAM.
///
/// Every file is read, so that the errors of one do not hide those of the next; of each there is the
/// first error of every top-level declaration.
pub fn program(sources: &[Source]) -> Result<Checked, Vec<Error>> {
    let files: Vec<Result<Vec<Tok>, Error>> = sources.iter().map(tokens).collect();
    let mut struct_names = HashMap::default();
    loop {
        let headers = sources.first().map_or_else(String::new, |s| s.options.headers_dir.clone());
        let mut program = Files::new(struct_names.clone(), Some(headers));
        let errors = parse(&mut program, &files);
        if let Some((tag, name)) = program.struct_clash() {
            struct_names.insert(tag, name);
            continue;
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let warnings = program.warnings();
        let program = program.finish().map_err(|e| vec![e.into()])?;
        calls::check_no_recursion(&program).map_err(|(pos, msg)| vec![Error { subset: true, ..Error::at(pos, msg) }])?;
        return Ok(Checked { program, warnings });
    }
}

/// One file on its own, as `dampf check` reads each before the files together: its warnings, or
/// the first error of every top-level declaration. Nothing of the whole program is checked here.
pub fn file(source: &Source) -> Result<Vec<Warning>, Vec<Error>> {
    let toks = tokens(source).map_err(|e| vec![e])?;
    let mut file = Files::new(HashMap::default(), Some(source.options.headers_dir.clone()));
    file.add(toks).map_err(|errors| errors.into_iter().map(Error::from).collect::<Vec<_>>())?;
    Ok(file.warnings())
}

/// The file preprocessed and cut into tokens.
fn tokens(s: &Source) -> Result<Vec<Tok>, Error> {
    let text = pp::preprocess(&s.path, &s.options).map_err(|e| {
        let subset = e.outside_subset();
        Error { pos: e.pos, msg: e.msg, subset }
    })?;
    lex::lex(&text, Arc::new(s.path.clone())).map_err(|e| Error::at(e.pos, e.msg))
}

/// Adds the files to `program`; stops where it finds a struct clash.
fn parse(program: &mut Files, files: &[Result<Vec<Tok>, Error>]) -> Vec<Error> {
    let mut errors = Vec::new();
    for toks in files {
        match toks {
            Ok(toks) => errors.extend(program.add(toks.clone()).err().into_iter().flatten().map(Error::from)),
            Err(e) => errors.push(e.clone()),
        }
        if program.has_struct_clash() {
            break;
        }
    }
    errors
}

#[cfg(test)]
mod tests;
