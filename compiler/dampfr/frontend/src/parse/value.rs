//! The value of an expression and its conversions, with dampf's rules about them: enum objects take
//! only their enumerators (ADR-6FKZFDJ3), plain `char` is text (ADR-6FM063YZ), and gcc's warning for
//! a constant that does not fit. Port of the last part of `AstBuilder`.

use super::{error, subset, unsupported, EnumDef, ParseError, Parser};
use crate::ast::*;
use crate::check::{common_int, decayed, fold, fold_binary, has_side_effects, promote_int, value_type};
use crate::source::SourcePos;

/// An expression, typed and with its conversions, and what its type does not say about it.
#[derive(Clone)]
pub(super) struct Value {
    pub e: Expr,
    pub note: Note,
}

#[derive(Clone, PartialEq)]
pub(super) enum Note {
    None,
    /// The value belongs to the enum of this display name although its type is another: one of its
    /// enumerators, a `?:` of two of its values, or a conversion that keeps them all.
    Enum(String),
    /// The 0 of a `nullptr`.
    Nullptr,
    /// A constant whose folding overflowed a signed type, as `2147483647 + 1` does (gcc's
    /// TREE_OVERFLOW): gcc gives no conversion warning for it, and neither does dampf.
    Overflowed,
    /// The constant of a `sizeof` that is another one on the PC: its number in
    /// `Parser::size_differs`.
    SizeOf(usize),
}

/// A `sizeof` that differs from the PC's: the program would compute another value than its PC build.
/// The only excuse is a division of two of them with the same quotient on both, the element count
/// `sizeof a / sizeof a[0]` (see [`Parser::binary_op`]).
pub(super) struct SizeDiffers { pos: SourcePos, message: String, pc: i64, excused: bool }

pub(super) const CHAR_RULE: &str = "plain char is text, and whether it is signed differs between PCs, so a char may only be \
    copied and compared with == or != against a char or a constant from 0 to 127";

impl From<Expr> for Value {
    fn from(e: Expr) -> Value { Value { e, note: Note::None } }
}

impl Value {
    pub fn constant(value: i64, ty: IntType, pos: &SourcePos) -> Value {
        Expr::Const { value, ty, pos: pos.clone() }.into()
    }

    pub fn ty(&self) -> Type { self.e.ty() }

    pub fn is_pointer(&self) -> bool { matches!(self.ty(), Type::Pointer { .. }) }

    /// The value, if this is a constant itself (not one that folds to it, as a `constexpr` object).
    fn literal(&self) -> Option<i64> {
        match self.e {
            Expr::Const { value, .. } | Expr::EnumConst { value, .. } => Some(value),
            _ => None,
        }
    }

    /// The display name of the enum whose enumerators or values this gives.
    pub fn enum_of(&self) -> Option<String> {
        match (&self.note, self.ty()) {
            (Note::Enum(display), _) => Some(display.clone()),
            (_, Type::Enum { display, .. }) => Some(display),
            _ => None,
        }
    }

    fn is_plain_char(&self) -> bool { matches!(self.ty(), Type::Int(t) if t.plain_char) }

    /// A constant from 0 to 127: the same value whether char is signed or not.
    fn is_ascii(&self) -> bool { fold(&self.e).is_some_and(|k| (0..=127).contains(&k)) }
}

/// A number: an integer or a value of an enum.
pub(super) fn is_number(t: &Type) -> bool { matches!(t, Type::Int(_) | Type::Enum { .. }) }

/// The type a value has in arithmetic; an error where it is no number.
pub(super) fn number(v: &Value, pos: &SourcePos) -> Result<IntType, ParseError> {
    match value_type(&v.ty()) {
        Type::Int(t) => Ok(t),
        Type::Void => Err(error(pos, "a void value is used")),
        t => Err(error(pos, format!("a number is needed here, not {}", t.name()))),
    }
}

/// A value that is tested for being zero must be a number or a pointer.
pub(super) fn scalar(v: &Value, pos: &SourcePos) -> Result<(), ParseError> {
    match v.ty() {
        Type::Int(_) | Type::Enum { .. } | Type::Pointer { .. } => Ok(()),
        t => Err(error(pos, format!("a number or a pointer is needed here, not {}", t.name()))),
    }
}

