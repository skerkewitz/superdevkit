//! Macro expansion (C99 6.10.3) after Prosser's algorithm: every token carries the set of macros it
//! came out of (its hide set) and does not expand as one of them again. An argument is expanded
//! completely before it replaces its parameter, except as an operand of `#` or `##`; the result is
//! scanned again together with the rest of the text, so that it can take the arguments of a
//! function-like macro from there. A token that comes out of a macro stands at the line of the
//! invocation. Java: `dampf.frontend.pp.Expander`.

use super::lexer::lex_line;
use super::token::{HideSet, Kind, Macro, Macros, Token};
use super::Error;
use std::collections::VecDeque;

/// Names that dampf's preprocessor rejects instead of passing them on (ADR-6FD4GDN5).
const UNSUPPORTED: [&str; 10] = [
    "__VA_OPT__", "__COUNTER__", "__DATE__", "__TIME__", "__TIMESTAMP__",
    "__has_include", "__has_include_next", "_Pragma", "__INCLUDE_LEVEL__", "__BASE_FILE__",
];

/// The tokens with every macro in them expanded (the text of a line or of several, or an argument).
pub fn expand(macros: &Macros, tokens: Vec<Token>) -> Result<Vec<Token>, Error> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut ts = VecDeque::from(tokens);
    while let Some(t) = ts.pop_front() {
        if t.kind == Kind::Placemarker {
            // the white space of an empty argument at the end of a replacement goes to the token
            // after it, as in gcc and clang; at the end of the text (of an argument being
            // expanded) it is dropped, as they do
            if let Some(n) = ts.front_mut().filter(|n| n.kind != Kind::Newline) {
                n.space = true;
            }
            continue;
        }
        if t.kind != Kind::Ident {
            out.push(t);
            continue;
        }
        let Some(m) = macros.get(&t.text).filter(|_| !t.hide.contains(&t.text)) else {
            out.push(builtin(macros, t)?);
            continue;
        };
        if m.params.is_none() {
            push_front(&mut ts, subst(macros, m, &[], &t.hide.with(&t.text), &t)?);
            continue;
        }
        // (an end of line, or white space left by an empty argument, may come before the "(")
        let open = ts.iter().find(|n| !matches!(n.kind, Kind::Newline | Kind::Placemarker));
        if !open.is_some_and(|n| n.is("(")) {
            out.push(t); // a function-like macro's name without arguments is just a name
            continue;
        }
        let (args, close) = arguments(&mut ts, m, &t)?;
        let hide = t.hide.intersection(&close.hide).with(&t.text);
        push_front(&mut ts, subst(macros, m, &args, &hide, &t)?);
    }
    Ok(out)
}

/// `__LINE__` and `__FILE__`, the names the subset rejects, and every other name as it is.
fn builtin(macros: &Macros, t: Token) -> Result<Token, Error> {
    if macros.contains_key(&t.text) {
        return Ok(t);
    }
    let (kind, text) = match &*t.text {
        "__LINE__" => (Kind::Number, t.line.to_string()),
        "__FILE__" => (Kind::String, quote(&t.file)),
        name if UNSUPPORTED.contains(&name) => {
            return Err(Error::at(format!("{name} is not supported by dampf's preprocessor"), &t));
        }
        _ => return Ok(t),
    };
    Ok(Token { expanded: true, ..Token::new(kind, &text, t.space, &t) })
}

fn push_front(ts: &mut VecDeque<Token>, list: Vec<Token>) {
    for t in list.into_iter().rev() {
        ts.push_front(t);
    }
}

/// Takes the arguments of an invocation out of `ts`, from its "(" to the matching ")", which it
/// returns with them. An end of line inside them is white space. The arguments of a variadic macro
/// after its named parameters are one, commas included.
fn arguments(ts: &mut VecDeque<Token>, m: &Macro, name: &Token) -> Result<(Vec<Vec<Token>>, Token), Error> {
    while ts.pop_front().is_some_and(|t| !t.is("(")) {}
    let mut args = Vec::new();
    let mut arg: Vec<Token> = Vec::new();
    let mut depth = 0;
    let mut space = false;
    let named = m.params.as_ref().map_or(0, Vec::len) - m.variadic as usize;
    while let Some(mut t) = ts.pop_front() {
        if matches!(t.kind, Kind::Newline | Kind::Placemarker) {
            space = true;
            continue;
        }
        t.space |= std::mem::take(&mut space);
        if depth == 0 && t.is(")") {
            args.push(arg);
            check(m, &mut args, name)?;
            return Ok((args, t));
        }
        if depth == 0 && t.is(",") && !(m.variadic && args.len() >= named) {
            args.push(std::mem::take(&mut arg));
            continue;
        }
        if t.is("(") {
            depth += 1;
        } else if t.is(")") {
            depth -= 1;
        }
        if arg.is_empty() {
            t.space = false;
        }
        arg.push(t);
    }
    Err(Error::at(format!("unterminated argument list invoking macro \"{}\"", m.name), name))
}

