//! Expressions. Each one is typed and converted as soon as it is read, like in Java's `AstBuilder`,
//! so that the errors come in the same order.

use super::value::{char_as_number, no_step, number, scalar, Note, Value};
use super::{error, refused, unsupported, Named, ParseError, Parser};
use crate::ast::*;
use crate::check::{common_int, decayed, fold, has_side_effects, value_type};
use crate::lex::{IntSuffix, Keyword, TokKind};
use crate::source::SourcePos;

type Parsed = Result<Value, ParseError>;

#[derive(Clone, Copy)]
enum Operator { And, Or, Other(BinOp) }

/// A binary operator and how strongly it binds.
fn operator(t: &TokKind) -> Option<(u8, Operator)> {
    use Operator::*;
    Some(match t {
        TokKind::OrOr => (1, Or),
        TokKind::AndAnd => (2, And),
        TokKind::Pipe => (3, Other(BinOp::Or)),
        TokKind::Caret => (4, Other(BinOp::Xor)),
        TokKind::Amp => (5, Other(BinOp::And)),
        TokKind::Eq => (6, Other(BinOp::Eq)),
        TokKind::Ne => (6, Other(BinOp::Ne)),
        TokKind::Lt => (7, Other(BinOp::Lt)),
        TokKind::Le => (7, Other(BinOp::Le)),
        TokKind::Gt => (7, Other(BinOp::Gt)),
        TokKind::Ge => (7, Other(BinOp::Ge)),
        TokKind::Shl => (8, Other(BinOp::Shl)),
        TokKind::Shr => (8, Other(BinOp::Shr)),
        TokKind::Plus => (9, Other(BinOp::Add)),
        TokKind::Minus => (9, Other(BinOp::Sub)),
        TokKind::Star => (10, Other(BinOp::Mul)),
        TokKind::Slash => (10, Other(BinOp::Div)),
        TokKind::Percent => (10, Other(BinOp::Mod)),
        _ => return None,
    })
}

/// The operator of a compound assignment.
fn compound_operator(t: &TokKind) -> Option<BinOp> {
    Some(match t {
        TokKind::PlusAssign => BinOp::Add,
        TokKind::MinusAssign => BinOp::Sub,
        TokKind::StarAssign => BinOp::Mul,
        TokKind::SlashAssign => BinOp::Div,
        TokKind::PercentAssign => BinOp::Mod,
        TokKind::AmpAssign => BinOp::And,
        TokKind::PipeAssign => BinOp::Or,
        TokKind::CaretAssign => BinOp::Xor,
        TokKind::ShlAssign => BinOp::Shl,
        TokKind::ShrAssign => BinOp::Shr,
        _ => return None,
    })
}

/// What C or GNU C have as an expression and dampf does not.
fn is_unsupported_primary(name: &str) -> bool {
    matches!(name, "__func__" | "__FUNCTION__" | "__PRETTY_FUNCTION__" | "__builtin_va_arg" | "__builtin_offsetof"
        | "__builtin_choose_expr" | "__builtin_types_compatible_p" | "__builtin_tgmath" | "__builtin_complex")
}

impl Parser {
    /// `expression` of C's grammar, of which dampf has no comma operator.
    pub(super) fn expression(&mut self) -> Parsed {
        let start = self.peek_pos().clone();
        let v = self.assign()?;
        if self.peek() == &TokKind::Comma {
            return Err(unsupported(&start, "the comma operator"));
        }
        Ok(v)
    }

    /// An expression used as a value.
    pub(super) fn value(&mut self) -> Parsed {
        let v = self.expression()?;
        Ok(self.rvalue(v))
    }

    /// A value that is tested for being zero.
    pub(super) fn condition(&mut self) -> Result<Expr, ParseError> {
        let start = self.peek_pos().clone();
        let v = self.value()?;
        scalar(&v, &start)?;
        Ok(v.e)
    }

    /// The value of a constant expression, or `None` if it is none.
    pub(super) fn constant(&mut self) -> Result<Option<i64>, ParseError> {
        Ok(fold(&self.conditional()?.e))
    }

