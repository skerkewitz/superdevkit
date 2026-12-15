//! Preprocessing tokens and macros. Java: `dampf.frontend.pp.Token` and `Macro`.

use crate::collections::HashMap;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ident,
    Number,
    Char,
    String,
    Punct,
    Other,
    /// The end of a logical line (not inside a comment).
    Newline,
    /// An empty argument where `##` needs an operand (C99 6.10.3.3), never written out.
    Placemarker,
}

/// The names of the macros a token may no longer expand (Prosser's hide set); `None` is the empty set.
#[derive(Clone, Debug, Default)]
pub struct HideSet(Option<Arc<BTreeSet<Arc<str>>>>);

impl HideSet {
    pub fn contains(&self, name: &str) -> bool {
        self.0.as_ref().is_some_and(|s| s.contains(name))
    }

    pub fn with(&self, name: &Arc<str>) -> HideSet {
        let mut s = self.0.as_deref().cloned().unwrap_or_default();
        s.insert(name.clone());
        HideSet(Some(Arc::new(s)))
    }

    pub fn union(&self, other: &HideSet) -> HideSet {
        match (&self.0, &other.0) {
            (None, _) => other.clone(),
            (_, None) => self.clone(),
            (Some(a), Some(b)) => HideSet(Some(Arc::new(a.union(b).cloned().collect()))),
        }
    }

    pub fn intersection(&self, other: &HideSet) -> HideSet {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => HideSet(Some(Arc::new(a.intersection(b).cloned().collect()))),
            _ => HideSet(None),
        }
    }
}

/// A preprocessing token (C99 6.4): its kind and spelling, whether white space came before it, and
/// where it starts in its file (line and column from 1, counted in the file as written, before
/// backslash newlines are removed). `expanded`: the token came out of a macro; it then stands at
/// the line of the invocation it came from.
#[derive(Clone, Debug)]
pub struct Token {
    pub kind: Kind,
    pub text: Arc<str>,
    pub space: bool,
    pub file: Arc<str>,
    pub line: u32,
    /// In UTF-16 units, as Java counts.
    pub col: u32,
    pub hide: HideSet,
    pub expanded: bool,
}

impl Token {
    /// A token of `text` at the place of `at`, with an empty hide set and not out of a macro.
    pub fn new(kind: Kind, text: &str, space: bool, at: &Token) -> Token {
        Token { kind, text: text.into(), space, file: at.file.clone(), line: at.line, col: at.col, hide: HideSet::default(), expanded: false }
    }

    pub fn is(&self, punct: &str) -> bool {
        self.kind == Kind::Punct && &*self.text == punct
    }

    pub fn is_ident(&self, name: &str) -> bool {
        self.kind == Kind::Ident && &*self.text == name
    }

    pub fn with_space(&self, space: bool) -> Token {
        Token { space, ..self.clone() }
    }
}

/// A macro (C99 6.10.3): object-like (`params` is `None`) or function-like, with its parameters
/// (`__VA_ARGS__` last for a variadic one) and its replacement list.
#[derive(Debug)]
pub struct Macro {
    pub name: Arc<str>,
    pub params: Option<Vec<Arc<str>>>,
    pub variadic: bool,
    pub body: Vec<Token>,
}

impl Macro {
    /// The index of a parameter.
    pub fn param(&self, t: &Token) -> Option<usize> {
        if t.kind != Kind::Ident {
            return None;
        }
        self.params.as_ref()?.iter().position(|p| *p == t.text)
    }
}

pub type Macros = HashMap<Arc<str>, Arc<Macro>>;
