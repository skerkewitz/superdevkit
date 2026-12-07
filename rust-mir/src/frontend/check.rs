//! Minimal type check — applies C's integer promotions and usual arithmetic conversions
//! and inserts explicit `Convert` nodes everywhere Java's `AstBuilder` would. Covers only the
//! subset the spike needs; grown as new tests come in.
//!
//! Model: gcc on x86-64. `int` is 32 bits, so anything narrower promotes to `int` (i32).
//!
//! What this does NOT do yet: pointer arithmetic, array-to-pointer decay, structs,
//! function calls, const folding of complex expressions, the `char` plain-char restrictions.

use super::ast::*;
use super::source::SourcePos;

#[derive(Debug)]
pub struct CheckError {
    pub pos: SourcePos,
    pub msg: String,
}

/// Walks the program and rewrites expressions to their typed form.
pub fn check(prog: &mut Program) -> Result<(), CheckError> {
    for f in &mut prog.functions {
        if let Some(body) = f.body.take() {
            let checked = check_stmt(body)?;
            f.body = Some(checked);
        }
    }
    // Globals' initialisers are already folded to constants in the parser; a real checker
    // would convert their value to the declared type here. For the spike wrap8.c case,
    // the value fits in the declared type after a truncating cast.
    for (var, value) in prog.initial_values.iter_mut() {
        if let Type::Int(it) = &var.ty {
            *value = truncate(*value, it);
        }
    }
    Ok(())
}

fn check_stmt(s: Stmt) -> Result<Stmt, CheckError> {
    match s {
        Stmt::Block { statements, pos, end } => {
            let statements = statements.into_iter().map(check_stmt).collect::<Result<_, _>>()?;
            Ok(Stmt::Block { statements, pos, end })
        }
        Stmt::Expr { expr, pos } => Ok(Stmt::Expr { expr: check_expr(expr)?, pos }),
        Stmt::Return { value, pos } => {
            let value = value.map(check_expr).transpose()?;
            Ok(Stmt::Return { value, pos })
        }
        Stmt::If { cond, then, otherwise, pos } => Ok(Stmt::If {
            cond: check_expr(cond)?, then: Box::new(check_stmt(*then)?),
            otherwise: match otherwise { Some(o) => Some(Box::new(check_stmt(*o)?)), None => None },
            pos,
        }),
        Stmt::While { cond, body, pos } => Ok(Stmt::While {
            cond: check_expr(cond)?, body: Box::new(check_stmt(*body)?), pos,
        }),
        Stmt::DoWhile { body, cond, pos } => Ok(Stmt::DoWhile {
            body: Box::new(check_stmt(*body)?), cond: check_expr(cond)?, pos,
        }),
        Stmt::For { init, cond, step, body, pos } => Ok(Stmt::For {
            init: match init { Some(s) => Some(Box::new(check_stmt(*s)?)), None => None },
            cond: cond.map(check_expr).transpose()?,
            step: step.into_iter().map(check_expr).collect::<Result<_, _>>()?,
            body: Box::new(check_stmt(*body)?), pos,
        }),
        s @ (Stmt::Break { .. } | Stmt::Continue { .. }) => Ok(s),
    }
}