    pub(super) fn assign(&mut self) -> Parsed {
        let (at, start) = (self.i, self.peek_pos().clone());
        let target = self.conditional()?;
        let compound = compound_operator(self.peek());
        if compound.is_none() && self.peek() != &TokKind::Assign {
            return Ok(target);
        }
        if self.last_unary != (at, self.i) {
            return Err(self.err(format!("unexpected {:?}", self.peek()))); // C's grammar: u + 1 = 2 is none
        }
        let pos = self.bump().pos.clone();
        self.check_assignable(&target, &start)?;
        let Some(op) = compound else {
            let value_start = self.peek_pos().clone();
            let value = self.assign()?;
            let value = self.rvalue(value);
            self.constant_fits(&value, &target.ty(), &value_start);
            self.mark_written(&target.e);
            let value = self.assign_convert(value, &target.ty(), &pos)?;
            return Ok(Expr::Assign { target: Box::new(target.e), value: Box::new(value.e), pos }.into());
        };
        if self.statement_at == at && has_side_effects(&target.e) {
            return self.compound_statement(op, target, &start, pos);
        }
        let value = self.assign()?;
        let value = self.rvalue(value);
        self.compound(op, target, value, &start, &pos)
    }

    /// A statement `E1 op= E2` whose E1 has side effects (`a[next()] |= bit`): E1 must be evaluated
    /// once, so its address goes into a hidden local first, then `*t = *t op E2`. The statements go
    /// to `Parser::expanded`. (Inside a larger expression such an assignment is an error: there is no
    /// expression for "evaluate this first".)
    fn compound_statement(&mut self, op: BinOp, target: Value, start: &SourcePos, pos: SourcePos) -> Parsed {
        let ty = target.ty();
        let pointer = Type::Pointer { target: Box::new(ty.clone()), volatile_target: false };
        let label = format!("lhs{}", self.anonymous);
        self.anonymous += 1;
        let label = self.local_label("_l_", &label);
        let address = self.hidden_local("(the address of the left side)", label, pointer.clone(), &pos);
        let address = Expr::Var { var: address, pos: pos.clone() };
        let assign = |target: Expr, value: Expr| Stmt::Expr {
            expr: Expr::Assign { target: Box::new(target), value: Box::new(value), pos: pos.clone() }, pos: pos.clone(),
        };
        let first = assign(address.clone(), Expr::AddressOf { lvalue: Box::new(target.e), ty: pointer, pos: pos.clone() });
        let lvalue = Expr::Deref { pointer: Box::new(address), ty: ty.clone(), pos: pos.clone() };
        let right = self.assign()?;
        let right = self.rvalue(right);
        let value = self.binary_op(op, lvalue.clone().into(), right, &pos)?;
        let value = self.assign_convert(value, &ty, &pos)?;
        let second = assign(lvalue.clone(), value.e);
        self.expanded = Some(Stmt::Block { statements: vec![first, second], pos: start.clone(), end: start.clone() });
        Ok(lvalue.into())
    }

    /// Reads an expression; `never`: one that is never evaluated.
    fn unevaluated_if(&mut self, never: bool, read: impl FnOnce(&mut Parser) -> Parsed) -> Parsed {
        self.unevaluated += u32::from(never);
        let v = read(self);
        self.unevaluated -= u32::from(never);
        v
    }

