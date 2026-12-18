//! dampf's preprocessor (ADR-6FD4GDN5), a port of `dampf.frontend.pp` and `SystemHeaders`.
//!
//! [`preprocess`] is all a driver needs: a source file, the include folders and the definitions in,
//! the text for [`crate::lex::lex`] or an error out. The text, its line markers and the errors are
//! Java's, byte for byte (the Gradle task `dampfrPreprocessDiff`).
//!
//! ```no_run
//! let options = dampfr_frontend::pp::Options { include_dirs: vec!["lib/include".into()], ..Default::default() };
//! match dampfr_frontend::pp::preprocess("src/main.c", &options) {
//!     Ok(text) => print!("{text}"),
//!     Err(e) => eprintln!("{e}"), // src/main.c:3:2: error: ...
//! }
//! ```

mod condition;
mod directives;
mod expander;
mod lexer;
mod token;

use crate::source::SourcePos;
use std::fmt;
use std::sync::Arc;
use token::Token;

/// dampf's own headers, built into the binary: the files Java takes from its resources. The host's
/// headers are never searched.
const HEADERS: [(&str, &str); 3] = [
    ("stdint.h", include_str!("../../../../dampf/src/main/resources/dampf/include/stdint.h")),
    ("dampf.h", include_str!("../../../../dampf/src/main/resources/dampf/include/dampf.h")),
    ("string.h", include_str!("../../../../dampf/src/main/resources/dampf/include/string.h")),
];

/// What [`Options::headers_dir`] is by default.
const HEADERS_DIR: &str = "<dampf>";

/// The text of the header of dampf's own that messages and debug lines call `path`, where no folder was
/// given for them.
pub fn own_header(path: &str) -> Option<&'static str> {
    let name = path.strip_prefix(HEADERS_DIR)?.strip_prefix('/')?;
    HEADERS.iter().find(|(n, _)| *n == name).map(|(_, text)| *text)
}

/// What a source file is preprocessed with, besides itself.
#[derive(Clone, Debug)]
pub struct Options {
    /// The folder that dampf's own headers are said to be in: `#include <stdint.h>` gives a line
    /// marker for `<headers_dir>/stdint.h`, and messages and debug lines name that file. It is a
    /// name only, nothing is read from it; a distribution that has the headers on disk as well
    /// gives their folder, so that a debugger finds them. `<dampf>` by default.
    pub headers_dir: String,
    /// The folders of `-I`, searched in this order after dampf's own headers (and, for
    /// `#include "..."`, after the folder of the including file).
    pub include_dirs: Vec<String>,
    /// The definitions of `-D`: `NAME` (which is 1), `NAME=value` or `NAME(x)=value`.
    pub defines: Vec<String>,
}

impl Default for Options {
    fn default() -> Options {
        Options { headers_dir: HEADERS_DIR.into(), include_dirs: Vec::new(), defines: Vec::new() }
    }
}

impl Options {
    /// Takes `-I dir`, `-Idir`, `-D name[=value]`, `-Dname[=value]` and `--headers-dir dir` out of
    /// the arguments of a command and returns them with the arguments that are left.
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Result<(Options, Vec<String>), String> {
        let mut options = Options::default();
        let mut rest = Vec::new();
        let mut args = args.into_iter();
        while let Some(a) = args.next() {
            let (flag, value) = match a.as_str() {
                "-I" | "-D" | "--headers-dir" => {
                    let value = args.next().ok_or_else(|| format!("{a} needs a value"))?;
                    (a, value)
                }
                _ if a.starts_with("-I") || a.starts_with("-D") => (a[..2].to_string(), a[2..].to_string()),
                _ => {
                    rest.push(a);
                    continue;
                }
            };
            match flag.as_str() {
                "-I" => options.include_dirs.push(value),
                "-D" => options.defines.push(value),
                _ => options.headers_dir = value,
            }
        }
        Ok((options, rest))
    }
}

/// An error of the preprocessor: at a place in a source file, or without one when a file cannot be
/// read. Printed as dampf prints it (`file:line:column: error: message`).
#[derive(Clone, Debug)]
pub struct Error {
    pub pos: Option<SourcePos>,
    pub msg: String,
}

impl Error {
    fn at(msg: impl Into<String>, t: &Token) -> Error {
        Error { pos: Some(SourcePos::new(Arc::new(t.file.to_string()), t.line, t.col)), msg: msg.into() }
    }

    /// Whether the program uses something that dampf's subset of C leaves out, after which dampf
    /// points to docs/subset.md.
    pub fn outside_subset(&self) -> bool {
        self.pos.is_some() && self.msg.contains("not supported")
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

impl std::error::Error for Error {}

/// The preprocessing tokens of one line of text, each as written, without white space and comments: how
/// the tests compare dampfr's preprocessed text with clang's, token by token.
pub fn spellings(line: &str) -> Result<Vec<String>, Error> {
    let file: Arc<str> = Arc::from("x");
    Ok(lexer::lex_line(line, &file, 1, 1)?.into_iter().map(|t| t.text.to_string()).collect())
}

/// The preprocessed text of `source`, with line markers as `gcc -E` writes them
/// (`# 12 "file.c"`), so that the lexer maps every token back to its file and line.
pub fn preprocess(source: &str, options: &Options) -> Result<String, Error> {
    directives::Preprocess::new(options)?.run(source)
}

#[cfg(test)]
mod tests;
