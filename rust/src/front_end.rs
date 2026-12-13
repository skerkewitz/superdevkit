//! The whole front end: the source files of a program in, one typed [`Program`] out. Port of
//! `dampf.Compiler.frontEnd`.

use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use crate::ast::Program;
use crate::calls;
use crate::lex::{self, Tok, TokKind};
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

/// A program, and which of dampf's attributes are in its files.
pub struct Checked {
    pub program: Program,
    /// The `name` of every `[[dampf::name(...)]]`, in the order of the files.
    pub attributes: Vec<Attribute>,
    /// In the order they were found.
    pub warnings: Vec<Warning>,
}

pub struct Attribute {
    pub name: String,
    pub pos: SourcePos,
}

/// The program of these files: what a file declares `static`, its types and its enumerators are its
/// own, everything else is the program's. Functions and variables are in the order the files declare
/// them first, which is their order in ROM and RAM.
///
/// Every file is read, so that the errors of one do not hide those of the next; of each there is the
/// first error of every top-level declaration.
pub fn program(sources: &[Source]) -> Result<Checked, Vec<Error>> {
    let files: Vec<Result<Vec<Tok>, Error>> = sources.iter().map(|s| {
        let text = pp::preprocess(&s.path, &s.options).map_err(|e| {
            let subset = e.outside_subset();
            Error { pos: e.pos, msg: e.msg, subset }
        })?;
        lex::lex(&text, Rc::new(s.path.clone())).map_err(|e| Error::at(e.pos, e.msg))
    }).collect();
    let mut struct_names = HashMap::new();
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
        let attributes = files.iter().flatten().flat_map(|toks| attributes(toks)).collect();
        return Ok(Checked { program, attributes, warnings });
    }
}

fn attributes(toks: &[Tok]) -> impl Iterator<Item = Attribute> {
    toks.windows(4).filter_map(|t| match [&t[0].kind, &t[1].kind, &t[2].kind, &t[3].kind] {
        [TokKind::Ident(space), TokKind::Colon, TokKind::Colon, TokKind::Ident(name)] if space == "dampf" =>
            Some(Attribute { name: name.clone(), pos: t[0].pos.clone() }),
        _ => None,
    })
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