/// A plain char used as a number.
pub(super) fn char_as_number(v: &Value, pos: &SourcePos) -> Result<(), ParseError> {
    if !v.is_plain_char() {
        return Ok(());
    }
    let name = match &v.e { Expr::Var { var, .. } => var.name.as_str(), _ => "c" };
    Err(subset(pos, format!("{CHAR_RULE}: use uint8_t or int8_t for a number, or cast the char: (uint8_t){name}")))
}

/// A cast of a plain char to a wider type (or a pointer), which shows its signedness.
fn check_char_cast(v: &Value, t: &Type, pos: &SourcePos) -> Result<(), ParseError> {
    if !v.is_plain_char() || v.is_ascii() {
        return Ok(());
    }
    let t = t.name();
    Err(subset(pos, format!("a cast of a plain char to {t} depends on whether char is signed, which differs between PCs: \
        cast to uint8_t or int8_t first, as in ({t})(uint8_t)c")))
}

/// The error for `++` and `--` on an enum object: they would store a value that need not be an
/// enumerator.
pub(super) fn no_step(target: &Expr, op: &str, pos: &SourcePos) -> Result<(), ParseError> {
    let t @ Type::Enum { .. } = target.ty() else { return Ok(()) };
    Err(error(pos, format!("'{op}' cannot be used on an object of type {0}: it takes only its enumerators and values of {0} \
        (ADR-6FKZFDJ3)", t.name())))
}

/// A pointer to an enum object converts only to a pointer to the same enum or to void: a store
/// through a pointer to another type could put any value into the object.
fn check_enum_pointers(from: &Type, to: &Type, pos: &SourcePos) -> Result<(), ParseError> {
    fn has_enum(t: &Type) -> bool {
        match t {
            Type::Enum { .. } => true,
            Type::Pointer { target: t, .. } | Type::Array { element: t, .. } => has_enum(t),
            _ => false,
        }
    }
    let (Type::Pointer { target: a, .. }, Type::Pointer { target: b, .. }) = (from, to) else { return Ok(()) };
    if **a == Type::Void || **b == Type::Void || a == b || !has_enum(a) && !has_enum(b) {
        return Ok(());
    }
    Err(error(pos, format!("a pointer to {} cannot become a pointer to {}: enum objects take only their enumerators \
        (ADR-6FKZFDJ3)", a.name(), b.name())))
}

/// `operand` as a pointer of the type `ty`. The value of a constant travels along, so that MIR
/// lowering makes the pointer constant from it.
fn pointer_cast(operand: Expr, ty: Type, pos: &SourcePos) -> Value {
    Expr::Unsupported {
        name: "PointerCast", ty, pos: pos.clone(), side_effects: has_side_effects(&operand),
        const_value: fold(&operand), operands: vec![operand], label: None,
    }.into()
}

/// The number at `e`'s place as a value of the type `t`.
fn constant_of(value: i64, t: &Type, pos: SourcePos) -> Expr {
    match t {
        Type::Enum { display, signed_values } =>
            Expr::EnumConst { value, display: display.clone(), signed_values: *signed_values, pos },
        Type::Int(t) => Expr::Const { value: t.wrap(value), ty: t.clone(), pos },
        _ => unreachable!("a number has the type {}", t.name()),
    }
}

fn converted(e: Expr, t: &Type, explicit: bool, pos: &SourcePos) -> Expr {
    let (operand, pos) = (Box::new(e), pos.clone());
    match t {
        Type::Enum { display, signed_values } =>
            Expr::ToEnum { operand, display: display.clone(), signed_values: *signed_values, pos },
        Type::Int(t) => Expr::Convert { operand, ty: t.clone(), explicit, pos },
        _ => unreachable!("a number has the type {}", t.name()),
    }
}

impl Parser {
    fn enum_def(&self, display: &str) -> &EnumDef { &self.enums[display] }

    /// The integer type an object of this type is stored as, if it is a number.
    pub(super) fn storage(&self, t: &Type) -> Option<IntType> {
        match t {
            Type::Int(t) => Some(t.clone()),
            Type::Enum { display, .. } => Some(self.enum_def(display).storage()),
            _ => None,
        }
    }