    pub(super) fn conditional(&mut self) -> Parsed {
        let pos = self.peek_pos().clone();
        let cond = self.chain(1)?;
        if !self.eat(&TokKind::Question) {
            return Ok(cond);
        }
        let cond = self.rvalue(cond);
        scalar(&cond, &pos)?;
        // with a constant condition, the branch it does not take is never evaluated
        let known = fold(&cond.e);
        let then = self.unevaluated_if(known == Some(0), Parser::expression)?;
        let then = self.rvalue(then);
        self.expect(&TokKind::Colon, ":")?;
        let otherwise = self.unevaluated_if(known.is_some_and(|k| k != 0), Parser::conditional)?;
        let otherwise = self.rvalue(otherwise);
        let ty = match (value_type(&then.ty()), value_type(&otherwise.ty())) {
            (Type::Int(a), Type::Int(b)) => Type::Int(common_int(&a, &b)),
            (p @ Type::Pointer { .. }, _) | (_, p @ Type::Pointer { .. }) => p,
            _ => return Err(error(&pos, "the branches of ?: must both be numbers or pointers")),
        };
        let both = then.enum_of().filter(|d| otherwise.enum_of().as_ref() == Some(d));
        let mut result = match known {
            Some(k) => self.assign_convert(if k != 0 { then } else { otherwise }, &ty, &pos)?,
            None => {
                let then = Box::new(self.assign_convert(then, &ty, &pos)?.e);
                let otherwise = Box::new(self.assign_convert(otherwise, &ty, &pos)?.e);
                Expr::Conditional { cond: Box::new(cond.e), then, otherwise, ty, pos }.into()
            }
        };
        if let Some(both) = both {
            result.note = Note::Enum(both);
        }
        Ok(result)
    }

    /// The binary operators that bind at least as strongly as `min`, from left to right.
    fn chain(&mut self, min: u8) -> Parsed {
        let mut left = self.cast()?;
        while let Some((level, op)) = operator(self.peek()).filter(|(level, _)| *level >= min) {
            let pos = self.bump().pos.clone();
            left = match op {
                Operator::Other(op) => {
                    let right = self.chain(level + 1)?;
                    self.binary_op(op, left, right, &pos)?
                }
                Operator::And | Operator::Or => {
                    // 0 && x, 1 || x: x is never evaluated
                    let and = matches!(op, Operator::And);
                    let never = fold(&left.e).is_some_and(|k| (k == 0) == and);
                    let right = self.unevaluated_if(never, |p| p.chain(level + 1))?;
                    self.logical(and, left, right, &pos)?
                }
            };
        }
        Ok(left)
    }

    fn cast(&mut self) -> Parsed {
        if self.peek() != &TokKind::LParen || !self.starts_type(self.peek_at(1)) {
            return self.unary();
        }
        let pos = self.bump().pos.clone();
        let ty = self.type_name()?;
        self.expect(&TokKind::RParen, ")")?;
        if self.peek() == &TokKind::LBrace {
            return Err(unsupported(&pos, "compound literals"));
        }
        let operand = self.cast()?;
        let operand = self.rvalue(operand);
        self.cast_to(operand, &ty, &pos)
    }

    fn unary(&mut self) -> Parsed {
        let at = self.i;
        let v = self.unary_expression()?;
        self.last_unary = (at, self.i);
        Ok(v)
    }

    fn unary_expression(&mut self) -> Parsed {
        let pos = self.peek_pos().clone();
        match self.peek().clone() {
            t @ (TokKind::Inc | TokKind::Dec) => {
                self.bump();
                let target = self.unary()?;
                self.pre_step(target, t == TokKind::Inc, &pos)
            }
            TokKind::Kw(Keyword::Sizeof) => {
                self.bump();
                let ty = if self.peek() == &TokKind::LParen && self.starts_type(self.peek_at(1)) {
                    self.bump();
                    if let (TokKind::Ident(name), TokKind::LBracket) = (self.peek(), self.peek_at(1)) {
                        // Java fault e: its grammar reads sizeof(uint8_t[3]) as an element of a variable
                        return Err(error(self.peek_pos(), format!("'{name}' is not declared")));
                    }
                    let ty = self.type_name()?;
                    self.expect(&TokKind::RParen, ")")?;
                    ty
                } else {
                    self.unevaluated_if(true, Parser::unary)?.ty()
                };
                if !self.complete(&ty) {
                    return Err(error(&pos, "sizeof of an incomplete type"));
                }
                Ok(self.sizeof(&ty, &pos))
            }
            TokKind::Plus | TokKind::Minus | TokKind::Tilde | TokKind::Bang | TokKind::Star | TokKind::Amp => {
                let op = self.bump().kind.clone();
                let operand = self.cast()?;
                self.unary_operator(op, operand, pos)
            }
            TokKind::AndAnd => Err(unsupported(&pos, "this expression")), // GNU: the address of a label
            TokKind::Ident(name) if matches!(name.as_str(), "alignof" | "_Alignof" | "__alignof__" | "__alignof") =>
                Err(unsupported(&pos, format!("'{name}'"))),
            TokKind::Ident(name) if matches!(name.as_str(), "__extension__" | "__real__" | "__imag__") => {
                self.bump();
                if self.peek() == &TokKind::LParen && self.peek_at(1) == &TokKind::LBrace {
                    return Err(unsupported(&pos, "this expression"));
                }
                let operand = self.cast()?;
                number(&operand, &pos)?;
                Err(super::subset(&pos, format!("operator '{name}' is not supported yet")))
            }
            _ => self.postfix(),
        }
    }