fn check(m: &Macro, args: &mut Vec<Vec<Token>>, at: &Token) -> Result<(), Error> {
    let n = m.params.as_ref().map_or(0, Vec::len);
    if n == 0 && args.len() == 1 && args[0].is_empty() {
        args.clear();
        return Ok(());
    }
    if m.variadic && args.len() == n - 1 {
        args.push(Vec::new()); // no variadic arguments (gcc allows it, C99 asks for one)
    }
    if args.len() != n {
        let just = if args.len() > n { "just " } else { "" };
        return Err(Error::at(format!("macro \"{}\" passed {} arguments, but takes {just}{n}", m.name, args.len()), at));
    }
    Ok(())
}

/// The replacement list of `m` with its parameters replaced (6.10.3.1 to 6.10.3.3), every token
/// with `hide` added to its hide set and standing at the invocation.
fn subst(macros: &Macros, m: &Macro, args: &[Vec<Token>], hide: &HideSet, inv: &Token) -> Result<Vec<Token>, Error> {
    let body = &m.body;
    // the parameter that the token at k names (none in an object-like macro)
    let param = |k: usize| body.get(k).and_then(|t| m.param(t));
    // the parameter that the "#" at k makes a string of
    let stringified = |k: usize| body.get(k).filter(|t| t.is("#")).and_then(|_| param(k + 1));
    let mut out: Vec<Token> = Vec::new();
    let mut expanded: Vec<Option<Vec<Token>>> = vec![None; args.len()];
    let mut k = 0;
    while k < body.len() {
        let t = &body[k];
        if let Some(p) = stringified(k) {
            out.push(stringify(&args[p], t));
            k += 2;
        } else if t.is("##") && k + 1 < body.len() {
            // the operand after ##: an argument unexpanded, a stringified one, or the token itself
            let b = &body[k + 1];
            let mut rhs = if let Some(p) = stringified(k + 1) {
                k += 3;
                vec![stringify(&args[p], b)]
            } else {
                k += 2;
                m.param(b).map_or_else(|| vec![b.clone()], |p| args[p].clone())
            };
            let lhs = out.pop().unwrap_or_else(|| placemarker(t));
            if rhs.is_empty() {
                rhs.push(placemarker(t));
            }
            rhs[0] = paste(&lhs, &rhs[0])?;
            out.append(&mut rhs);
        } else if let Some(p) = m.param(t) {
            k += 1;
            let mut a = if body.get(k).is_some_and(|n| n.is("##")) {
                if args[p].is_empty() { vec![placemarker(t)] } else { args[p].clone() }
            } else {
                if expanded[p].is_none() {
                    expanded[p] = Some(expand(macros, args[p].clone())?);
                }
                expanded[p].clone().unwrap_or_default()
            };
            if let Some(first) = a.first_mut() {
                first.space = t.space;
            } else if t.space {
                // an empty argument leaves its white space ("a x b" with x empty is "a  b")
                a.push(placemarker(t).with_space(true));
            }
            out.append(&mut a);
        } else {
            out.push(t.clone());
            k += 1;
        }
    }
    let mut result: Vec<Token> = Vec::with_capacity(out.len());
    let mut space = inv.space;
    for t in out {
        if t.kind == Kind::Placemarker {
            space |= t.space;
            continue;
        }
        result.push(Token {
            hide: t.hide.union(hide),
            space: if result.is_empty() { inv.space } else { t.space || space },
            file: inv.file.clone(),
            line: inv.line,
            col: inv.col,
            expanded: true,
            ..t
        });
        space = false;
    }
    if space {
        // white space left at the end goes to the token after the replacement
        result.push(placemarker(inv).with_space(true));
    }
    Ok(result)
}

fn placemarker(at: &Token) -> Token {
    Token::new(Kind::Placemarker, "", false, at)
}

/// a ## b (6.10.3.3): the two spellings as one token; anything else is an error.
fn paste(a: &Token, b: &Token) -> Result<Token, Error> {
    if a.kind == Kind::Placemarker {
        return Ok(b.with_space(a.space || b.space));
    }
    if b.kind == Kind::Placemarker {
        return Ok(a.clone());
    }
    let ts = lex_line(&format!("{}{}", a.text, b.text), &a.file, a.line, a.col)?;
    let [t] = &ts[..] else {
        return Err(Error::at(format!("pasting \"{}\" and \"{}\" does not give a valid preprocessing token", a.text, b.text), a));
    };
    Ok(Token { space: a.space, expanded: a.expanded, ..t.clone() })
}

/// #x (6.10.3.2): the argument's spelling as a string, white space between tokens as one space.
fn stringify(arg: &[Token], at: &Token) -> Token {
    let mut s = String::from("\"");
    for t in arg {
        if t.space && s.len() > 1 {
            s.push(' ');
        }
        if matches!(t.kind, Kind::String | Kind::Char) {
            s.push_str(&escape(&t.text));
        } else {
            s.push_str(&t.text);
        }
    }
    s.push('"');
    Token::new(Kind::String, &s, at.space, at)
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// A file name as a string literal, as the line markers and `__FILE__` write it.
pub fn quote(file: &str) -> String {
    format!("\"{}\"", escape(file))
}
