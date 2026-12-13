//! Typed AST — the Rust mirror of `dampf.ast.*`. Covers the spike subset only:
//! integer types, binary/unary/comparison/logical/cast/assign/postinc expressions,
//! block/expr/if/while/for/return/break/continue/do-while/switch statements, variables
//! with static storage, functions, programs. No pointers/arrays/structs/enums yet.

use crate::source::SourcePos;
use std::collections::HashMap;
use std::rc::Rc;

// ---------- types ----------

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Void,
    Int(IntType),
    /// Array; length -1 while unknown (e.g. `extern uint8_t x[];`).
    Array { element: Box<Type>, length: i32 },
    /// Pointer; `volatile_target` marks `volatile T *`.
    Pointer { target: Box<Type>, volatile_target: bool },
    /// Struct. Only the identifying name is stored — fields live in the parser's symbol
    /// table (two structs with the same name are the same type). The dump renders this as
    /// `struct <name>`, matching Java's `Type.Struct.toString`.
    Struct { name: String },
    /// Enum. `display` is the name the dump prints: `enum Tag` for a tagged enum, or just
    /// the typedef alias for an anonymous `typedef enum { … } Alias;` — matches
    /// `EnumDef.toString` in the Java sources. `signed_values` is true when any enumerator
    /// is negative, which makes the enum's int type `int32_t` instead of `uint32_t` (matches
    /// `EnumDef.valueType()`).
    Enum { display: String, signed_values: bool },
}

impl Type {
    /// Human-readable type name, matching `Type.toString()` on the Java side.
    pub fn name(&self) -> String {
        match self {
            Type::Void => "void".to_string(),
            Type::Int(it) => it.name(),
            Type::Array { element, length } => {
                if *length < 0 { format!("{}[]", element.name()) }
                else { format!("{}[{}]", element.name(), length) }
            }
            Type::Pointer { target, volatile_target } => {
                let v = if *volatile_target { "volatile " } else { "" };
                format!("{}{} *", v, target.name())
            }
            Type::Struct { name } => format!("struct {}", shown(name)),
            Type::Enum { display, .. } => shown(display).to_string(),
        }
    }
}

/// Stands in the name of a struct or enum type before the number that tells it from another one of
/// the same name in the program (two files may each have their `struct state`).
pub const TWIN: char = '#';

/// The name of a struct or enum type as the source has it.
pub fn shown(name: &str) -> &str {
    name.split(TWIN).next().unwrap_or(name)
}

impl IntType {
    /// Byte size of the integer type (matches `IntType.size()` = bits / 8 on the Java side).
    pub fn byte_size(&self) -> i64 { (self.bits as i64) / 8 }

    /// `value` as an object of this type holds it: cut to the type's bits, then read with its
    /// sign. `-100` in a uint16_t is 65436.
    pub fn wrap(&self, value: i64) -> i64 {
        let unused = 64 - self.bits as u32;
        if self.signed { value << unused >> unused } else { ((value as u64) << unused >> unused) as i64 }
    }
}

/// Integer type: `bits` is 8/16/32, `signed` as in C's signed/unsigned. `plain_char` marks
/// a `char` that is neither explicitly signed nor unsigned — relevant for the subset rule
/// in AstBuilder's docs, but semantically equivalent to i8 for gcc on x86-64: the two are equal.
#[derive(Clone, Debug)]
pub struct IntType {
    pub bits: u8,
    pub signed: bool,
    pub plain_char: bool,
}

impl PartialEq for IntType {
    fn eq(&self, other: &Self) -> bool { self.bits == other.bits && self.signed == other.signed }
}

impl Eq for IntType {}