    /// `++target` and `--target`. With side effects in the target it is evaluated once, by `target++`
    /// (whose value is the old one); the value is that plus one, in the target's type.
    fn pre_step(&mut self, target: Value, increment: bool, pos: &SourcePos) -> Parsed {
        let op = if increment { "++" } else { "--" };
        self.check_assignable(&target, pos)?;
        no_step(&target.e, op, pos)?;
        if !has_side_effects(&target.e) {
            return self.incremented(target, increment, pos);
        }
        let ty = target.ty();
        if let Type::Struct { .. } | Type::Void = ty {
            return Err(error(pos, format!("'{op}' needs a number or a pointer")));
        }
        self.check_element(&ty, pos)?;
        let old = Expr::PostIncDec { target: Box::new(target.e), increment, step: 1, pos: pos.clone() };
        let op = if increment { BinOp::Add } else { BinOp::Sub };
        let value = self.binary_op(op, old.into(), Value::constant(1, I32, pos), pos)?;
        self.assign_convert(value, &ty, pos)
    }

    fn unary_operator(&mut self, op: TokKind, operand: Value, pos: SourcePos) -> Parsed {
        if op == TokKind::Amp {
            if !super::value::is_lvalue(&operand.e) {
                return Err(error(&pos, "'&' needs a variable or an element"));
            }
            self.mark_read(&operand.e);
            self.mark_written(&operand.e);
            let ty = Type::Pointer { target: Box::new(operand.ty()), volatile_target: false };
            return Ok(Expr::AddressOf { lvalue: Box::new(operand.e), ty, pos }.into());
        }
        let operand = self.rvalue(operand);
        match op {
            TokKind::Star => match operand.ty() {
                Type::Pointer { target, .. } if *target == Type::Void => Err(error(&pos, "cannot dereference a void pointer")),
                Type::Pointer { target, .. } => Ok(Expr::Deref { pointer: Box::new(operand.e), ty: *target, pos }.into()),
                _ => Err(error(&pos, "'*' needs a pointer")),
            },
            TokKind::Bang => {
                scalar(&operand, &pos)?;
                Ok(match fold(&operand.e) {
                    Some(k) => Value::constant((k == 0) as i64, I32, &pos),
                    None => Expr::LogicalNot { operand: Box::new(operand.e), pos }.into(),
                })
            }
            TokKind::Minus => self.arithmetic(Some(UnOp::Neg), operand, &pos),
            TokKind::Tilde => self.arithmetic(Some(UnOp::Not), operand, &pos),
            _ => self.arithmetic(None, operand, &pos),
        }
    }

