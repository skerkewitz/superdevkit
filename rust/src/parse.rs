//! Hand-written recursive-descent C parser. Builds a parse tree whose nodes already have
//! placeholder types; the type-check pass (`check.rs`) fills in integer promotions and inserts
//! explicit `Convert` nodes.
//!
//! Covers the spike subset only. Grows one test at a time; currently enough for `wrap8.c`:
//! top-level variable declarations with optional scalar initialiser, a single `void foo(void)`
//! function definition, a block body, expression statements, and the C expression grammar from
//! assignment down to primary (with casts and unary minus).

use crate::ast::*;
use crate::lex::{IntSuffix, Keyword, Tok, TokKind};
use crate::source::SourcePos;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Debug)]
pub struct ParseError {
    pub pos: SourcePos,
    pub msg: String,
}

pub fn parse(toks: Vec<Tok>) -> Result<Program, ParseError> {
    let mut p = Parser { toks, i: 0, scope: HashMap::new() };
    p.program()
}

struct Parser {
    toks: Vec<Tok>,
    i: usize,
    /// Globals seen so far, by name.
    scope: HashMap<String, Rc<Variable>>,
}

impl Parser {
    fn peek(&self) -> &TokKind { &self.toks[self.i].kind }
    fn peek_pos(&self) -> &SourcePos { &self.toks[self.i].pos }
    fn bump(&mut self) -> &Tok { let t = &self.toks[self.i]; self.i += 1; t }

    fn err<S: Into<String>>(&self, msg: S) -> ParseError {
        ParseError { pos: self.peek_pos().clone(), msg: msg.into() }
    }

    fn expect(&mut self, want: &TokKind, what: &str) -> Result<SourcePos, ParseError> {
        if self.peek() == want {
            let pos = self.peek_pos().clone();
            self.bump();
            Ok(pos)
        } else {
            Err(self.err(format!("expected {what}, got {:?}", self.peek())))
        }
    }

    fn eat(&mut self, want: &TokKind) -> bool {
        if self.peek() == want { self.bump(); true } else { false }
    }

    // ---------- top ----------

    fn program(&mut self) -> Result<Program, ParseError> {
        let mut prog = Program::default();
        while self.peek() != &TokKind::Eof {
            self.top_decl(&mut prog)?;
        }
        Ok(prog)
    }

    /// Top-level declaration: either a function or a global variable.
    fn top_decl(&mut self, prog: &mut Program) -> Result<(), ParseError> {
        // Storage/qualifier keywords before the type: static, extern, const. The dump format
        // records neither storage class nor const on globals, so we accept and discard them
        // (except for tracking read-only on the Variable record, which is not dumped either).
        let mut read_only = false;
        loop {
            match self.peek() {
                TokKind::Kw(Keyword::Static) | TokKind::Kw(Keyword::Extern) => { self.bump(); }
                TokKind::Kw(Keyword::Const) => { self.bump(); read_only = true; }
                _ => break,
            }
        }
        let ty = self.type_specifier()?;
        // Allow a `const` after the type too: `uint8_t const x = 5;`.
        if let TokKind::Kw(Keyword::Const) = self.peek() { self.bump(); read_only = true; }
        let name_pos = self.peek_pos().clone();
        let name = self.ident()?;
        if self.peek() == &TokKind::LParen {
            self.function_def(prog, ty, name, name_pos)
        } else {
            self.global_var(prog, ty, name, name_pos, read_only)
        }
    }

    fn global_var(&mut self, prog: &mut Program, ty: Type, name: String, pos: SourcePos, read_only: bool) -> Result<(), ParseError> {
        let init = if self.eat(&TokKind::Assign) {
            let e = self.expression()?;
            Some(const_fold_scalar(&e)?)
        } else {
            None
        };
        self.expect(&TokKind::Semi, ";")?;
        let label = format!("_g_{name}");
        let var = Rc::new(Variable {
            name: name.clone(), label, ty, kind: Kind::Global, pos, read_only,
        });
        self.scope.insert(name, var.clone());
        if let Some(v) = init {
            prog.initial_values.push((var.clone(), v));
        }
        prog.globals.push(var);
        Ok(())
    }

