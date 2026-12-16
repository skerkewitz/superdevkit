//! Formulas: the numbers and conditions of an actor's rows, as a person writes them in a spreadsheet.
//!
//! `min(14 + level, 22)`, `if(scared_left > 0, 6, 0)`, `state = chase and scatter != was_scatter`,
//! `towards(mouse.cell_x + 3 * step_x(mouse.dir), mouse.cell_y)`. Whole numbers, names, `+ - * / %`,
//! comparisons (`=` or `==`, `!=`, `<`, `<=`, `>`, `>=`), `and`, `or`, `not`, parentheses, calls, and
//! `actor.name` for a field of a kind that has one actor. [`parse`] makes the tree; the module
//! `behaviour` gives the names their meaning and writes the C.

/// A formula's tree.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Expr {
    Number(i64),
    /// a name: a field, a variable, a choice, a state, an animation
    Name(String),
    /// `actor.name`
    Member(String, String),
    Call(String, Vec<Expr>),
    Unary(Op, Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Neg,
    Not,
    Mul,
    Div,
    Mod,
    Add,
    Sub,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
}

impl Op {
    /// The operator in C.
    pub(crate) fn c(self) -> &'static str {
        match self {
            Op::Neg => "-",
            Op::Not => "!",
            Op::Mul => "*",
            Op::Div => "/",
            Op::Mod => "%",
            Op::Add => "+",
            Op::Sub => "-",
            Op::Lt => "<",
            Op::Le => "<=",
            Op::Gt => ">",
            Op::Ge => ">=",
            Op::Eq => "==",
            Op::Ne => "!=",
            Op::And => "&&",
            Op::Or => "||",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(i64),
    Name(String),
    Sym(&'static str),
}

fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_alphanumeric() {
                i += 1;
            }
            let s: String = chars[start..i].iter().collect();
            let n = if let Some(hex) = s.strip_prefix("0x") { i64::from_str_radix(hex, 16) } else { s.parse::<i64>() };
            match n {
                Ok(n) if n <= 0x7FFF_FFFF => out.push(Token::Number(n)),
                _ => return Err(format!("'{s}' is no number this kit reads: digits, or 0x and hex digits, at most 2147483647")),
            }
        } else if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(Token::Name(chars[start..i].iter().collect()));
        } else {
            let two: String = chars[i..(i + 2).min(chars.len())].iter().collect();
            let sym = match two.as_str() {
                "==" => Some("=="),
                "!=" => Some("!="),
                "<=" => Some("<="),
                ">=" => Some(">="),
                _ => None,
            };
            if let Some(s) = sym {
                out.push(Token::Sym(s));
                i += 2;
                continue;
            }
            let one = match c {
                '+' => "+",
                '-' => "-",
                '*' => "*",
                '/' => "/",
                '%' => "%",
                '<' => "<",
                '>' => ">",
                '=' => "=",
                '(' => "(",
                ')' => ")",
                ',' => ",",
                '.' => ".",
                _ => return Err(format!("'{c}' has no meaning in a formula")),
            };
            out.push(Token::Sym(one));
            i += 1;
        }
    }
    Ok(out)
}

