//! Source positions. Matches Java's `dampf.frontend.SourcePos`.

use std::fmt;
use std::rc::Rc;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourcePos {
    pub file: Rc<String>,
    pub line: u32,
    pub col: u32,
}

impl SourcePos {
    pub fn new(file: Rc<String>, line: u32, col: u32) -> Self {
        Self { file, line, col }
    }
}

impl fmt::Display for SourcePos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.file, self.line, self.col)
    }
}