    /// An expression used as a value: a variable is read, an array becomes a pointer to its first
    /// element.
    pub(super) fn rvalue(&mut self, v: Value) -> Value {
        self.mark_read(&v.e);
        match v.ty() {
            t @ Type::Array { .. } => {
                let pos = v.e.pos().clone();
                Expr::Decay { array: Box::new(v.e), ty: decayed(&t), pos }.into()
            }
            _ => v,
        }
    }

    /// What a value is, for a message about enums.
    fn describe(&self, v: &Value) -> String {
        match (v.enum_of(), fold(&v.e)) {
            (Some(d), _) => format!("a value of {}", shown(&d)),
            (None, Some(k)) => format!("the constant {k}"),
            (None, None) => format!("a value of type {}", v.ty().name()),
        }
    }

    /// Converts to the number type `t` as C does implicitly; constants are folded. A plain char may
    /// only be converted to another 8-bit type (the same byte on every PC): every wider conversion,
    /// and so every arithmetic, shift, bit operation, relational comparison, index and widening
    /// assignment on it, depends on whether char is signed. The exceptions that do not (`==` and
    /// `!=`, switch) go through [`Parser::widen`].
    pub(super) fn convert(&self, v: Value, t: &Type, pos: &SourcePos) -> Result<Value, ParseError> {
        if self.storage(t).is_some_and(|t| t.bits > 8) && !v.is_ascii() {
            char_as_number(&v, pos)?;
        }
        self.widen(v, t, pos)
    }

    /// [`Parser::convert`] without the plain char rule.
    pub(super) fn widen(&self, v: Value, t: &Type, pos: &SourcePos) -> Result<Value, ParseError> {
        number(&v, pos)?;
        if v.ty() == *t {
            return Ok(v);
        }
        if let Some(k) = v.literal() {
            let note = if v.note == Note::Overflowed { Note::Overflowed } else { Note::None };
            return Ok(Value { e: constant_of(k, t, v.e.pos().clone()), note });
        }
        let note = match (v.enum_of(), t) {
            (Some(d), Type::Int(t)) if self.enum_def(&d).fits(t) => Note::Enum(d),
            _ => Note::None,
        };
        Ok(Value { e: converted(v.e, t, false, pos), note })
    }

    /// Converts a value as an assignment does (also for arguments, return values and initializers).
    /// An enum object takes only the enumerators and values of its enum.
    pub(super) fn assign_convert(&mut self, v: Value, t: &Type, pos: &SourcePos) -> Result<Value, ParseError> {
        let v = self.rvalue(v);
        if v.note == Note::Nullptr && !matches!(t, Type::Pointer { .. }) {
            return Err(error(pos, format!("'nullptr' can only be converted to a pointer or to 'bool', not to {}", t.name())));
        }
        match t {
            Type::Int(_) | Type::Enum { .. } => {
                if v.is_pointer() {
                    return Err(error(pos, "a pointer cannot be assigned to an integer without a cast"));
                }
                if let Type::Enum { display, .. } = t && v.enum_of().as_ref() != Some(display) {
                    return Err(error(pos, format!("an object of type {0} takes only its enumerators and values of {0}, not {1} \
                        (dampf keeps enum objects in fewer bytes than the PC, ADR-6FKZFDJ3)", t.name(), self.describe(&v))));
                }
                self.convert(v, t, pos)
            }
            Type::Pointer { .. } => {
                if v.is_pointer() {
                    check_enum_pointers(&v.ty(), t, pos)?;
                    return Ok(if v.ty() == *t { v } else { pointer_cast(v.e, t.clone(), pos) });
                }
                if fold(&v.e) != Some(0) {
                    return Err(error(pos, "an integer cannot be assigned to a pointer (only the constant 0)"));
                }
                Ok(pointer_cast(v.e, t.clone(), pos))
            }
            // (dampf itself has no code for it, and stops without a message)
            Type::Struct { .. } if v.ty() == *t && !is_lvalue(&v.e) => Err(unsupported(pos, "the value of a struct assignment")),
            Type::Struct { .. } if v.ty() == *t => {
                if !self.complete(t) { self.incomplete_copies.push((t.clone(), pos.clone())); }
                Ok(v)
            }
            Type::Struct { .. } => Err(error(pos, "incompatible struct types")),
            _ => Err(error(pos, format!("cannot assign a value of type {} to {}", v.ty().name(), t.name()))),
        }
    }