struct Parser {
    toks: Vec<Token>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.toks.get(self.at)
    }

    fn sym(&mut self, s: &str) -> bool {
        if matches!(self.peek(), Some(Token::Sym(t)) if *t == s) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn word(&mut self, w: &str) -> bool {
        if matches!(self.peek(), Some(Token::Name(n)) if n == w) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn or(&mut self) -> Result<Expr, String> {
        let mut e = self.and()?;
        while self.word("or") {
            e = Expr::Binary(Op::Or, Box::new(e), Box::new(self.and()?));
        }
        Ok(e)
    }

    fn and(&mut self) -> Result<Expr, String> {
        let mut e = self.not()?;
        while self.word("and") {
            e = Expr::Binary(Op::And, Box::new(e), Box::new(self.not()?));
        }
        Ok(e)
    }

    fn not(&mut self) -> Result<Expr, String> {
        if self.word("not") {
            return Ok(Expr::Unary(Op::Not, Box::new(self.not()?)));
        }
        self.compare()
    }

    fn compare(&mut self) -> Result<Expr, String> {
        let e = self.sum()?;
        let op = if self.sym("=") || self.sym("==") {
            Op::Eq
        } else if self.sym("!=") {
            Op::Ne
        } else if self.sym("<=") {
            Op::Le
        } else if self.sym(">=") {
            Op::Ge
        } else if self.sym("<") {
            Op::Lt
        } else if self.sym(">") {
            Op::Gt
        } else {
            return Ok(e);
        };
        let r = self.sum()?;
        if matches!(self.peek(), Some(Token::Sym("=" | "==" | "!=" | "<" | "<=" | ">" | ">="))) {
            return Err("two comparisons in a row: join them with and, as a < b and b < c".to_string());
        }
        Ok(Expr::Binary(op, Box::new(e), Box::new(r)))
    }

    fn sum(&mut self) -> Result<Expr, String> {
        let mut e = self.product()?;
        loop {
            let op = if self.sym("+") {
                Op::Add
            } else if self.sym("-") {
                Op::Sub
            } else {
                return Ok(e);
            };
            e = Expr::Binary(op, Box::new(e), Box::new(self.product()?));
        }
    }

    fn product(&mut self) -> Result<Expr, String> {
        let mut e = self.unary()?;
        loop {
            let op = if self.sym("*") {
                Op::Mul
            } else if self.sym("/") {
                Op::Div
            } else if self.sym("%") {
                Op::Mod
            } else {
                return Ok(e);
            };
            e = Expr::Binary(op, Box::new(e), Box::new(self.unary()?));
        }
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.sym("-") {
            return Ok(match self.unary()? {
                Expr::Number(n) => Expr::Number(-n),
                e => Expr::Unary(Op::Neg, Box::new(e)),
            });
        }
        self.atom()
    }

    fn atom(&mut self) -> Result<Expr, String> {
        match self.peek().cloned() {
            Some(Token::Number(n)) => {
                self.at += 1;
                Ok(Expr::Number(n))
            }
            Some(Token::Name(n)) if ["and", "or", "not"].contains(&n.as_str()) => Err(format!("'{n}' needs something before it")),
            Some(Token::Name(n)) => {
                self.at += 1;
                if self.sym("(") {
                    let mut args = Vec::new();
                    if !self.sym(")") {
                        loop {
                            args.push(self.or()?);
                            if self.sym(")") {
                                break;
                            }
                            if !self.sym(",") {
                                return Err(format!("the call of {n} needs a , or a ) here"));
                            }
                        }
                    }
                    return Ok(Expr::Call(n, args));
                }
                if self.sym(".") {
                    return match self.peek().cloned() {
                        Some(Token::Name(m)) => {
                            self.at += 1;
                            Ok(Expr::Member(n, m))
                        }
                        _ => Err(format!("{n}. needs the name of a field after it")),
                    };
                }
                Ok(Expr::Name(n))
            }
            Some(Token::Sym("(")) => {
                self.at += 1;
                let e = self.or()?;
                if !self.sym(")") {
                    return Err("a ( is not closed".to_string());
                }
                Ok(e)
            }
            Some(Token::Sym(s)) => Err(format!("'{s}' cannot stand here")),
            None => Err("the formula ends too early".to_string()),
        }
    }
}

/// A formula's tree, or why the text is none.
pub(crate) fn parse(text: &str) -> Result<Expr, String> {
    let toks = tokens(text)?;
    if toks.is_empty() {
        return Err("the formula is empty".to_string());
    }
    let mut p = Parser { toks, at: 0 };
    let e = p.or()?;
    if let Some(t) = p.peek() {
        return Err(match t {
            Token::Sym(")") => "a ) too many".to_string(),
            Token::Sym(s) => format!("'{s}' cannot stand here"),
            Token::Name(n) => format!("'{n}' cannot stand here: is an operator missing before it?"),
            Token::Number(n) => format!("'{n}' cannot stand here: is an operator missing before it?"),
        });
    }
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Box<Expr> {
        Box::new(Expr::Name(s.to_string()))
    }

    #[test]
    fn precedence_is_the_spreadsheet_s() {
        assert_eq!(
            parse("14 + level * 2").unwrap(),
            Expr::Binary(Op::Add, Box::new(Expr::Number(14)), Box::new(Expr::Binary(Op::Mul, n("level"), Box::new(Expr::Number(2)))))
        );
        assert_eq!(
            parse("a = 1 or b and not c").unwrap(),
            Expr::Binary(
                Op::Or,
                Box::new(Expr::Binary(Op::Eq, n("a"), Box::new(Expr::Number(1)))),
                Box::new(Expr::Binary(Op::And, n("b"), Box::new(Expr::Unary(Op::Not, n("c")))))
            )
        );
        assert_eq!(parse("a == -3").unwrap(), Expr::Binary(Op::Eq, n("a"), Box::new(Expr::Number(-3))));
    }

    #[test]
    fn calls_and_members() {
        assert_eq!(
            parse("towards(mouse.cell_x, 0x10)").unwrap(),
            Expr::Call("towards".to_string(), vec![Expr::Member("mouse".to_string(), "cell_x".to_string()), Expr::Number(16)])
        );
        assert_eq!(parse("wander()").unwrap(), Expr::Call("wander".to_string(), vec![]));
    }

    #[test]
    fn mistakes_say_what_is_wrong() {
        assert_eq!(parse("").unwrap_err(), "the formula is empty");
        assert_eq!(parse("(1 + 2").unwrap_err(), "a ( is not closed");
        assert_eq!(parse("1 + 2)").unwrap_err(), "a ) too many");
        assert_eq!(parse("a b").unwrap_err(), "'b' cannot stand here: is an operator missing before it?");
        assert_eq!(parse("1 < a < 3").unwrap_err(), "two comparisons in a row: join them with and, as a < b and b < c");
        assert_eq!(parse("a ? b").unwrap_err(), "'?' has no meaning in a formula");
        assert_eq!(parse("f(1 2)").unwrap_err(), "the call of f needs a , or a ) here");
        assert_eq!(parse("1 +").unwrap_err(), "the formula ends too early");
        assert_eq!(parse("99999999999").unwrap_err(), "'99999999999' is no number this kit reads: digits, or 0x and hex digits, at most 2147483647");
    }
}