    fn postfix(&mut self) -> Parsed {
        let start = self.peek_pos().clone();
        let mut v = match self.peek().clone() {
            TokKind::Ident(name) if self.peek_at(1) == &TokKind::LParen && name != "_Generic" && !is_unsupported_primary(&name) => {
                self.bump();
                self.call(name, start.clone())?
            }
            t => {
                let named = matches!(t, TokKind::Ident(_)); // _Generic, or what dampf does not have
                if !named && self.toks[self.behind(self.i)].kind == TokKind::LParen {
                    return Err(unsupported(&start, "calls through expressions"));
                }
                self.primary()?
            }
        };
        loop {
            let pos = self.peek_pos().clone();
            match self.peek() {
                TokKind::Inc | TokKind::Dec => {
                    let increment = self.bump().kind == TokKind::Inc;
                    v = self.post_step(v, increment, &start, pos)?;
                }
                TokKind::LBracket => {
                    self.bump();
                    let index = self.value()?;
                    self.expect(&TokKind::RBracket, "]")?;
                    v = self.index(v, index, pos)?;
                }
                TokKind::Dot | TokKind::Arrow => {
                    let arrow = self.bump().kind == TokKind::Arrow;
                    let field = self.ident()?;
                    v = self.member(v, arrow, field, pos)?;
                }
                TokKind::LParen => return Err(unsupported(&start, "calling the result of an expression")),
                _ => return Ok(v),
            }
        }
    }

    fn post_step(&mut self, target: Value, increment: bool, start: &SourcePos, pos: SourcePos) -> Parsed {
        let op = if increment { "++" } else { "--" };
        self.check_assignable(&target, start)?;
        no_step(&target.e, op, &pos)?;
        self.check_element(&target.ty(), &pos)?;
        if let Type::Struct { .. } | Type::Void = target.ty() {
            return Err(error(&pos, format!("'{op}' needs a number or a pointer")));
        }
        char_as_number(&target, &pos)?;
        self.mark_read(&target.e);
        self.mark_written(&target.e);
        Ok(Expr::PostIncDec { target: Box::new(target.e), increment, step: 1, pos }.into())
    }

    /// `base[index]`, where either side may be the pointer (C allows `2[a]`).
    fn index(&mut self, base: Value, index: Value, pos: SourcePos) -> Parsed {
        let (base, index) = match decayed(&base.ty()) {
            Type::Pointer { .. } => (base, index),
            _ => (index, base),
        };
        let index = self.rvalue(index);
        let t = Type::Int(crate::check::promote_int(&number(&index, &pos)?));
        let Type::Pointer { target, .. } = decayed(&base.ty()) else {
            return Err(error(&pos, "'[]' needs an array or a pointer"));
        };
        self.mark_read(&base.e);
        if !self.complete(&target) {
            return Err(error(&pos, "indexing an array of incomplete type"));
        }
        self.convert(index, &t, &pos)
            .map(|index| Expr::Index { base: Box::new(base.e), index: Box::new(index.e), ty: *target, pos }.into())
    }

    /// `base.field`, or with `arrow` `base->field`, which is `(*base).field`.
    fn member(&mut self, base: Value, arrow: bool, field: String, pos: SourcePos) -> Parsed {
        let base = if arrow {
            let base = self.rvalue(base);
            let Type::Pointer { target, .. } = base.ty() else {
                return Err(error(&pos, "'->' needs a pointer to a struct"));
            };
            if !matches!(*target, Type::Struct { .. }) {
                return Err(error(&pos, "'->' needs a pointer to a struct"));
            }
            Expr::Deref { pointer: Box::new(base.e), ty: *target, pos: pos.clone() }
        } else {
            self.mark_read(&base.e); // reading a field reads the struct as a whole
            base.e
        };
        let Type::Struct { name } = base.ty() else {
            return Err(error(&pos, "'.' needs a struct"));
        };
        let ty = self.struct_defs.get(&name).and_then(|fields| fields.iter().find(|(n, _)| *n == field)).map(|(_, t)| t.clone())
            .ok_or_else(|| error(&pos, format!("struct {} has no field '{field}'", shown(&name))))?;
        if !super::value::is_lvalue(&base) {
            return Err(error(&pos, "'.' needs a struct that is a variable or an element"));
        }
        Ok(Expr::Member { base: Box::new(base), field, ty, pos }.into())
    }