    fn function_def(&mut self, prog: &mut Program, ret_ty: Type, name: String, pos: SourcePos) -> Result<(), ParseError> {
        self.expect(&TokKind::LParen, "(")?;
        // only `(void)` parameters in the spike
        self.expect(&TokKind::Kw(Keyword::Void), "void (parameterless function)")?;
        self.expect(&TokKind::RParen, ")")?;
        let body = self.block()?;
        let label = format!("_f_{name}");
        let f = Function {
            name, label, return_type: ret_ty, param_types: vec![], pos,
            params: vec![], locals: vec![], body: Some(body),
        };
        prog.functions.push(f);
        Ok(())
    }

    // ---------- types ----------

    fn type_specifier(&mut self) -> Result<Type, ParseError> {
        // void keyword
        if self.peek() == &TokKind::Kw(Keyword::Void) {
            self.bump();
            return Ok(Type::Void);
        }
        // typedef integer name from <stdint.h>: uint8_t, int8_t, uint16_t, int16_t, uint32_t,
        // int32_t (the subset currently supported). Not yet: char, bool.
        if let TokKind::Ident(name) = self.peek().clone() {
            let it = match name.as_str() {
                "uint8_t" => U8, "int8_t" => I8,
                "uint16_t" => U16, "int16_t" => I16,
                "uint32_t" => U32, "int32_t" => I32,
                _ => return Err(self.err(format!("expected a type, got identifier {name:?}"))),
            };
            self.bump();
            Ok(Type::Int(it))
        } else {
            Err(self.err("expected a type specifier"))
        }
    }

    fn ident(&mut self) -> Result<String, ParseError> {
        if let TokKind::Ident(_) = self.peek() {
            let tok = self.bump();
            if let TokKind::Ident(name) = &tok.kind { Ok(name.clone()) } else { unreachable!() }
        } else {
            Err(self.err("expected identifier"))
        }
    }

    // ---------- statements ----------

    fn block(&mut self) -> Result<Stmt, ParseError> {
        let open = self.expect(&TokKind::LBrace, "{")?;
        let mut statements = Vec::new();
        while self.peek() != &TokKind::RBrace {
            statements.push(self.statement()?);
        }
        let end = self.expect(&TokKind::RBrace, "}")?;
        Ok(Stmt::Block { statements, pos: open, end })
    }

    fn statement(&mut self) -> Result<Stmt, ParseError> {
        match self.peek() {
            TokKind::LBrace => self.block(),
            TokKind::Kw(Keyword::Return) => {
                let pos = self.peek_pos().clone(); self.bump();
                let value = if self.peek() == &TokKind::Semi { None } else { Some(self.expression()?) };
                self.expect(&TokKind::Semi, ";")?;
                Ok(Stmt::Return { value, pos })
            }
            _ => {
                let pos = self.peek_pos().clone();
                let e = self.expression()?;
                self.expect(&TokKind::Semi, ";")?;
                Ok(Stmt::Expr { expr: e, pos })
            }
        }
    }

    // ---------- expressions ----------
    // Precedence climbing, from lowest (assignment) to highest (primary).

    fn expression(&mut self) -> Result<Expr, ParseError> { self.assign() }

    fn assign(&mut self) -> Result<Expr, ParseError> {
        let left = self.conditional()?;
        // Plain assignment.
        if self.peek() == &TokKind::Assign {
            let pos = self.peek_pos().clone(); self.bump();
            let right = self.assign()?;
            return Ok(Expr::Assign { target: Box::new(left), value: Box::new(right), pos });
        }
        // Compound assignment desugars to `lhs = lhs op rhs`. Matches AstBuilder.
        let compound = match self.peek() {
            TokKind::PlusAssign    => Some(BinOp::Add),
            TokKind::MinusAssign   => Some(BinOp::Sub),
            TokKind::StarAssign    => Some(BinOp::Mul),
            TokKind::SlashAssign   => Some(BinOp::Div),
            TokKind::PercentAssign => Some(BinOp::Mod),
            TokKind::AmpAssign     => Some(BinOp::And),
            TokKind::PipeAssign    => Some(BinOp::Or),
            TokKind::CaretAssign   => Some(BinOp::Xor),
            TokKind::ShlAssign     => Some(BinOp::Shl),
            TokKind::ShrAssign     => Some(BinOp::Shr),
            _ => None,
        };
        if let Some(op) = compound {
            let pos = self.peek_pos().clone(); self.bump();
            let right = self.assign()?;
            // Simple case only: lhs must be a Var. Index/Member/Deref lvalues would need a
            // temporary to avoid double evaluation (C semantics: lhs evaluated once).
            let lhs_clone = left.clone();
            let binop = Expr::Binary {
                op, left: Box::new(lhs_clone), right: Box::new(right), ty: U32, pos: pos.clone(),
            };
            return Ok(Expr::Assign { target: Box::new(left), value: Box::new(binop), pos });
        }
        Ok(left)
    }