    /// `(t)v`, where `v` is already a value.
    pub(super) fn cast_to(&self, v: Value, t: &Type, pos: &SourcePos) -> Result<Value, ParseError> {
        match t {
            Type::Void => return Ok(v), // (void)x: only evaluated, the value is not used
            Type::Pointer { .. } => {
                if v.is_pointer() {
                    check_enum_pointers(&v.ty(), t, pos)?;
                } else {
                    number(&v, pos)?;
                    check_char_cast(&v, t, pos)?;
                }
                return Ok(pointer_cast(v.e, t.clone(), pos));
            }
            Type::Int(_) | Type::Enum { .. } => {}
            _ => return Err(error(pos, format!("cannot cast to {}", t.name()))),
        }
        if v.is_pointer() {
            // the SNES address (bank << 16 | address); the PC gives another number, so only platform
            // code that talks to the hardware (DMA source addresses) relies on it
            let address = Expr::Unsupported {
                name: "PointerToInt", ty: Type::Int(U32), pos: pos.clone(), side_effects: has_side_effects(&v.e),
                const_value: None, operands: vec![v.e], label: None,
            };
            return Ok(if *t == Type::Int(U32) { address } else { converted(address, t, true, pos) }.into());
        }
        number(&v, pos)?;
        if self.storage(t).is_some_and(|t| t.bits > 8) {
            check_char_cast(&v, t, pos)?;
        }
        if let Type::Enum { display, .. } = t && v.enum_of().as_ref() != Some(display)
            && !fold(&v.e).is_some_and(|k| self.enum_def(display).has(k))
        {
            return Err(error(pos, format!("a cast to {} needs a value of that type or a constant that is one of its enumerators, \
                not {} (enum objects hold only their enumerators, ADR-6FKZFDJ3)", t.name(), self.describe(&v))));
        }
        match v.literal() {
            Some(k) => {
                let note = if v.note == Note::Overflowed { Note::Overflowed } else { Note::None };
                Ok(Value { e: constant_of(k, t, pos.clone()), note })
            }
            None => Ok(converted(v.e, t, true, pos).into()),
        }
    }

    /// gcc's conversion warning for a constant converted as by assignment (an initializer, an
    /// assignment, an argument, a return value) to an integer type that cannot hold it, at the start
    /// of the value (`pos`). gcc warns only if the value fits the type with neither signedness: 255
    /// into an int8_t and -1 into a uint8_t are silent, 256 and -129 are not. It is silent for a
    /// constant whose folding overflowed, in code that is never evaluated, and in system headers; a
    /// cast makes the conversion explicit and silent.
    pub(super) fn constant_fits(&mut self, v: &Value, target: &Type, pos: &SourcePos) {
        let (Some(to), Some(from)) = (self.storage(target), self.storage(&v.ty())) else { return };
        if v.ty() == *target || self.unevaluated > 0 || v.note == Note::Overflowed || self.in_system_header(pos) {
            return;
        }
        let Some(k) = fold(&v.e) else { return };
        if k >= -(1 << (to.bits - 1)) && k < 1 << to.bits {
            return;
        }
        let kind = match (to.signed, from.signed) {
            (true, _) => "overflow in conversion",
            (false, true) => "unsigned conversion",
            (false, false) => "conversion",
        };
        let msg = format!("{kind} from '{}' to '{}' changes value from '{k}' to '{}' [-Woverflow]",
            v.ty().name(), target.name(), to.wrap(k));
        self.warnings.push((pos.clone(), msg));
    }

    // ---------- operators ----------

