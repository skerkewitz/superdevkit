//! Typed AST — the Rust mirror of `dampf.ast.*`. Covers the spike subset only:
//! integer types, binary/unary/comparison/logical/cast/assign/postinc expressions,
//! block/expr/if/while/for/return/break/continue/do-while/switch statements, variables
//! with static storage, functions, programs. No pointers/arrays/structs/enums yet.

use crate::source::SourcePos;
use std::rc::Rc;

// ---------- types ----------

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Void,
    Int(IntType),
}

/// Integer type: `bits` is 8/16/32, `signed` as in C's signed/unsigned. `plain_char` marks
/// a `char` that is neither explicitly signed nor unsigned — relevant for the subset rule
/// in AstBuilder's docs, but semantically equivalent to i8 for gcc on x86-64.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IntType {
    pub bits: u8,
    pub signed: bool,
    pub plain_char: bool,
}

impl IntType {
    pub const fn new(bits: u8, signed: bool) -> Self {
        Self { bits, signed, plain_char: false }
    }
    pub fn name(&self) -> String {
        if self.plain_char {
            return "char".to_string();
        }
        format!("{}{}_t", if self.signed { "int" } else { "uint" }, self.bits)
    }
}

pub const I8: IntType = IntType::new(8, true);
pub const U8: IntType = IntType::new(8, false);
pub const I16: IntType = IntType::new(16, true);
pub const U16: IntType = IntType::new(16, false);
pub const I32: IntType = IntType::new(32, true);
pub const U32: IntType = IntType::new(32, false);

// ---------- variables ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Global,
    StaticLocal,
    Param,
    Local,
    Temp,
}

#[derive(Debug)]
pub struct Variable {
    pub name: String,
    pub label: String,
    pub ty: Type,
    pub kind: Kind,
    pub pos: SourcePos,
    pub read_only: bool,
}

// ---------- expressions ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add, Sub, Mul, Div, Mod, Shl, Shr, And, Or, Xor,
    Lt, Le, Gt, Ge, Eq, Ne,
}

impl BinOp {
    pub fn is_cmp(self) -> bool {
        matches!(self, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne)
    }
    pub fn is_shift(self) -> bool {
        matches!(self, BinOp::Shl | BinOp::Shr)
    }
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+", BinOp::Sub => "-", BinOp::Mul => "*", BinOp::Div => "/", BinOp::Mod => "%",
            BinOp::Shl => "<<", BinOp::Shr => ">>",
            BinOp::And => "&", BinOp::Or => "|", BinOp::Xor => "^",
            BinOp::Lt => "<", BinOp::Le => "<=", BinOp::Gt => ">", BinOp::Ge => ">=",
            BinOp::Eq => "==", BinOp::Ne => "!=",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp { Neg, Not }

impl UnOp {
    pub fn symbol(self) -> &'static str {
        match self { UnOp::Neg => "-", UnOp::Not => "~" }
    }
}

#[derive(Clone, Debug)]
pub enum Expr {
    Const { value: i64, ty: IntType, pos: SourcePos },
    Var { var: Rc<Variable>, pos: SourcePos },
    Binary { op: BinOp, left: Box<Expr>, right: Box<Expr>, ty: IntType, pos: SourcePos },
    Unary { op: UnOp, operand: Box<Expr>, ty: IntType, pos: SourcePos },
    LogicalNot { operand: Box<Expr>, pos: SourcePos },
    Logical { and: bool, left: Box<Expr>, right: Box<Expr>, pos: SourcePos },
    Conditional { cond: Box<Expr>, then: Box<Expr>, otherwise: Box<Expr>, ty: Type, pos: SourcePos },
    /// Integer-to-integer conversion. `explicit` is true for a cast written in the source.
    Convert { operand: Box<Expr>, ty: IntType, explicit: bool, pos: SourcePos },
    Assign { target: Box<Expr>, value: Box<Expr>, pos: SourcePos },
    PostIncDec { target: Box<Expr>, increment: bool, step: i32, pos: SourcePos },
    // call omitted from the spike
}

impl Expr {
    pub fn ty(&self) -> Type {
        match self {
            Expr::Const { ty, .. } | Expr::Binary { ty, .. } | Expr::Unary { ty, .. }
            | Expr::Convert { ty, .. } => Type::Int(ty.clone()),
            Expr::Var { var, .. } => var.ty.clone(),
            Expr::LogicalNot { .. } | Expr::Logical { .. } => Type::Int(I32),
            Expr::Conditional { ty, .. } => ty.clone(),
            Expr::Assign { target, .. } => target.ty(),
            Expr::PostIncDec { target, .. } => target.ty(),
        }
    }

    pub fn pos(&self) -> &SourcePos {
        match self {
            Expr::Const { pos, .. } | Expr::Var { pos, .. } | Expr::Binary { pos, .. }
            | Expr::Unary { pos, .. } | Expr::LogicalNot { pos, .. } | Expr::Logical { pos, .. }
            | Expr::Conditional { pos, .. } | Expr::Convert { pos, .. } | Expr::Assign { pos, .. }
            | Expr::PostIncDec { pos, .. } => pos,
        }
    }
}

// ---------- statements ----------

#[derive(Debug)]
pub enum Stmt {
    Block { statements: Vec<Stmt>, pos: SourcePos, end: SourcePos },
    Expr { expr: Expr, pos: SourcePos },
    Return { value: Option<Expr>, pos: SourcePos },
    If { cond: Expr, then: Box<Stmt>, otherwise: Option<Box<Stmt>>, pos: SourcePos },
    While { cond: Expr, body: Box<Stmt>, pos: SourcePos },
    DoWhile { body: Box<Stmt>, cond: Expr, pos: SourcePos },
    For { init: Option<Box<Stmt>>, cond: Option<Expr>, step: Vec<Expr>, body: Box<Stmt>, pos: SourcePos },
    Break { pos: SourcePos },
    Continue { pos: SourcePos },
}

// ---------- function and program ----------

#[derive(Debug)]
pub struct Function {
    pub name: String,
    pub label: String,
    pub return_type: Type,
    pub param_types: Vec<Type>,
    pub pos: SourcePos,
    pub params: Vec<Rc<Variable>>,
    pub locals: Vec<Rc<Variable>>,
    pub body: Option<Stmt>,
}

#[derive(Debug, Default)]
pub struct Program {
    pub globals: Vec<Rc<Variable>>,
    /// Initial scalar value for a global (none when it defaults to 0).
    pub initial_values: Vec<(Rc<Variable>, i64)>,
    pub functions: Vec<Function>,
}