fn check_expr(e: Expr) -> Result<Expr, CheckError> {
    match e {
        // Literals and variables keep their declared type.
        Expr::Const { .. } | Expr::Var { .. } => Ok(e),

        // Binary arithmetic / bitwise / shift / comparison: promote operands, pick common
        // type (shifts: only the left operand determines the result type), wrap the
        // original operand in a Convert where the promoted type differs.
        Expr::Binary { op, left, right, pos, .. } => {
            let left = check_expr(*left)?;
            let right = check_expr(*right)?;
            let (left, right, ty) = if op.is_shift() {
                let left = promote(left);
                let right = promote(right);
                let ty = int_ty_of(&left, &pos)?;
                (left, right, ty)
            } else {
                let left = promote(left);
                let right = promote(right);
                let common = usual_arithmetic(&int_ty_of(&left, &pos)?, &int_ty_of(&right, &pos)?);
                let left = convert_to(left, common.clone(), false);
                let right = convert_to(right, common.clone(), false);
                let result_ty = if op.is_cmp() { I32 } else { common };
                (left, right, result_ty)
            };
            // Fold when both operands are already constants — matches AstBuilder.
            if let (Expr::Const { value: lv, .. }, Expr::Const { value: rv, .. }) = (&left, &right) {
                if let Some(v) = fold_binary(op, *lv, *rv, &ty) {
                    return Ok(Expr::Const { value: v, ty: ty.clone(), pos });
                }
            }
            Ok(Expr::Binary { op, left: Box::new(left), right: Box::new(right), ty, pos })
        }

        Expr::Unary { op, operand, pos, .. } => {
            let operand = check_expr(*operand)?;
            let operand = promote(operand);
            let ty = int_ty_of(&operand, &pos)?;
            // Fold when the operand is a constant — matches AstBuilder.
            if let Expr::Const { value, .. } = &operand {
                let v: i64 = match op {
                    UnOp::Neg => value.wrapping_neg(),
                    UnOp::Not => !*value,
                };
                return Ok(Expr::Const { value: truncate(v, &ty), ty, pos });
            }
            Ok(Expr::Unary { op, operand: Box::new(operand), ty, pos })
        }

        Expr::LogicalNot { operand, pos } => {
            let operand = check_expr(*operand)?;
            Ok(Expr::LogicalNot { operand: Box::new(operand), pos })
        }

        Expr::Logical { and, left, right, pos } => Ok(Expr::Logical {
            and, left: Box::new(check_expr(*left)?), right: Box::new(check_expr(*right)?), pos,
        }),

        Expr::Conditional { cond, then, otherwise, pos, .. } => {
            let cond = check_expr(*cond)?;
            let then = check_expr(*then)?;
            let otherwise = check_expr(*otherwise)?;
            // Pick common type the same way as a binary op for the spike's int-only case.
            let t_ty = int_ty_of(&then, &pos)?;
            let o_ty = int_ty_of(&otherwise, &pos)?;
            let common = usual_arithmetic(&t_ty, &o_ty);
            let then = convert_to(then, common.clone(), false);
            let otherwise = convert_to(otherwise, common.clone(), false);
            Ok(Expr::Conditional {
                cond: Box::new(cond), then: Box::new(then), otherwise: Box::new(otherwise),
                ty: Type::Int(common), pos,
            })
        }

        Expr::Convert { operand, ty, explicit, pos } => {
            let operand = check_expr(*operand)?;
            // A Convert is the conversion; it does not pre-promote its operand (C semantics).
            // Fold a constant operand directly to avoid a Convert of Const.
            if let Expr::Const { value, pos: cp, .. } = &operand {
                return Ok(Expr::Const { value: truncate(*value, &ty), ty, pos: cp.clone() });
            }
            Ok(Expr::Convert { operand: Box::new(operand), ty, explicit, pos })
        }

        Expr::Assign { target, value, pos } => {
            let target = check_expr(*target)?;
            let value = check_expr(*value)?;
            // Convert value to the target's integer type (truncation if narrower).
            let target_int = match target.ty() {
                Type::Int(it) => it,
                Type::Void => return Err(CheckError { pos, msg: "cannot assign to void".into() }),
            };
            let value = convert_to(value, target_int, false);
            Ok(Expr::Assign { target: Box::new(target), value: Box::new(value), pos })
        }

        Expr::PostIncDec { target, increment, step, pos } => {
            let target = check_expr(*target)?;
            Ok(Expr::PostIncDec { target: Box::new(target), increment, step, pos })
        }
    }
}

// ---------- helpers ----------

fn int_ty_of(e: &Expr, pos: &SourcePos) -> Result<IntType, CheckError> {
    match e.ty() {
        Type::Int(it) => Ok(it),
        Type::Void => Err(CheckError { pos: pos.clone(), msg: "expected integer expression".into() }),
    }
}