    /// A binary operator on two values. A char against a char or a constant from 0 to 127 is equal on
    /// every PC or on none, so `==` and `!=` take it.
    pub(super) fn binary_op(&mut self, op: BinOp, left: Value, right: Value, pos: &SourcePos) -> Result<Value, ParseError> {
        let (left, right) = (self.rvalue(left), self.rvalue(right));
        if op == BinOp::Div {
            self.excuse_element_count(&left, &right);
        }
        if left.is_pointer() || right.is_pointer() {
            return self.pointer_op(op, left, right, pos);
        }
        let (lt, rt) = (number(&left, pos)?, number(&right, pos)?);
        let text = |a: &Value, b: &Value| a.is_plain_char() && (b.is_plain_char() || b.is_ascii());
        let (left, right, ty) = if matches!(op, BinOp::Eq | BinOp::Ne) && (text(&left, &right) || text(&right, &left)) {
            (self.widen(left, &Type::Int(I32), pos)?, self.widen(right, &Type::Int(I32), pos)?, I32)
        } else if op.is_shift() {
            let t = promote_int(&lt);
            (self.convert(left, &Type::Int(t.clone()), pos)?, self.convert(right, &Type::Int(promote_int(&rt)), pos)?, t)
        } else {
            let t = Type::Int(common_int(&lt, &rt));
            let ty = if op.is_cmp() { I32 } else { common_int(&lt, &rt) };
            (self.convert(left, &t, pos)?, self.convert(right, &t, pos)?, ty)
        };
        let overflowed = !op.is_cmp() && (left.note == Note::Overflowed || right.note == Note::Overflowed
            || overflows(op, left.literal(), right.literal(), &ty));
        let e = Expr::Binary { op, left: Box::new(left.e), right: Box::new(right.e), ty: ty.clone(), pos: pos.clone() };
        let Some(k) = fold(&e) else { return Ok(e.into()) };
        let note = if overflowed { Note::Overflowed } else { Note::None };
        Ok(Value { note, ..Value::constant(k, ty, pos) })
    }

    /// Pointer arithmetic and pointer comparisons.
    fn pointer_op(&self, op: BinOp, left: Value, right: Value, pos: &SourcePos) -> Result<Value, ParseError> {
        let (lp, rp) = (left.is_pointer(), right.is_pointer());
        if op == BinOp::Add && lp != rp || op == BinOp::Sub && lp && !rp {
            let (pointer, offset) = if lp { (left, right) } else { (right, left) };
            let t = Type::Int(promote_int(&number(&offset, pos)?));
            let offset = self.convert(offset, &t, pos)?;
            self.check_element(&pointer.ty(), pos)?;
            let ty = pointer.ty();
            return Ok(Expr::PointerAdd {
                pointer: Box::new(pointer.e), offset: Box::new(offset.e), subtract: op == BinOp::Sub, ty, pos: pos.clone(),
            }.into());
        }
        if op == BinOp::Sub && lp && rp {
            self.check_element(&left.ty(), pos)?;
            return Ok(Expr::Unsupported {
                name: "PointerDiff", ty: Type::Int(I32), pos: pos.clone(), const_value: None, label: None,
                side_effects: has_side_effects(&left.e) || has_side_effects(&right.e), operands: vec![left.e, right.e],
            }.into());
        }
        if !op.is_cmp() {
            return Err(error(pos, format!("operator '{}' does not work on pointers", op.symbol())));
        }
        // a pointer compared with a pointer, or with the null pointer constant 0
        let null = |v: Value, ty: Type| match fold(&v.e) {
            Some(0) => Ok(Expr::Unsupported {
                name: "PointerCast", ty, pos: pos.clone(), side_effects: false, const_value: Some(0),
                operands: Vec::new(), label: None,
            }),
            _ => Err(error(pos, "a pointer can only be compared with a pointer or 0")),
        };
        let (lt, rt) = (left.ty(), right.ty());
        let left = if lp { left.e } else { null(left, rt)? };
        let right = if rp { right.e } else { null(right, lt)? };
        Ok(Expr::Binary { op, left: Box::new(left), right: Box::new(right), ty: I32, pos: pos.clone() }.into())
    }

    /// Pointer arithmetic needs the size of what the pointer points to.
    pub(super) fn check_element(&self, pointer: &Type, pos: &SourcePos) -> Result<(), ParseError> {
        match pointer {
            Type::Pointer { target, .. } if !self.complete(target) =>
                Err(error(pos, "arithmetic on a pointer to an incomplete type")),
            _ => Ok(()),
        }
    }

    /// `&&` and `||`.
    pub(super) fn logical(&mut self, and: bool, left: Value, right: Value, pos: &SourcePos) -> Result<Value, ParseError> {
        let (left, right) = (self.rvalue(left), self.rvalue(right));
        scalar(&left, pos)?;
        scalar(&right, pos)?;
        let e = Expr::Logical { and, left: Box::new(left.e), right: Box::new(right.e), pos: pos.clone() };
        Ok(fold(&e).map_or(e.into(), |k| Value::constant(k, I32, pos)))
    }

