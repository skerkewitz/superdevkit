//! The whole front end: the source files of a program in, one typed [`Program`] out. Port of
//! `dampf.Compiler.frontEnd`.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::rc::Rc;

use crate::ast::Program;
use crate::calls;
use crate::check;
use crate::lex::{self, Tok};
use crate::parse::Files;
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
}

impl Error {
    pub fn at(pos: SourcePos, msg: impl Into<String>) -> Error {
        Error { pos: Some(pos), msg: msg.into() }
    }

    /// Whether the program uses something that dampf's subset of C leaves out, after which dampf
    /// points to docs/subset.md.
    pub fn outside_subset(&self) -> bool {
        self.pos.is_some() && (self.msg.contains("not supported") || self.msg.contains("is not allowed: use"))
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

/// A program without errors.
pub struct Checked {
    pub program: Program,
}

/// The program of these files: what a file declares `static`, its types and its enumerators are its
/// own, everything else is the program's. Functions and variables are in the order the files declare
/// them first, which is their order in ROM and RAM.
///
/// Every file is read, so that the errors of one do not hide those of the next. Of one file there
/// are the errors in its functions up to the first one that stops the parser.
pub fn program(sources: &[Source]) -> Result<Checked, Vec<Error>> {
    let files: Vec<Result<Vec<Tok>, Error>> = sources.iter().map(|s| {
        let text = pp::preprocess(&s.path, &s.options).map_err(|e| Error { pos: e.pos, msg: e.msg })?;
        lex::lex(&text, Rc::new(s.path.clone())).map_err(|e| Error::at(e.pos, e.msg))
    }).collect();
    let mut struct_names = HashMap::new();
    loop {
        let mut program = Files::new(struct_names.clone());
        let errors = parse(&mut program, &files);
        if let Some((tag, name)) = program.struct_clash() {
            struct_names.insert(tag, name);
            continue;
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let program = program.finish().map_err(|e| vec![Error::at(e.pos, e.msg)])?;
        calls::check_no_recursion(&program).map_err(|(pos, msg)| vec![Error::at(pos, msg)])?;
        return Ok(Checked { program });
    }
}

/// Parses and checks the files into `program`; stops where it finds a struct clash.
fn parse(program: &mut Files, files: &[Result<Vec<Tok>, Error>]) -> Vec<Error> {
    let mut errors = Vec::new();
    let mut checked = HashSet::new();
    for toks in files {
        let parsed = match toks {
            Ok(toks) => program.add(toks.clone()).map_err(|e| Error::at(e.pos, e.msg)),
            Err(e) => Err(e.clone()),
        };
        if program.has_struct_clash() {
            break;
        }
        for f in program.functions().iter_mut().filter(|f| f.body.is_some()) {
            if checked.insert(f.label.clone()) {
                errors.extend(check::check_function(f).err().map(|e| Error::at(e.pos, e.msg)));
            }
        }
        errors.extend(parsed.err());
    }
    errors
}

#[cfg(test)]
mod tests;
