//! The entries of the menus: C functions with a `@studio` line in their comment (ADR-6HDA8774).
//!
//! ```c
//! /**
//!  * @brief ...
//!  * @studio value towards(tx, ty): the way, never back, that leads nearest to the cell (tx, ty)
//!  */
//! static inline uint8_t sdevkit_grid_towards(int8_t cell_x, int8_t cell_y, uint8_t dir, uint8_t pass, int8_t tx, int8_t ty)
//! ```
//!
//! The line says what kind of entry it is (a condition, a value, an action), its name in a formula,
//! the parameters a menu asks for, and what it does. A parameter of the C function the line does not
//! name is the acting actor's value of that name. The kit's entries are the headers of
//! `lib/include/sdevkit/game/`; a game adds its own in the headers its game file names.

use std::path::Path;

use crate::Failure;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EntryKind {
    Condition,
    Value,
    Action,
}

impl EntryKind {
    pub(crate) fn word(self) -> &'static str {
        match self {
            EntryKind::Condition => "condition",
            EntryKind::Value => "value",
            EntryKind::Action => "action",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Entry {
    /// its name in a formula
    pub name: String,
    pub kind: EntryKind,
    /// the parameters a formula gives, in its order
    pub asks: Vec<String>,
    /// what it does, for the menus of the studio's views (the slice's step 4)
    #[allow(dead_code)]
    pub text: String,
    pub c_name: String,
    /// the C type it gives
    pub ret: String,
    /// the C parameters: type and name
    pub params: Vec<(String, String)>,
    /// the name assets.c includes it by
    pub header: String,
    /// where it is, as messages show it
    pub at: String,
}

/// The entries of a header; `include` is the name C includes it by, `shown` its path in messages.
pub(crate) fn read_header(path: &Path, include: &str, shown: &str) -> Result<Vec<Entry>, Failure> {
    let text = std::fs::read_to_string(path).map_err(|e| Failure(format!("{shown}: {e}")))?;
    entries(&text, include, shown)
}

fn entries(text: &str, include: &str, shown: &str) -> Result<Vec<Entry>, Failure> {
    let mut out: Vec<Entry> = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find("@studio") {
        let at = from + i;
        // a @studio line starts a line of a comment; one inside a sentence is about them
        let line_start = text[..at].rfind('\n').map_or(0, |n| n + 1);
        if !text[line_start..at].trim_matches(|c: char| c.is_whitespace() || c == '*' || c == '/').is_empty() {
            from = at + 1;
            continue;
        }
        let line = text[..at].matches('\n').count() + 1;
        let fail = |why: String| Failure(format!("{shown}:{line}: {why}"));
        let end_of_line = text[at..].find('\n').map_or(text.len(), |e| at + e);
        let tag = text[at + "@studio".len()..end_of_line].trim().trim_end_matches("*/").trim();
        let close = text[at..].find("*/").map(|e| at + e + 2).ok_or_else(|| fail("the comment of a @studio line is not closed".to_string()))?;
        let decl_end = text[close..].find(['{', ';']).map(|e| close + e).ok_or_else(|| fail("no function follows the @studio line".to_string()))?;
        let decl = text[close..decl_end].split_whitespace().collect::<Vec<_>>().join(" ");
        from = decl_end;

        let (kind, rest) = match tag.split_once(' ') {
            Some(("condition", r)) => (EntryKind::Condition, r),
            Some(("value", r)) => (EntryKind::Value, r),
            Some(("action", r)) => (EntryKind::Action, r),
            _ => return Err(fail("a @studio line is \"@studio condition|value|action name(parameters): what it does\"".to_string())),
        };
        let (head, what) = rest.split_once("):").map(|(h, t)| (h, t.trim())).unwrap_or((rest.trim_end_matches(')'), ""));
        let (name, asks) = head.split_once('(').ok_or_else(|| fail(format!("@studio {}: the name needs its parameters, name(a, b) or name()", kind.word())))?;
        let name = name.trim().to_string();
        let asks: Vec<String> = asks.split(',').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect();
        if what.is_empty() {
            return Err(fail(format!("@studio {} {name}: say after a : what it does, for the menus", kind.word())));
        }

        let (front, params) = decl.split_once('(').ok_or_else(|| fail(format!("{name}: the @studio line is not followed by a function")))?;
        let params = params.trim().trim_end_matches(')').trim();
        let words: Vec<&str> = front.split_whitespace().filter(|w| !["static", "inline", "extern", "[[nodiscard]]"].contains(w)).collect();
        let Some((c_name, ret)) = words.split_last() else {
            return Err(fail(format!("{name}: the @studio line is not followed by a function")));
        };
        let ret = ret.join(" ");
        let mut c_params = Vec::new();
        if !params.is_empty() && params != "void" {
            for p in params.split(',') {
                let p = p.trim();
                let (ty, pname) = p.rsplit_once(' ').ok_or_else(|| fail(format!("{c_name}: the parameter '{p}' has no name")))?;
                c_params.push((ty.trim().to_string(), pname.trim().to_string()));
            }
        }
        for a in &asks {
            if !c_params.iter().any(|(_, n)| n == a) {
                return Err(fail(format!("{name}: {c_name} has no parameter {a}")));
            }
        }
        match kind {
            EntryKind::Condition if ret != "bool" => return Err(fail(format!("{name} is a condition, and {c_name} gives {ret}, not bool"))),
            EntryKind::Value if ret == "void" => return Err(fail(format!("{name} is a value, and {c_name} gives nothing"))),
            _ => {}
        }
        if let Some(other) = out.iter().find(|e| e.name == name) {
            return Err(fail(format!("{name} is an entry already, at {}", other.at)));
        }
        out.push(Entry {
            name,
            kind,
            asks,
            text: what.to_string(),
            c_name: c_name.to_string(),
            ret,
            params: c_params,
            header: include.to_string(),
            at: format!("{shown}:{line}"),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_and_its_parameters() {
        let e = entries(
            "/**\n * @brief x\n * @studio value towards(tx, ty): the way to (tx, ty)\n */\nstatic inline uint8_t sdevkit_grid_towards(int8_t cell_x, uint8_t dir, int8_t tx, int8_t ty)\n{\n}\n\
             /* @studio action eat(x, y): eats a crumb */\nvoid eat(uint8_t x, uint8_t y);\n",
            "g.h",
            "g.h",
        )
        .unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].name, "towards");
        assert_eq!(e[0].kind, EntryKind::Value);
        assert_eq!(e[0].asks, vec!["tx", "ty"]);
        assert_eq!(e[0].c_name, "sdevkit_grid_towards");
        assert_eq!(e[0].params[1], ("uint8_t".to_string(), "dir".to_string()));
        assert_eq!(e[0].text, "the way to (tx, ty)");
        assert_eq!(e[1].kind, EntryKind::Action);
        assert_eq!(e[1].at, "g.h:8");
    }

    #[test]
    fn mistakes() {
        let f = |t: &str| entries(t, "g.h", "g.h").unwrap_err().0;
        assert_eq!(f("/* @studio thing a(): x */ void a();"), "g.h:1: a @studio line is \"@studio condition|value|action name(parameters): what it does\"");
        assert_eq!(f("/* @studio condition a(): x */ int a();"), "g.h:1: a is a condition, and a gives int, not bool");
        assert_eq!(f("/* @studio value a(n): x */ int a();"), "g.h:1: a: a has no parameter n");
        assert_eq!(f("/* @studio value a() */ int a();"), "g.h:1: @studio value a: say after a : what it does, for the menus");
    }
}