    /// `-v`, `~v` and `+v` (`op` is `None`).
    pub(super) fn arithmetic(&self, op: Option<UnOp>, v: Value, start: &SourcePos) -> Result<Value, ParseError> {
        let t = promote_int(&number(&v, start)?);
        let v = self.convert(v, &Type::Int(t.clone()), start)?;
        let Some(op) = op else { return Ok(v) };
        let Some(k) = v.literal() else {
            return Ok(Expr::Unary { op, operand: Box::new(v.e), ty: t, pos: start.clone() }.into());
        };
        let k = match op { UnOp::Neg => -k, UnOp::Not => !k };
        // -INT_MIN
        let overflowed = v.note == Note::Overflowed || t.signed && t.wrap(k) != k;
        let note = if overflowed { Note::Overflowed } else { Note::None };
        Ok(Value { note, ..Value::constant(t.wrap(k), t, start) })
    }

    /// `target = target ± 1` (for a pointer: one element).
    pub(super) fn incremented(&mut self, target: Value, increment: bool, pos: &SourcePos) -> Result<Value, ParseError> {
        let op = if increment { BinOp::Add } else { BinOp::Sub };
        let sum = self.binary_op(op, target.clone(), Value::constant(1, I32, pos), pos)?;
        self.mark_written(&target.e);
        let value = self.assign_convert(sum, &target.ty(), pos)?;
        Ok(Expr::Assign { target: Box::new(target.e), value: Box::new(value.e), pos: pos.clone() }.into())
    }

    /// An expression whose value is not used: `x++` becomes `++x`, which is simpler to compile.
    pub(super) fn discarded(&mut self, v: Value) -> Result<Expr, ParseError> {
        match v.e {
            Expr::PostIncDec { target, increment, pos, .. } if !has_side_effects(&target) =>
                Ok(self.incremented((*target).into(), increment, &pos)?.e),
            e => Ok(e),
        }
    }

    // ---------- sizeof ----------

    /// sizeof a type: dampf's size; noted if gcc on x86-64 gives another.
    pub(super) fn sizeof(&mut self, t: &Type, pos: &SourcePos) -> Value {
        let (size, pc) = (self.size_of(t) as i64, self.pc_size(t));
        let v = Value::constant(size, U32, pos);
        if pc == size {
            return v;
        }
        let message = format!("sizeof {} is {size} in dampf but {pc} on the PC (dampf's pointers are 4 bytes, 8 on x86-64, its \
            enum objects 1 or 2 bytes for most enums, 4 on x86-64, and dampf does not pad struct fields): the program would \
            compute other values than its PC build. Only the element count sizeof a / sizeof a[0] is allowed for such types",
            t.name());
        self.size_differs.push(SizeDiffers { pos: pos.clone(), message, pc, excused: false });
        Value { note: Note::SizeOf(self.size_differs.len() - 1), ..v }
    }

    /// `sizeof a / sizeof a[0]`: fine if the quotient is the same as on the PC.
    fn excuse_element_count(&mut self, left: &Value, right: &Value) {
        let (Some(a), Some(b)) = (left.literal(), right.literal()) else { return };
        let on_pc = |v: &Value, k: i64| match v.note { Note::SizeOf(i) => self.size_differs[i].pc, _ => k };
        let (pa, pb) = (on_pc(left, a), on_pc(right, b));
        if b != 0 && pb != 0 && a % b == 0 && pa % pb == 0 && a / b == pa / pb {
            for v in [left, right] {
                if let Note::SizeOf(i) = v.note { self.size_differs[i].excused = true; }
            }
        }
    }

    /// The errors of the file's `sizeof`s that are not excused.
    pub(super) fn size_errors(&mut self) -> impl Iterator<Item = ParseError> {
        std::mem::take(&mut self.size_differs).into_iter().filter(|d| !d.excused).map(|d| error(&d.pos, d.message))
    }

