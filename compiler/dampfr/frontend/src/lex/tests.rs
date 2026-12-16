use super::*;

fn kinds(src: &str) -> Vec<TokKind> {
    let toks = lex(src, Arc::new("<test>".into())).expect("lex ok");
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