    fn primary(&mut self) -> Parsed {
        let pos = self.peek_pos().clone();
        match self.peek().clone() {
            TokKind::IntLit(v, suffix) => {
                self.bump();
                Ok(Value::constant(v as i64, if suffix == IntSuffix::U { U32 } else { I32 }, &pos))
            }
            TokKind::CharLit(c) => {
                self.bump();
                Ok(Value::constant(c as i64, I32, &pos))
            }
            TokKind::Refused { message, subset } => Err(refused(&pos, message, subset)),
            TokKind::StringLit(_) => {
                let content = self.string_literal()?;
                let var = self.string_object(&content, &pos);
                Ok(Expr::Var { var, pos }.into())
            }
            TokKind::Ident(name) if name == "_Generic" => self.generic_selection(),
            TokKind::Ident(name) if is_unsupported_primary(&name) => Err(unsupported(&pos, "this expression")),
            TokKind::Ident(name) => {
                self.bump();
                // C23: the constants true, false and nullptr, which has the value 0 here
                match name.as_str() {
                    "true" => return Ok(Value::constant(1, I32, &pos)),
                    "false" => return Ok(Value::constant(0, I32, &pos)),
                    "nullptr" => return Ok(Value { note: Note::Nullptr, ..Value::constant(0, I32, &pos) }),
                    _ => {}
                }
                match self.lookup(&name) {
                    Some(Named::Var(var)) => Ok(Expr::Var { var: var.clone(), pos }.into()),
                    Some(Named::Enumerator(value, of)) => Ok(Value {
                        note: of.clone().map_or(Note::None, Note::Enum),
                        ..Value::constant(*value, I32, &pos)
                    }),
                    Some(Named::Function(_)) => Err(unsupported(&pos, "function pointers")),
                    None => Err(error(&pos, format!("'{name}' is not declared"))),
                }
            }
            TokKind::LParen if self.peek_at(1) == &TokKind::LBrace => Err(unsupported(&pos, "this expression")),
            TokKind::LParen => {
                self.bump();
                let v = self.expression()?;
                self.expect(&TokKind::RParen, ")")?;
                Ok(v)
            }
            _ => Err(self.err(format!("unexpected {:?} in expression", self.peek()))),
        }
    }

    /// C11 `_Generic(expr, type: value, ..., default: value)`: the type of `expr`, which is not
    /// evaluated, picks the branch, and the result is that branch's value. The types must be the same;
    /// nothing is converted. Only the chosen branch is read as an expression: the others leave no
    /// string literal in ROM.
    ///
    /// `_Generic(...)(args)` picks a function, so its branch must be a function's name, and the result
    /// is a direct call: dampf has no function pointers.
    fn generic_selection(&mut self) -> Parsed {
        let pos = self.bump().pos.clone();
        self.expect(&TokKind::LParen, "(")?;
        let control = self.assign()?;
        let want = self.rvalue(control).ty();
        if self.peek() != &TokKind::Comma {
            return Err(self.err(format!("expected ,, got {:?}", self.peek())));
        }
        let (mut matched, mut default) = (None, None);
        while self.eat(&TokKind::Comma) {
            let start = self.peek_pos().clone();
            if self.eat(&TokKind::Kw(Keyword::Default)) {
                if default.replace((self.i + 1, start.clone())).is_some() {
                    return Err(error(&start, "_Generic has more than one default"));
                }
            } else {
                if !self.starts_type(self.peek()) {
                    return Err(self.err(format!("expected a type, got {:?}", self.peek())));
                }
                let ty = self.type_name()?;
                if ty == want && matched.replace((self.i + 1, start.clone())).is_some() {
                    return Err(error(&start, format!("_Generic has two associations for type {}", ty.name())));
                }
            }
            self.expect(&TokKind::Colon, ":")?;
            while !matches!(self.peek(), TokKind::Comma | TokKind::RParen | TokKind::Eof) {
                self.i = self.behind(self.i);
            }
        }
        self.expect(&TokKind::RParen, ")")?;
        let after = self.i;
        let (chosen, start) = matched.or(default).ok_or_else(||
            error(&pos, format!("_Generic has no association for type {} and no default", want.name())))?;
        self.i = chosen;
        if self.toks[after].kind != TokKind::LParen {
            let value = self.assign()?;
            self.i = after;
            return Ok(value);
        }
        let (TokKind::Ident(name), TokKind::Comma | TokKind::RParen) = (self.peek().clone(), self.peek_at(1)) else {
            return Err(unsupported(&start, "_Generic branch in a call position must be a plain function name"));
        };
        if !matches!(self.lookup(&name), Some(Named::Function(_))) {
            return Err(error(&start, format!("'{name}' is not a function")));
        }
        let name_pos = self.peek_pos().clone();
        self.i = after;
        self.call(name, name_pos)
    }