impl std::hash::Hash for IntType {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) { (self.bits, self.signed).hash(state) }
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
pub const CHAR: IntType = IntType { bits: 8, signed: true, plain_char: true };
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
    /// Folded value of a `constexpr` scalar integer object; `None` otherwise.
    pub const_value: Option<i64>,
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
    /// An integer constant whose static type is an enum (its enumerator's owning enum).
    /// Dumped as `Const <value> : <enum display>`.
    EnumConst { value: i64, display: String, signed_values: bool, pos: SourcePos },
    Var { var: Rc<Variable>, pos: SourcePos },
    Binary { op: BinOp, left: Box<Expr>, right: Box<Expr>, ty: IntType, pos: SourcePos },
    Unary { op: UnOp, operand: Box<Expr>, ty: IntType, pos: SourcePos },
    LogicalNot { operand: Box<Expr>, pos: SourcePos },
    Logical { and: bool, left: Box<Expr>, right: Box<Expr>, pos: SourcePos },
    Conditional { cond: Box<Expr>, then: Box<Expr>, otherwise: Box<Expr>, ty: Type, pos: SourcePos },
    /// Integer-to-integer conversion. `explicit` is true for a cast written in the source.
    Convert { operand: Box<Expr>, ty: IntType, explicit: bool, pos: SourcePos },
    /// Conversion to an enum type. Dumped as `Convert to <enum display>`; separate from
    /// `Convert` because our Convert only carries an integer type.
    ToEnum { operand: Box<Expr>, display: String, signed_values: bool, pos: SourcePos },
    Assign { target: Box<Expr>, value: Box<Expr>, pos: SourcePos },
    PostIncDec { target: Box<Expr>, increment: bool, step: i32, pos: SourcePos },
    /// A function call: `callee(args...)`. For a direct call the callee is a FunctionRef
    /// standing in for the function; for `_Generic(...)(x)` the callee is whatever expression
    /// `_Generic` resolves to. The dump still renders this as a one-line
    /// `UNSUPPORTED Expr: Call` with no descent, matching `AstDump.java`'s default case.
    /// For a direct call to a named function `label` is `Some("_f_<name>")` and `param_types`
    /// lists the function's parameter types in order (the checker uses these to insert implicit
    /// Convert nodes on the arguments); indirect calls have `None` / `None`.
    Call {
        callee: Box<Expr>, args: Vec<Expr>,
        label: Option<String>, param_types: Option<Vec<Type>>,
        ty: Type, pos: SourcePos,
    },
    /// `base[index]`. `base` is an array or a pointer; `ty` is the element type. Dumps as
    /// one-line `UNSUPPORTED Expr: Index` to match `AstDump.java`'s default case.
    Index { base: Box<Expr>, index: Box<Expr>, ty: Type, pos: SourcePos },
    /// `base.field` or `p->field` (the parser inserts a `Deref` for the arrow form). `ty` is
    /// the field's type. Dumps as one-line `UNSUPPORTED Expr: Member`.
    Member { base: Box<Expr>, field: String, ty: Type, pos: SourcePos },
    /// `*pointer`. `ty` is the pointee type. Dumps as one-line `UNSUPPORTED Expr: Deref`.
    Deref { pointer: Box<Expr>, ty: Type, pos: SourcePos },
    /// `&lvalue`. `ty` is a pointer to the lvalue's type. Dumps as one-line
    /// `UNSUPPORTED Expr: AddressOf`.
    AddressOf { lvalue: Box<Expr>, ty: Type, pos: SourcePos },
    /// Array-to-pointer decay: an array used as a value becomes a pointer to its first
    /// element. `ty` is that pointer type. Dumps as one-line `UNSUPPORTED Expr: Decay`.
    Decay { array: Box<Expr>, ty: Type, pos: SourcePos },
    /// `pointer + offset` or `pointer - offset` (`subtract` true for the latter). `ty` is the
    /// pointer's type. Dumps as one-line `UNSUPPORTED Expr: PointerAdd`.
    PointerAdd { pointer: Box<Expr>, offset: Box<Expr>, subtract: bool, ty: Type, pos: SourcePos },
    /// Catch-all for expressions AstDump.java's `default` case renders as a one-line
    /// `UNSUPPORTED Expr: <name>`: PointerDiff, PointerCast, PointerToInt, BranchHint,
    /// FunctionName. Keeps the type for surrounding Convert nodes.
    ///
    /// `operands` preserves the children so MIR lowering can produce the matching
    /// instruction (Java's Lower never needs this because its AST keeps the children
    /// directly). The dump never descends into Unsupported, so preserving the operands
    /// does not change AstDump output.
    ///
    /// `const_value` carries the operand's folded integer when it is a const (e.g.
    /// `(T*)0`, `(T*)nullptr`), kept as a fast path for null-pointer-style casts.
    /// `side_effects` propagates whether any operand has a side effect — the
    /// compound-assign expansion needs that to pick between the simple `lhs = lhs op rhs`
    /// form and the hidden-temp Block.
    Unsupported {
        name: &'static str,
        ty: Type,
        pos: SourcePos,
        side_effects: bool,
        const_value: Option<i64>,
        operands: Vec<Expr>,
        /// Optional symbol-name hint used by MIR lowering. For `FunctionName` carries the
        /// function's `_f_<name>` label so `_Generic(...)(args)` resolves to a direct call.
        label: Option<String>,
    },
    /// A compound assignment (`arr[i] |= x`, `member += y`) whose lvalue is not a plain
    /// variable. AstBuilder expands this to a two-statement Block with a hidden address
    /// temporary; the parser emits this marker, and the statement wrapper performs the
    /// expansion so the dump lines up with Java.
    LvalueCompoundAssign {
        target: Box<Expr>,
        op: BinOp,
        rhs: Box<Expr>,
        pos: SourcePos,
    },
}