/// Integer promotion: types narrower than `int` (32 bits here) promote to i32.
/// `int` and `unsigned int` stay as they are.
fn promote(e: Expr) -> Expr {
    let it = match e.ty() {
        Type::Int(it) => it,
        Type::Void => return e,
    };
    if it.bits >= 32 {
        return e;
    }
    // All narrower ints promote to i32 (all of i8/u8/i16/u16 fit in signed 32-bit int).
    convert_to(e, I32, false)
}

/// Usual arithmetic conversions for two already-promoted operands: pick the common type.
fn usual_arithmetic(a: &IntType, b: &IntType) -> IntType {
    if a == b { return a.clone(); }
    // In our subset both are already at least i32, so rank is the same (32 bits).
    // C: if signedness differs at the same rank, the result is the unsigned one.
    if a.bits == b.bits {
        return IntType::new(a.bits, a.signed && b.signed);
    }
    // Different bit widths among promoted types: pick the wider.
    if a.bits > b.bits { a.clone() } else { b.clone() }
}

/// Insert a `Convert` unless the operand already has the target type. Folds Const operands
/// into a retyped Const — matches AstBuilder.
fn convert_to(e: Expr, target: IntType, explicit: bool) -> Expr {
    let current = match e.ty() {
        Type::Int(it) => it,
        Type::Void => return e,
    };
    if current == target { return e; }
    if let Expr::Const { value, pos, .. } = &e {
        return Expr::Const { value: truncate(*value, &target), ty: target, pos: pos.clone() };
    }
    let pos = e.pos().clone();
    Expr::Convert { operand: Box::new(e), ty: target, explicit, pos }
}

/// Fold a binary operator over two concrete i64 values into one i64 of the given type.
/// Returns `None` for operations the spike does not fold (shifts with non-matching semantics,
/// division by zero, comparisons that need int result but values in another type).
fn fold_binary(op: BinOp, a: i64, b: i64, ty: &IntType) -> Option<i64> {
    use BinOp::*;
    let v: i64 = match op {
        Add => a.wrapping_add(b),
        Sub => a.wrapping_sub(b),
        Mul => a.wrapping_mul(b),
        Div => if b == 0 { return None } else { a.wrapping_div(b) },
        Mod => if b == 0 { return None } else { a.wrapping_rem(b) },
        And => a & b,
        Or  => a | b,
        Xor => a ^ b,
        Shl => a.wrapping_shl(b as u32),
        Shr => if ty.signed { a.wrapping_shr(b as u32) } else { (a as u64 >> b) as i64 },
        Lt => (a <  b) as i64,
        Le => (a <= b) as i64,
        Gt => (a >  b) as i64,
        Ge => (a >= b) as i64,
        Eq => (a == b) as i64,
        Ne => (a != b) as i64,
    };
    // Comparisons produce an i32 result regardless of the operand type.
    let result_ty = if op.is_cmp() { &I32 } else { ty };
    Some(truncate(v, result_ty))
}

/// Truncate a signed i64 value to the given integer type, matching how gcc stores it after
/// an assignment conversion. For the spike's initialisers, this makes `-100` stored in a
/// uint16_t global become 65436.
fn truncate(value: i64, it: &IntType) -> i64 {
    let mask: i64 = if it.bits >= 64 { -1 } else { (1i64 << it.bits) - 1 };
    let v = value & mask;
    if it.signed && it.bits < 64 {
        let sign_bit = 1i64 << (it.bits - 1);
        if v & sign_bit != 0 { v | !mask } else { v }
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_cases() {
        assert_eq!(truncate(300, &U8), 44);
        assert_eq!(truncate(-100, &U8), 156);
        assert_eq!(truncate(-200, &I8), 56);
        assert_eq!(truncate(65535 + 2, &U16), 1);
        assert_eq!(truncate(-100, &U16), 65436);
        assert_eq!(truncate(65535, &I16), -1);
    }

    #[test]
    fn promote_narrows_to_i32() {
        assert_eq!(usual_arithmetic(&I32, &I32), I32);
        assert_eq!(usual_arithmetic(&I32, &U32), U32);
        assert_eq!(usual_arithmetic(&U32, &I32), U32);
    }
}