    /// How many arguments stand between the `(` at the cursor and its `)`.
    pub(super) fn count_arguments(&self) -> usize {
        let mut i = self.i + 1;
        let mut commas = 0;
        while !matches!(self.toks[i].kind, TokKind::RParen | TokKind::Eof) {
            commas += usize::from(self.toks[i].kind == TokKind::Comma);
            i = self.behind(i);
        }
        if i == self.i + 1 { 0 } else { commas + 1 }
    }

    /// The arguments of a call, from its `(` to behind its `)`, each read by `read` with its number.
    pub(super) fn arguments<T>(
        &mut self, mut read: impl FnMut(&mut Parser, usize) -> Result<T, ParseError>,
    ) -> Result<Vec<T>, ParseError> {
        self.expect(&TokKind::LParen, "(")?;
        let mut args = Vec::new();
        while args.is_empty() && self.peek() != &TokKind::RParen || !args.is_empty() && self.eat(&TokKind::Comma) {
            args.push(read(self, args.len())?);
        }
        self.expect(&TokKind::RParen, ")")?;
        Ok(args)
    }

    /// A call of the function `name` at `pos`, from its arguments on.
    fn call(&mut self, name: String, pos: SourcePos) -> Parsed {
        let count = self.count_arguments();
        // DAMPF_LIKELY(cond) and DAMPF_UNLIKELY(cond): the value is the condition, and MIR lowering
        // passes the hint (`label`) on to the branch it decides.
        if let Some(hint @ ("likely" | "unlikely")) = name.strip_prefix("__dampf_") {
            let shown = format!("DAMPF_{}", hint.to_uppercase());
            if count != 1 {
                return Err(error(&pos, format!("{shown} takes one argument (a condition)")));
            }
            let condition = self.arguments(|p, _| p.assign())?.remove(0);
            let condition = self.rvalue(condition);
            if scalar(&condition, &pos).is_err() {
                return Err(error(&pos, format!("{shown}'s condition must be a scalar")));
            }
            return Ok(Expr::Unsupported {
                name: "BranchHint", ty: condition.ty(), pos, side_effects: has_side_effects(&condition.e), const_value: None,
                operands: vec![condition.e], label: Some(hint.to_string()),
            }.into());
        }
        let label = match self.lookup(&name) {
            Some(Named::Function(label)) => label.clone(),
            Some(_) => return Err(error(&pos, format!("'{name}' is not a function"))),
            None => return Err(error(&pos, format!("implicit declaration of function '{name}'"))),
        };
        let f = &self.functions[&label];
        let (ty, param_types) = (f.return_type.clone(), f.param_types.clone());
        if matches!(ty, Type::Struct { .. }) {
            return Err(super::subset(&pos, "calls to functions that return a struct by value are not supported"));
        }
        if count != param_types.len() {
            return Err(error(&pos, format!("'{name}' takes {} argument(s), not {count}", param_types.len())));
        }
        let args = self.arguments(|p, n| {
            let start = p.peek_pos().clone();
            let a = p.assign()?;
            let a = p.rvalue(a);
            p.constant_fits(&a, &param_types[n], &start);
            Ok(p.assign_convert(a, &param_types[n], &start)?.e)
        })?;
        if !self.first_call.iter().any(|(l, _)| *l == label) {
            self.first_call.push((label.clone(), pos.clone()));
        }
        let callee = Box::new(Expr::Unsupported {
            name: "FunctionName", ty: ty.clone(), pos: pos.clone(), side_effects: false, const_value: None,
            operands: Vec::new(), label: Some(label.clone()),
        });
        Ok(Expr::Call { callee, args, label: Some(label), param_types: Some(param_types), ty, pos }.into())
    }
}