    fn conditional(&mut self) -> Result<Expr, ParseError> {
        let c = self.log_or()?;
        if self.peek() == &TokKind::Question {
            let pos = self.peek_pos().clone(); self.bump();
            let t = self.expression()?;
            self.expect(&TokKind::Colon, ":")?;
            let e = self.assign()?;
            let ty = t.ty();
            return Ok(Expr::Conditional { cond: Box::new(c), then: Box::new(t), otherwise: Box::new(e), ty, pos });
        }
        Ok(c)
    }

    fn log_or(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.log_and()?;
        while self.peek() == &TokKind::OrOr {
            let pos = self.peek_pos().clone(); self.bump();
            let r = self.log_and()?;
            e = Expr::Logical { and: false, left: Box::new(e), right: Box::new(r), pos };
        }
        Ok(e)
    }
    fn log_and(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.bit_or()?;
        while self.peek() == &TokKind::AndAnd {
            let pos = self.peek_pos().clone(); self.bump();
            let r = self.bit_or()?;
            e = Expr::Logical { and: true, left: Box::new(e), right: Box::new(r), pos };
        }
        Ok(e)
    }

    fn bit_or(&mut self) -> Result<Expr, ParseError> { self.left_assoc(&[(TokKind::Pipe, BinOp::Or)], Self::bit_xor) }
    fn bit_xor(&mut self) -> Result<Expr, ParseError> { self.left_assoc(&[(TokKind::Caret, BinOp::Xor)], Self::bit_and) }
    fn bit_and(&mut self) -> Result<Expr, ParseError> { self.left_assoc(&[(TokKind::Amp, BinOp::And)], Self::equality) }
    fn equality(&mut self) -> Result<Expr, ParseError> {
        self.left_assoc(&[(TokKind::Eq, BinOp::Eq), (TokKind::Ne, BinOp::Ne)], Self::relational)
    }
    fn relational(&mut self) -> Result<Expr, ParseError> {
        self.left_assoc(&[(TokKind::Lt, BinOp::Lt), (TokKind::Le, BinOp::Le), (TokKind::Gt, BinOp::Gt), (TokKind::Ge, BinOp::Ge)], Self::shift)
    }
    fn shift(&mut self) -> Result<Expr, ParseError> {
        self.left_assoc(&[(TokKind::Shl, BinOp::Shl), (TokKind::Shr, BinOp::Shr)], Self::additive)
    }
    fn additive(&mut self) -> Result<Expr, ParseError> {
        self.left_assoc(&[(TokKind::Plus, BinOp::Add), (TokKind::Minus, BinOp::Sub)], Self::multiplicative)
    }
    fn multiplicative(&mut self) -> Result<Expr, ParseError> {
        self.left_assoc(&[(TokKind::Star, BinOp::Mul), (TokKind::Slash, BinOp::Div), (TokKind::Percent, BinOp::Mod)], Self::unary)
    }

    fn left_assoc(&mut self, ops: &[(TokKind, BinOp)], next: fn(&mut Self) -> Result<Expr, ParseError>) -> Result<Expr, ParseError> {
        let mut e = next(self)?;
        loop {
            let matched = ops.iter().find(|(k, _)| self.peek() == k).map(|(_, op)| *op);
            match matched {
                None => break,
                Some(op) => {
                    let pos = self.peek_pos().clone(); self.bump();
                    let r = next(self)?;
                    // placeholder type: U32 (resolved by type check)
                    e = Expr::Binary { op, left: Box::new(e), right: Box::new(r), ty: U32, pos };
                }
            }
        }
        Ok(e)
    }