    /// The size gcc gives the type on x86-64: pointers are 8 bytes there, struct fields are aligned
    /// to their own alignment and the struct to its largest, and an enum has 4 bytes unless its
    /// definition names the type.
    fn pc_size(&self, t: &Type) -> i64 {
        match t {
            Type::Pointer { .. } => 8,
            Type::Enum { display, .. } if !self.enum_def(display).fixed => 4,
            Type::Array { element, length } => self.pc_size(element) * (*length).max(0) as i64,
            Type::Struct { name } => {
                let fields = self.struct_defs.get(name).map_or(&[][..], |f| f);
                let up = |n: i64, to: i64| (n + to - 1) / to * to;
                let end = fields.iter().fold(0, |at, (_, t)| up(at, self.pc_align(t)) + self.pc_size(t));
                up(end, self.pc_align(t))
            }
            _ => self.size_of(t) as i64,
        }
    }

    fn pc_align(&self, t: &Type) -> i64 {
        match t {
            Type::Array { element, .. } => self.pc_align(element),
            Type::Struct { name } =>
                self.struct_defs.get(name).into_iter().flatten().map(|(_, t)| self.pc_align(t)).max().unwrap_or(1),
            _ => self.pc_size(t).max(1),
        }
    }

    // ---------- what is never read ----------

    pub(super) fn mark_read(&mut self, e: &Expr) {
        if let Expr::Var { var, .. } = e { self.read.insert(var.label.clone()); }
    }

    /// The target of an assignment, if it is a variable. A field, an element and what a pointer points
    /// to are not modelled; their base counts as read.
    pub(super) fn mark_written(&mut self, e: &Expr) {
        if let Expr::Var { var, .. } = e { self.written.insert(var.label.clone()); }
    }

    /// Reports the first parameter or local variable of a function that is never read.
    pub(super) fn report_unused(&mut self) -> Result<(), ParseError> {
        let (read, written) = (std::mem::take(&mut self.read), std::mem::take(&mut self.written));
        let unused = std::mem::take(&mut self.possibly_unused).into_iter().find(|v| !read.contains(&v.label));
        let Some(v) = unused.filter(|_| self.system_headers.is_some()) else { return Ok(()) };
        let kind = if v.kind == Kind::Param { "parameter" } else { "variable" };
        let what = if written.contains(&v.label) {
            format!("{kind} '{}' is assigned but never read", v.name)
        } else {
            format!("unused {kind} '{}'", v.name)
        };
        Err(error(&v.pos, format!("{what}: mark it [[maybe_unused]] to silence")))
    }

    /// An error where the target of an assignment, `++` or `--` is none.
    pub(super) fn check_assignable(&self, target: &Value, start: &SourcePos) -> Result<(), ParseError> {
        if !is_lvalue(&target.e) {
            return Err(error(start, "the left side of an assignment must be a variable or an element"));
        }
        if let Type::Array { .. } = target.ty() {
            return Err(error(start, "arrays cannot be assigned"));
        }
        Ok(())
    }

    /// `target op= right`; `start` is where the target starts. The target is evaluated twice.
    pub(super) fn compound(
        &mut self, op: BinOp, target: Value, right: Value, start: &SourcePos, pos: &SourcePos,
    ) -> Result<Value, ParseError> {
        if has_side_effects(&target.e) {
            return Err(unsupported(start, "compound assignment to an lvalue with side effects"));
        }
        self.mark_written(&target.e);
        let value = self.binary_op(op, target.clone(), right, pos)?;
        let value = self.assign_convert(value, &target.ty(), pos)?;
        Ok(Expr::Assign { target: Box::new(target.e), value: Box::new(value.e), pos: pos.clone() }.into())
    }
}

pub(super) fn is_lvalue(e: &Expr) -> bool {
    matches!(e, Expr::Var { .. } | Expr::Index { .. } | Expr::Member { .. } | Expr::Deref { .. })
}

/// Whether a binary operator on two constants of a signed type gives a value the type cannot hold
/// (`2147483647 + 1`, `INT_MIN / -1`); gcc warns about such an expression (dampf not yet) and gives
/// no conversion warning for its value.
fn overflows(op: BinOp, left: Option<i64>, right: Option<i64>, ty: &IntType) -> bool {
    let (Some(l), Some(r), true) = (left, right, ty.signed) else { return false };
    let wide = IntType::new(64, true);
    match op {
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => fold_binary(op, l, r, &wide).is_some_and(|k| ty.wrap(k) != k),
        BinOp::Mod => r == -1 && l == -(1 << (ty.bits - 1)), // gcc: INT_MIN % -1 overflows
        _ => false,
    }
}