impl Expr {
    pub fn ty(&self) -> Type {
        match self {
            Expr::Const { ty, .. } | Expr::Binary { ty, .. } | Expr::Unary { ty, .. }
            | Expr::Convert { ty, .. } => Type::Int(ty.clone()),
            Expr::ToEnum { display, signed_values, .. } =>
                Type::Enum { display: display.clone(), signed_values: *signed_values },
            Expr::EnumConst { display, signed_values, .. } =>
                Type::Enum { display: display.clone(), signed_values: *signed_values },
            Expr::Var { var, .. } => var.ty.clone(),
            Expr::LogicalNot { .. } | Expr::Logical { .. } => Type::Int(I32),
            Expr::Conditional { ty, .. } => ty.clone(),
            Expr::Assign { target, .. } => target.ty(),
            Expr::PostIncDec { target, .. } => target.ty(),
            Expr::Call { ty, .. } => ty.clone(),
            Expr::Index { ty, .. } | Expr::Member { ty, .. } | Expr::Deref { ty, .. }
            | Expr::AddressOf { ty, .. } | Expr::Decay { ty, .. }
            | Expr::PointerAdd { ty, .. } => ty.clone(),
            Expr::Unsupported { ty, .. } => ty.clone(),
            Expr::LvalueCompoundAssign { target, .. } => target.ty(),
        }
    }