    fn unary(&mut self) -> Result<Expr, ParseError> {
        match self.peek().clone() {
            TokKind::Minus => {
                let pos = self.peek_pos().clone(); self.bump();
                let op = self.unary()?;
                Ok(Expr::Unary { op: UnOp::Neg, operand: Box::new(op), ty: U32, pos })
            }
            TokKind::Plus => {
                // Unary `+` triggers integer promotion on its operand but adds no
                // operation; AstBuilder emits just the promoted operand.
                let pos = self.peek_pos().clone(); self.bump();
                let op = self.unary()?;
                // Mark with a promoting Convert; check pass folds it into i32 if narrower.
                Ok(Expr::Convert { operand: Box::new(op), ty: I32, explicit: false, pos })
            }
            TokKind::Tilde => {
                let pos = self.peek_pos().clone(); self.bump();
                let op = self.unary()?;
                Ok(Expr::Unary { op: UnOp::Not, operand: Box::new(op), ty: U32, pos })
            }
            TokKind::Bang => {
                let pos = self.peek_pos().clone(); self.bump();
                let op = self.unary()?;
                Ok(Expr::LogicalNot { operand: Box::new(op), pos })
            }
            TokKind::LParen if self.is_cast_ahead() => {
                let pos = self.peek_pos().clone(); self.bump();
                let ty = self.type_specifier()?;
                self.expect(&TokKind::RParen, ")")?;
                let op = self.unary()?;
                let it = match ty {
                    Type::Int(it) => it,
                    Type::Void => return Err(self.err("cast to void not supported")),
                };
                Ok(Expr::Convert { operand: Box::new(op), ty: it, explicit: true, pos })
            }
            _ => self.postfix(),
        }
    }

    /// Look-ahead for `( type ) ...` — a cast expression.
    fn is_cast_ahead(&self) -> bool {
        if self.toks[self.i].kind != TokKind::LParen { return false; }
        match &self.toks[self.i + 1].kind {
            TokKind::Kw(Keyword::Void) => true,
            TokKind::Ident(name) => matches!(name.as_str(),
                "uint8_t" | "int8_t" | "uint16_t" | "int16_t" | "uint32_t" | "int32_t"),
            _ => false,
        }
    }

    fn postfix(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.primary()?;
        loop {
            match self.peek() {
                TokKind::Inc => {
                    let pos = self.peek_pos().clone(); self.bump();
                    e = Expr::PostIncDec { target: Box::new(e), increment: true, step: 1, pos };
                }
                TokKind::Dec => {
                    let pos = self.peek_pos().clone(); self.bump();
                    e = Expr::PostIncDec { target: Box::new(e), increment: false, step: 1, pos };
                }
                _ => break,
            }
        }
        Ok(e)
    }

    fn primary(&mut self) -> Result<Expr, ParseError> {
        let pos = self.peek_pos().clone();
        match self.peek().clone() {
            TokKind::IntLit(v, suffix) => {
                self.bump();
                // C integer literal type rule, simplified: pick the smallest of int/unsigned
                // int/long/unsigned long... In our subset: `u`-suffixed → u32, else i32.
                let ty = match suffix {
                    IntSuffix::None | IntSuffix::L | IntSuffix::LL => I32,
                    IntSuffix::U | IntSuffix::UL | IntSuffix::ULL => U32,
                };
                Ok(Expr::Const { value: v as i64, ty, pos })
            }
            TokKind::CharLit(ch) => {
                self.bump();
                Ok(Expr::Const { value: ch as i64, ty: I32, pos })
            }
            TokKind::Ident(name) => {
                self.bump();
                let var = self.scope.get(&name)
                    .ok_or_else(|| ParseError { pos: pos.clone(), msg: format!("undeclared identifier {name:?}") })?
                    .clone();
                Ok(Expr::Var { var, pos })
            }
            TokKind::LParen => {
                self.bump();
                let e = self.expression()?;
                self.expect(&TokKind::RParen, ")")?;
                Ok(e)
            }
            _ => Err(self.err(format!("unexpected {:?} in expression", self.peek()))),
        }
    }
}

/// Fold a scalar initialiser expression to a constant. Supports literals, unary minus/plus,
/// and the integer arithmetic our spike needs. Not full constant folding — that's the
/// evaluator in the full type check.
fn const_fold_scalar(e: &Expr) -> Result<i64, ParseError> {
    match e {
        Expr::Const { value, .. } => Ok(*value),
        Expr::Unary { op: UnOp::Neg, operand, .. } => Ok(-const_fold_scalar(operand)?),
        Expr::Unary { op: UnOp::Not, operand, .. } => Ok(!const_fold_scalar(operand)?),
        _ => Err(ParseError { pos: e.pos().clone(), msg: "non-constant initialiser not supported in the spike".into() }),
    }
}
