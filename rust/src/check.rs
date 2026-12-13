//! The check of a whole program, and what the typed AST says about a value: its type in arithmetic
//! and its constant value. Model: gcc on x86-64, where `int` is 32 bits, so anything narrower
//! promotes to `int` (i32). Everything that concerns one expression or declaration is checked where
//! the parser builds it (`crate::parse`).

use crate::ast::*;
use crate::calls;
use crate::source::SourcePos;

#[derive(Debug)]
pub struct CheckError {
    pub pos: SourcePos,
    pub msg: String,
}

/// What can only be said of the whole program: no function may call itself, also not through others.
pub fn check(prog: &mut Program) -> Result<(), CheckError> {
    calls::check_no_recursion(prog).map_err(|(pos, msg)| CheckError { pos, msg })
}

// ---------- helpers ----------

/// The type of a value read from an object of type `t`: an array becomes a pointer to its first
/// element, an enum the integer it counts as in arithmetic.
pub(crate) fn value_type(t: &Type) -> Type {
    match t {
        Type::Enum { signed_values, .. } => Type::Int(if *signed_values { I32 } else { U32 }),
        _ => decayed(t),
    }
}

/// `t`, or for an array the pointer to its first element.
pub(crate) fn decayed(t: &Type) -> Type {
    match t {
        Type::Array { element, .. } => Type::Pointer { target: element.clone(), volatile_target: false },
        _ => t.clone(),
    }
}

/// True when evaluating `e` changes something, so that it must not be evaluated twice. Matches
/// AstBuilder's `hasSideEffects`.
pub(crate) fn has_side_effects(e: &Expr) -> bool {
    match e {
        Expr::Assign { .. } | Expr::PostIncDec { .. } | Expr::Call { .. } => true,
        Expr::Const { .. } | Expr::EnumConst { .. } | Expr::Var { .. } => false,
        Expr::Unsupported { operands, .. } => operands.iter().any(has_side_effects),
        Expr::Binary { left, right, .. } | Expr::Logical { left, right, .. } =>
            has_side_effects(left) || has_side_effects(right),
        Expr::Index { base, index, .. } => has_side_effects(base) || has_side_effects(index),
        Expr::PointerAdd { pointer, offset, .. } => has_side_effects(pointer) || has_side_effects(offset),
        Expr::Member { base: e, .. } | Expr::Deref { pointer: e, .. } | Expr::AddressOf { lvalue: e, .. }
        | Expr::Decay { array: e, .. } | Expr::Unary { operand: e, .. } | Expr::LogicalNot { operand: e, .. }
        | Expr::Convert { operand: e, .. } | Expr::ToEnum { operand: e, .. } => has_side_effects(e),
        Expr::Conditional { cond, then, otherwise, .. } =>
            has_side_effects(cond) || has_side_effects(then) || has_side_effects(otherwise),
    }
}

/// Integer promotion applied to a type (not an expression): types narrower than `int`
/// become `int`. Matches `Type.promote` in the Java sources.
pub(crate) fn promote_int(t: &IntType) -> IntType {
    if t.bits >= 32 { t.clone() } else { I32 }
}

/// Dampf's common arithmetic type (`Type.common`): since no integer is wider than 32 bits in
/// the subset, the common type is always I32 or U32. Matches the Java code:
/// `!promote(a).signed() || !promote(b).signed() ? U32 : I32`.
pub(crate) fn common_int(a: &IntType, b: &IntType) -> IntType {
    let pa = promote_int(a);
    let pb = promote_int(b);
    if !pa.signed || !pb.signed { U32 } else { I32 }
}

/// The value of a checked constant expression, or None if it is not constant. Computes in the
/// types of C, like Java's `AstBuilder.fold`.
pub(crate) fn fold(e: &Expr) -> Option<i64> {
    match e {
        Expr::Const { value, .. } | Expr::EnumConst { value, .. } => Some(*value),
        Expr::Var { var, .. } => var.const_value,
        Expr::Convert { operand, ty, .. } => Some(ty.wrap(fold(operand)?)),
        Expr::ToEnum { operand, .. } => fold(operand),
        Expr::Unary { op, operand, ty, .. } => {
            let v = fold(operand)?;
            Some(ty.wrap(match op { UnOp::Neg => -v, UnOp::Not => !v }))
        }
        // a comparison of pointers is none
        Expr::Binary { op, left, right, ty, .. } if matches!(left.ty(), Type::Int(_)) =>
            fold_binary(*op, fold(left)?, fold(right)?, ty),
        Expr::LogicalNot { operand, .. } => Some((fold(operand)? == 0) as i64),
        Expr::Logical { and, left, right, .. } => match fold(left)? != 0 {
            l if l != *and => Some(l as i64), // 0 && x, 1 || x
            _ => Some((fold(right)? != 0) as i64),
        },
        Expr::Conditional { cond, then, otherwise, .. } =>
            fold(if fold(cond)? != 0 { then } else { otherwise }),
        _ => None,
    }
}

/// A binary operator on two values that are wrapped to their types, so that 64-bit arithmetic
/// gives C's result before the final wrap. None for what C leaves undefined: a division by zero
/// and a shift by a negative number or by 32 and more.
pub(crate) fn fold_binary(op: BinOp, a: i64, b: i64, ty: &IntType) -> Option<i64> {
    use BinOp::*;
    Some(match op {
        Add => ty.wrap(a + b),
        Sub => ty.wrap(a - b),
        Mul => ty.wrap(a.wrapping_mul(b)),
        Div => ty.wrap(a.checked_div(b)?),
        Mod => ty.wrap(a.checked_rem(b)?),
        Shl | Shr if !(0..32).contains(&b) => return None,
        Shl => ty.wrap(a << b),
        Shr => ty.wrap(a >> b),
        And => ty.wrap(a & b),
        Or => ty.wrap(a | b),
        Xor => ty.wrap(a ^ b),
        Lt => (a < b) as i64,
        Le => (a <= b) as i64,
        Gt => (a > b) as i64,
        Ge => (a >= b) as i64,
        Eq => (a == b) as i64,
        Ne => (a != b) as i64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_cases() {
        assert_eq!(U8.wrap(300), 44);
        assert_eq!(U8.wrap(-100), 156);
        assert_eq!(I8.wrap(-200), 56);
        assert_eq!(U16.wrap(65535 + 2), 1);
        assert_eq!(U16.wrap(-100), 65436);
        assert_eq!(I16.wrap(65535), -1);
    }

    #[test]
    fn promote_narrows_to_i32() {
        assert_eq!(common_int(&I32, &I32), I32);
        assert_eq!(common_int(&I32, &U32), U32);
        assert_eq!(common_int(&U32, &I32), U32);
    }
}
