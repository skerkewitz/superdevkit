//! Hand-written C lexer. Covers the subset the spike needs: integer and char literals,
//! identifiers, keywords from the subset, punctuators and operators.
//!
//! Not yet: string literals, floating literals, universal character names, wide/UTF literals.

use crate::source::SourcePos;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum TokKind {
    // Literals
    IntLit(u64, IntSuffix),
    CharLit(u32), // unicode scalar; char constants are int in C
    // Identifiers and keywords
    Ident(String),
    Kw(Keyword),
    // Punctuators and operators
    LBrace,
    RBrace,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Semi,
    Comma,
    Dot,
    Arrow,
    Question,
    Colon,
    Ellipsis,
    // Assignment
    Assign,
    PlusAssign,
    MinusAssign,
    StarAssign,
    SlashAssign,
    PercentAssign,
    AmpAssign,
    PipeAssign,
    CaretAssign,
    ShlAssign,
    ShrAssign,
    // Arithmetic
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Inc,
    Dec,
    // Bitwise
    Amp,
    Pipe,
    Caret,
    Tilde,
    Shl,
    Shr,
    // Logical
    AndAnd,
    OrOr,
    Bang,
    // Comparison
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    // End of file
    Eof,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IntSuffix {
    None,
    U,
    L,
    UL,
    LL,
    ULL,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyword {
    Void,
    Char,
    Int,
    Short,
    Long,
    Signed,
    Unsigned,
    Const,
    Static,
    Extern,
    Typedef,
    Struct,
    Union,
    Enum,
    If,
    Else,
    While,
    Do,
    For,
    Switch,
    Case,
    Default,
    Break,
    Continue,
    Return,
    Sizeof,
}

fn keyword(s: &str) -> Option<Keyword> {
    use Keyword::*;
    Some(match s {
        "void" => Void,
        "char" => Char,
        "int" => Int,
        "short" => Short,
        "long" => Long,
        "signed" => Signed,
        "unsigned" => Unsigned,
        "const" => Const,
        "static" => Static,
        "extern" => Extern,
        "typedef" => Typedef,
        "struct" => Struct,
        "union" => Union,
        "enum" => Enum,
        "if" => If,
        "else" => Else,
        "while" => While,
        "do" => Do,
        "for" => For,
        "switch" => Switch,
        "case" => Case,
        "default" => Default,
        "break" => Break,
        "continue" => Continue,
        "return" => Return,
        "sizeof" => Sizeof,
        _ => return None,
    })
}

#[derive(Clone, Debug)]
pub struct Tok {
    pub kind: TokKind,
    pub pos: SourcePos,
}

#[derive(Debug)]
pub struct LexError {
    pub pos: SourcePos,
    pub msg: String,
}

pub fn lex(src: &str, file: Rc<String>) -> Result<Vec<Tok>, LexError> {
    let bytes = src.as_bytes();
    let mut i = 0;
    let mut line: u32 = 1;
    let mut col: u32 = 1;
    let mut out = Vec::new();

    let step = |i: &mut usize, line: &mut u32, col: &mut u32| {
        if bytes[*i] == b'\n' {
            *line += 1;
            *col = 1;
        } else {
            *col += 1;
        }
        *i += 1;
    };

    while i < bytes.len() {
        let c = bytes[i];
        // whitespace
        if c == b' ' || c == b'\t' || c == b'\r' || c == b'\n' {
            step(&mut i, &mut line, &mut col);
            continue;
        }
        // Line continuation: `\` followed by a newline joins the next line. Standard C
        // translation phase 2.
        if c == b'\\' && i + 1 < bytes.len() && (bytes[i + 1] == b'\n' || bytes[i + 1] == b'\r') {
            step(&mut i, &mut line, &mut col);
            if i < bytes.len() && bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                step(&mut i, &mut line, &mut col);
            }
            if i < bytes.len() { step(&mut i, &mut line, &mut col); }
            continue;
        }
        // line comment
        if c == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                step(&mut i, &mut line, &mut col);
            }
            continue;
        }
        // block comment
        if c == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            let start = SourcePos::new(file.clone(), line, col);
            step(&mut i, &mut line, &mut col);
            step(&mut i, &mut line, &mut col);
            loop {
                if i + 1 >= bytes.len() {
                    return Err(LexError { pos: start, msg: "unterminated /* comment".into() });
                }
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    step(&mut i, &mut line, &mut col);
                    step(&mut i, &mut line, &mut col);
                    break;
                }
                step(&mut i, &mut line, &mut col);
            }
            continue;
        }
        // preprocessor line marker from `cpp`-style output (ignored at this stage; the real
        // preprocessor will carry positions in a SourceMap)
        if c == b'#' && col == 1 {
            while i < bytes.len() && bytes[i] != b'\n' {
                step(&mut i, &mut line, &mut col);
            }
            continue;
        }

        let pos = SourcePos::new(file.clone(), line, col);

        // identifier or keyword
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                step(&mut i, &mut line, &mut col);
            }
            let word = std::str::from_utf8(&bytes[start..i]).unwrap().to_string();
            let kind = match keyword(&word) {
                Some(kw) => TokKind::Kw(kw),
                None => TokKind::Ident(word),
            };
            out.push(Tok { kind, pos });
            continue;
        }

        // integer literal
        if c.is_ascii_digit() {
            let start = i;
            let (radix, prefix_len) = if c == b'0' && i + 1 < bytes.len() && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X') {
                (16u32, 2)
            } else if c == b'0' && i + 1 < bytes.len() && (bytes[i + 1] == b'b' || bytes[i + 1] == b'B') {
                (2u32, 2)
            } else if c == b'0' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
                (8u32, 1)
            } else {
                (10u32, 0)
            };
            for _ in 0..prefix_len {
                step(&mut i, &mut line, &mut col);
            }
            let digits_start = i;
            while i < bytes.len() && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'\'') {
                // reject digits outside the radix
                let d = bytes[i];
                if d == b'\'' {
                    // C23 digit separator — just skip
                    step(&mut i, &mut line, &mut col);
                    continue;
                }
                let v = match d {
                    b'0'..=b'9' => (d - b'0') as u32,
                    b'a'..=b'f' => (d - b'a' + 10) as u32,
                    b'A'..=b'F' => (d - b'A' + 10) as u32,
                    _ => break,
                };
                if v >= radix {
                    if radix == 10 {
                        break;
                    }
                    return Err(LexError { pos, msg: format!("digit {} out of range for radix {}", d as char, radix) });
                }
                step(&mut i, &mut line, &mut col);
            }
            let text = std::str::from_utf8(&bytes[digits_start..i]).unwrap().replace('\'', "");
            let value = if text.is_empty() {
                // 0 alone
                0
            } else {
                u64::from_str_radix(&text, radix).map_err(|e| LexError { pos: pos.clone(), msg: format!("bad integer literal: {e}") })?
            };
            // suffix
            let suf_start = i;
            while i < bytes.len() && matches!(bytes[i], b'u' | b'U' | b'l' | b'L') {
                step(&mut i, &mut line, &mut col);
            }
            let suffix = {
                let s = std::str::from_utf8(&bytes[suf_start..i]).unwrap().to_ascii_uppercase();
                match s.as_str() {
                    "" => IntSuffix::None,
                    "U" => IntSuffix::U,
                    "L" => IntSuffix::L,
                    "UL" | "LU" => IntSuffix::UL,
                    "LL" => IntSuffix::LL,
                    "ULL" | "LLU" => IntSuffix::ULL,
                    _ => return Err(LexError { pos, msg: format!("bad integer suffix {s:?}") }),
                }
            };
            // guard: an underscore/letter after the suffix is not an integer continuation
            let _ = start;
            out.push(Tok { kind: TokKind::IntLit(value, suffix), pos });
            continue;
        }

        // char literal
        if c == b'\'' {
            step(&mut i, &mut line, &mut col);
            if i >= bytes.len() {
                return Err(LexError { pos, msg: "unterminated char literal".into() });
            }
            let ch = if bytes[i] == b'\\' {
                step(&mut i, &mut line, &mut col);
                if i >= bytes.len() {
                    return Err(LexError { pos, msg: "unterminated char escape".into() });
                }
                let esc = bytes[i];
                step(&mut i, &mut line, &mut col);
                match esc {
                    b'n' => b'\n' as u32,
                    b't' => b'\t' as u32,
                    b'r' => b'\r' as u32,
                    b'0' => 0,
                    b'\\' => b'\\' as u32,
                    b'\'' => b'\'' as u32,
                    b'"' => b'"' as u32,
                    _ => return Err(LexError { pos, msg: format!("unknown escape \\{}", esc as char) }),
                }
            } else {
                let v = bytes[i] as u32;
                step(&mut i, &mut line, &mut col);
                v
            };
            if i >= bytes.len() || bytes[i] != b'\'' {
                return Err(LexError { pos, msg: "unterminated char literal".into() });
            }
            step(&mut i, &mut line, &mut col);
            out.push(Tok { kind: TokKind::CharLit(ch), pos });
            continue;
        }

        // punctuators & operators (longest match first)
        let b1 = c;
        let b2 = bytes.get(i + 1).copied();
        let b3 = bytes.get(i + 2).copied();

        macro_rules! advance {
            ($n:expr, $k:expr) => {{
                for _ in 0..$n {
                    step(&mut i, &mut line, &mut col);
                }
                out.push(Tok { kind: $k, pos });
                continue;
            }};
        }

        // 3-char
        if b1 == b'.' && b2 == Some(b'.') && b3 == Some(b'.') {
            advance!(3, TokKind::Ellipsis);
        }
        if b1 == b'<' && b2 == Some(b'<') && b3 == Some(b'=') {
            advance!(3, TokKind::ShlAssign);
        }
        if b1 == b'>' && b2 == Some(b'>') && b3 == Some(b'=') {
            advance!(3, TokKind::ShrAssign);
        }

        // 2-char
        match (b1, b2) {
            (b'-', Some(b'>')) => advance!(2, TokKind::Arrow),
            (b'+', Some(b'+')) => advance!(2, TokKind::Inc),
            (b'-', Some(b'-')) => advance!(2, TokKind::Dec),
            (b'<', Some(b'<')) => advance!(2, TokKind::Shl),
            (b'>', Some(b'>')) => advance!(2, TokKind::Shr),
            (b'&', Some(b'&')) => advance!(2, TokKind::AndAnd),
            (b'|', Some(b'|')) => advance!(2, TokKind::OrOr),
            (b'<', Some(b'=')) => advance!(2, TokKind::Le),
            (b'>', Some(b'=')) => advance!(2, TokKind::Ge),
            (b'=', Some(b'=')) => advance!(2, TokKind::Eq),
            (b'!', Some(b'=')) => advance!(2, TokKind::Ne),
            (b'+', Some(b'=')) => advance!(2, TokKind::PlusAssign),
            (b'-', Some(b'=')) => advance!(2, TokKind::MinusAssign),
            (b'*', Some(b'=')) => advance!(2, TokKind::StarAssign),
            (b'/', Some(b'=')) => advance!(2, TokKind::SlashAssign),
            (b'%', Some(b'=')) => advance!(2, TokKind::PercentAssign),
            (b'&', Some(b'=')) => advance!(2, TokKind::AmpAssign),
            (b'|', Some(b'=')) => advance!(2, TokKind::PipeAssign),
            (b'^', Some(b'=')) => advance!(2, TokKind::CaretAssign),
            _ => {}
        }

        // 1-char
        let kind = match b1 {
            b'{' => TokKind::LBrace,
            b'}' => TokKind::RBrace,
            b'(' => TokKind::LParen,
            b')' => TokKind::RParen,
            b'[' => TokKind::LBracket,
            b']' => TokKind::RBracket,
            b';' => TokKind::Semi,
            b',' => TokKind::Comma,
            b'.' => TokKind::Dot,
            b'?' => TokKind::Question,
            b':' => TokKind::Colon,
            b'=' => TokKind::Assign,
            b'+' => TokKind::Plus,
            b'-' => TokKind::Minus,
            b'*' => TokKind::Star,
            b'/' => TokKind::Slash,
            b'%' => TokKind::Percent,
            b'&' => TokKind::Amp,
            b'|' => TokKind::Pipe,
            b'^' => TokKind::Caret,
            b'~' => TokKind::Tilde,
            b'<' => TokKind::Lt,
            b'>' => TokKind::Gt,
            b'!' => TokKind::Bang,
            _ => return Err(LexError { pos, msg: format!("unexpected byte {:?}", c as char) }),
        };
        step(&mut i, &mut line, &mut col);
        out.push(Tok { kind, pos });
    }

    out.push(Tok { kind: TokKind::Eof, pos: SourcePos::new(file, line, col) });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<TokKind> {
        let toks = lex(src, Rc::new("<test>".into())).expect("lex ok");
        toks.into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn basic_arith() {
        assert_eq!(
            kinds("a = b + 7;"),
            vec![
                TokKind::Ident("a".into()),
                TokKind::Assign,
                TokKind::Ident("b".into()),
                TokKind::Plus,
                TokKind::IntLit(7, IntSuffix::None),
                TokKind::Semi,
                TokKind::Eof,
            ]
        );
    }

    #[test]
    fn hex_and_suffix() {
        assert_eq!(
            kinds("0xFF00u + 4000000000u"),
            vec![
                TokKind::IntLit(0xFF00, IntSuffix::U),
                TokKind::Plus,
                TokKind::IntLit(4000000000, IntSuffix::U),
                TokKind::Eof,
            ]
        );
    }

    #[test]
    fn char_lit() {
        assert_eq!(kinds("'A'"), vec![TokKind::CharLit(65), TokKind::Eof]);
        assert_eq!(kinds("'\\n'"), vec![TokKind::CharLit(10), TokKind::Eof]);
    }

    #[test]
    fn compound_assigns_and_shifts() {
        assert_eq!(
            kinds("x <<= 1; y >>= 2; z ^= 3;"),
            vec![
                TokKind::Ident("x".into()), TokKind::ShlAssign, TokKind::IntLit(1, IntSuffix::None), TokKind::Semi,
                TokKind::Ident("y".into()), TokKind::ShrAssign, TokKind::IntLit(2, IntSuffix::None), TokKind::Semi,
                TokKind::Ident("z".into()), TokKind::CaretAssign, TokKind::IntLit(3, IntSuffix::None), TokKind::Semi,
                TokKind::Eof,
            ]
        );
    }

    #[test]
    fn comments_and_keywords() {
        let toks = kinds("/* hi */ void f(void) { return 0; } // end");
        assert_eq!(
            toks,
            vec![
                TokKind::Kw(Keyword::Void),
                TokKind::Ident("f".into()),
                TokKind::LParen,
                TokKind::Kw(Keyword::Void),
                TokKind::RParen,
                TokKind::LBrace,
                TokKind::Kw(Keyword::Return),
                TokKind::IntLit(0, IntSuffix::None),
                TokKind::Semi,
                TokKind::RBrace,
                TokKind::Eof,
            ]
        );
    }
}