    pub fn pos(&self) -> &SourcePos {
        match self {
            Expr::Const { pos, .. } | Expr::EnumConst { pos, .. } | Expr::Var { pos, .. }
            | Expr::Binary { pos, .. }
            | Expr::Unary { pos, .. } | Expr::LogicalNot { pos, .. } | Expr::Logical { pos, .. }
            | Expr::Conditional { pos, .. } | Expr::Convert { pos, .. }
            | Expr::ToEnum { pos, .. } | Expr::Assign { pos, .. }
            | Expr::PostIncDec { pos, .. } | Expr::Call { pos, .. }
            | Expr::Index { pos, .. } | Expr::Member { pos, .. } | Expr::Deref { pos, .. }
            | Expr::AddressOf { pos, .. } | Expr::Decay { pos, .. }
            | Expr::PointerAdd { pos, .. }
            | Expr::Unsupported { pos, .. }
            | Expr::LvalueCompoundAssign { pos, .. } => pos,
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
    /// `switch (value) { body }`. `body` is a flat list of statements with `Case` labels in
    /// it. The dump renders this as one-line `UNSUPPORTED Stmt: Switch` with no descent,
    /// matching `AstDump.java`'s default case.
    Switch { value: Expr, body: Vec<Stmt>, pos: SourcePos },
    /// A case label inside a switch body; `value` is `None` for `default`. Dumps as one-line
    /// `UNSUPPORTED Stmt: Case` (or `Default`).
    Case { value: Option<i64>, pos: SourcePos },
    /// `DAMPF_RANGE(v, lo, hi)`: a dampf intrinsic marking `v`'s bounds for the optimiser.
    /// Carries the variable reference and the literal range so MIR lowering can emit the
    /// cmp + unreachable hint Java emits. Dumped as one-line `UNSUPPORTED Stmt: Range`.
    Range { var: Option<Rc<Variable>>, lo: i64, hi: i64, pos: SourcePos },
    /// C23 `unreachable()`: a promise this point is never reached. Dumps as one-line
    /// `UNSUPPORTED Stmt: Unreachable`.
    Unreachable { pos: SourcePos },
    /// C23 `[[fallthrough]];` inside a switch body. Dumps as one-line
    /// `UNSUPPORTED Stmt: Fallthrough`.
    Fallthrough { pos: SourcePos },
}

// ---------- function and program ----------

/// Which hardware interrupt a function handles (DAMPF_INTERRUPT(irq)/(nmi) from `<dampf.h>`).
/// Mirror of `dampf.ast.Interrupt`. A handler is the root of its own context
/// (ADR-6FM9TXV4): every function it reaches gets a copy per context that reaches it
/// (ADR-6FQ4NSHE).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Interrupt {
    /// The NMI, start of the vertical blank.
    NMI,
    /// The timer IRQ.
    IRQ,
}

impl Interrupt {
    /// The suffix in a copy's human name (`clamp@irq`) and the tail of a copy's label
    /// (`__irq_clamp`). Matches Java's `Interrupt.key`.
    pub fn key(self) -> &'static str {
        match self { Interrupt::NMI => "nmi", Interrupt::IRQ => "irq" }
    }
    /// As the messages name it: `NMI`, `IRQ`.
    pub fn name(self) -> &'static str {
        match self { Interrupt::NMI => "NMI", Interrupt::IRQ => "IRQ" }
    }
    /// Parse the attribute argument of `[[dampf::interrupt(kind)]]`.
    pub fn of(s: &str) -> Option<Self> {
        match s {
            "nmi" => Some(Interrupt::NMI),
            "irq" => Some(Interrupt::IRQ),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub struct Function {
    pub name: String,
    pub label: String,
    pub return_type: Type,
    pub param_types: Vec<Type>,
    /// Where the function was first declared.
    pub pos: SourcePos,
    /// Where its definition is; `pos` without one.
    pub definition_pos: SourcePos,
    pub params: Vec<Rc<Variable>>,
    pub locals: Vec<Rc<Variable>>,
    pub body: Option<Stmt>,
    /// The hardware interrupt this function handles, or `None` for an ordinary function.
    /// Set by the parser when it sees `[[dampf::interrupt(kind)]]` in front of the
    /// definition; mirror of `dampf.ast.Function.interrupt`.
    pub interrupt: Option<Interrupt>,
    /// The file of `[[dampf::asm("file.s")]]` (DAMPF_ASM) after the definition's parameter list,
    /// as written: the function's code is in there, and the body only says what it computes.
    pub asm_file: Option<String>,
    /// The most master cycles the function may take, calls included (`[[dampf::budget(n)]]`,
    /// DAMPF_BUDGET).
    pub budget: Option<i64>,
    /// What an IRQ handler declares with SDEVKIT_IRQ_HDMA; nothing for every other function.
    pub irq_hdma: LineHdma,
}

/// The HDMA on one line of the picture: its channels, a bit for each, and the bytes they write
/// there together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineHdma {
    pub channels: u8,
    pub bytes: u8,
}

#[derive(Debug, Default)]
pub struct Program {
    pub globals: Vec<Rc<Variable>>,
    /// Initial contents of a global, mirroring `dampf.ast.Init`: a list of scalar items at
    /// byte offsets; bytes not covered by any item are zero. A global without an entry here
    /// defaults to zero-filled.
    pub initial_values: Vec<(Rc<Variable>, Init)>,
    pub functions: Vec<Function>,
    /// Byte size of every struct the parser saw, keyed by its (anonymous or tagged) name.
    /// Needed by consumers that lower `Type::Struct` to a concrete layout (MIR globals, slot
    /// sizes, member offsets). Mirrors Java `Type.StructDef.size()`.
    pub struct_sizes: HashMap<String, i32>,
    /// Field layout of every struct the parser saw: `(field name, field type, byte offset)`
    /// in declaration order. Needed by MIR's member lowering. Mirrors Java `Type.StructDef`.
    pub struct_fields: HashMap<String, Vec<(String, Type, i32)>>,
    /// Byte size of every enum the parser saw, keyed by display name (`enum Tag` or the
    /// typedef alias). Mirrors Java `EnumDef.valueType().size()`. Not every enum has an
    /// entry; look up with `.get(..).copied().unwrap_or(4)`.
    pub enum_sizes: HashMap<String, i32>,
    /// `true` if the source has a `[[dampf::interrupt]]` function.
    pub has_interrupt_handler: bool,
}

// ---------- initialisers ----------

/// The initial contents of a global object as a list of scalar items at byte offsets. A
/// direct mirror of `dampf.ast.Init`. Bytes not covered by any item are zero.
#[derive(Clone, Debug, Default)]
pub struct Init {
    pub items: Vec<InitItem>,
}

/// One scalar of static data: either a number (`address == None`) or the address of an object
/// plus a byte offset (a pointer constant: `&x`, an array name, a string literal). Mirrors
/// `dampf.ast.Init.Item`.
#[derive(Clone, Debug)]
pub struct InitItem {
    pub offset: i32,
    pub size: i32,
    pub value: i64,
    pub address: Option<Rc<Variable>>,
    pub address_offset: i64,
}

impl InitItem {
    pub fn number(offset: i32, size: i32, value: i64) -> Self {
        Self { offset, size, value, address: None, address_offset: 0 }
    }

    pub fn address(offset: i32, target: Rc<Variable>, target_offset: i64) -> Self {
        Self { offset, size: 4, value: 0, address: Some(target), address_offset: target_offset }
    }
}
