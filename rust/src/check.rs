//! Minimal type check — applies C's integer promotions and usual arithmetic conversions
//! and inserts explicit `Convert` nodes everywhere Java's `AstBuilder` would. Covers only the
//! subset the spike needs; grown as new tests come in.
//!
//! Model: gcc on x86-64. `int` is 32 bits, so anything narrower promotes to `int` (i32).
//!
//! Refuses, with Java's message, what has no meaning in C (a void value used, a pointer stored in
//! an integer); Lower relies on that. Not here yet: the rules of dampf's subset that only refuse
//! more (plain `char` as a number, values that are no enumerator of an enum object).

use crate::ast::*;
use crate::source::SourcePos;

#[derive(Debug)]
pub struct CheckError {
    pub pos: SourcePos,
    pub msg: String,
}

/// Walks the program and rewrites expressions to their typed form.
pub fn check(prog: &mut Program) -> Result<(), CheckError> {
    // Static initialisers are checked where the parser builds them (`Parser::scalar_init`).
    prog.functions.iter_mut().try_for_each(check_function)
}

pub(crate) fn check_function(f: &mut Function) -> Result<(), CheckError> {
    if let Some(body) = f.body.take() {
        f.body = Some(check_stmt(body, &f.return_type)?);
    }
    Ok(())
}

fn check_stmt(s: Stmt, ret: &Type) -> Result<Stmt, CheckError> {
    match s {
        Stmt::Block { statements, pos, end } => {
            let statements = statements.into_iter().map(|s| check_stmt(s, ret)).collect::<Result<_, _>>()?;
            Ok(Stmt::Block { statements, pos, end })
        }
        Stmt::Expr { expr, pos } => {
            let expr = check_expr(expr)?;
            Ok(Stmt::Expr { expr: discarded(expr), pos })
        }
        Stmt::Return { value, pos } => {
            let value = match value {
                None if *ret != Type::Void =>
                    return error(&pos, format!("'return' without a value in a function returning {}", ret.name())),
                None => None,
                Some(_) if *ret == Type::Void => return error(&pos, "'return' with a value in a void function"),
                Some(v) => Some(assign_convert(check_expr(v)?, ret)?),
            };
            Ok(Stmt::Return { value, pos })
        }
        Stmt::If { cond, then, otherwise, pos } => Ok(Stmt::If {
            cond: condition(cond)?, then: Box::new(check_stmt(*then, ret)?),
            otherwise: match otherwise { Some(o) => Some(Box::new(check_stmt(*o, ret)?)), None => None },
            pos,
        }),
        Stmt::While { cond, body, pos } => Ok(Stmt::While {
            cond: condition(cond)?, body: Box::new(check_stmt(*body, ret)?), pos,
        }),
        Stmt::DoWhile { body, cond, pos } => Ok(Stmt::DoWhile {
            body: Box::new(check_stmt(*body, ret)?), cond: condition(cond)?, pos,
        }),
        Stmt::For { init, cond, step, body, pos } => Ok(Stmt::For {
            init: match init { Some(s) => Some(Box::new(check_stmt(*s, ret)?)), None => None },
            cond: cond.map(condition).transpose()?,
            // The result of a for-loop step expression is discarded.
            step: step.into_iter().map(|e| check_expr(e).map(discarded)).collect::<Result<_, _>>()?,
            body: Box::new(check_stmt(*body, ret)?), pos,
        }),
        Stmt::Switch { value, body, pos } => {
            let value = check_expr(value)?;
            let body = body.into_iter().map(|s| check_stmt(s, ret)).collect::<Result<_, _>>()?;
            Ok(Stmt::Switch { value, body, pos })
        }
        s @ (Stmt::Break { .. } | Stmt::Continue { .. }
            | Stmt::Case { .. } | Stmt::Range { .. }
            | Stmt::Unreachable { .. } | Stmt::Fallthrough { .. }) => Ok(s),
    }
}

/// Checks an expression that is used as a value: an array becomes a pointer to its first element
/// (Java's `rvalue`).
fn check_value(e: Expr) -> Result<Expr, CheckError> {
    Ok(rvalue(check_expr(e)?))
}

fn rvalue(e: Expr) -> Expr {
    match e.ty() {
        t @ Type::Array { .. } => {
            let pos = e.pos().clone();
            Expr::Decay { array: Box::new(e), ty: decayed(&t), pos }
        }
        _ => e,
    }
}

/// Checks a value that is tested for being zero: a number or a pointer.
fn condition(e: Expr) -> Result<Expr, CheckError> {
    let e = check_value(e)?;
    match e.ty() {
        Type::Int(_) | Type::Enum { .. } | Type::Pointer { .. } => Ok(e),
        t => error(e.pos(), format!("a number or a pointer is needed here, not {}", t.name())),
    }
}

/// Checks the target of an assignment or of `++` and `--`.
fn check_target(e: Expr) -> Result<Expr, CheckError> {
    let e = check_expr(e)?;
    if !is_lvalue(&e) {
        return error(e.pos(), "the left side of an assignment must be a variable or an element");
    }
    Ok(e)
}

/// Types an expression the parser built. The parser already gives each node its C type; this adds
/// the conversions and folds constants.
pub(crate) fn check_expr(e: Expr) -> Result<Expr, CheckError> {
    match e {
        // Literals and variables keep their declared type.
        Expr::Const { .. } | Expr::EnumConst { .. } | Expr::Var { .. } => Ok(e),

        // A value cast to an enum.
        Expr::ToEnum { operand, display, signed_values, pos } => {
            let operand = check_value(*operand)?;
            int_ty_of(&operand, &pos)?;
            Ok(to_enum(operand, display, signed_values, pos))
        }

        // Binary arithmetic / bitwise / shift / comparison. Matches AstBuilder:
        // - shift: promote each operand to int, result type is the promoted left type
        // - everything else: pick common type from ORIGINAL (unpromoted) operand types using
        //   Type.common, and convert each operand directly — no intermediate promote-Convert
        //   that another Convert would need to fold.
        //
        // Of the operators on pointers only the comparisons come here; the parser makes
        // PointerAdd and PointerDiff of the others. They yield int32_t and the operands pass
        // through unchanged.
        Expr::Binary { op, left, right, pos, .. } => {
            let left = check_value(*left)?;
            let right = check_value(*right)?;
            if is_pointer(&left) || is_pointer(&right) {
                let (left, right) = pointer_cmp_pair(left, right, &pos)?;
                return Ok(Expr::Binary { op, left: Box::new(left), right: Box::new(right), ty: I32, pos });
            }
            let lt = int_ty_of(&left, &pos)?;
            let rt = int_ty_of(&right, &pos)?;
            let (lt, rt, ty) = if op.is_shift() {
                let t = promote_int(&lt);
                (t.clone(), promote_int(&rt), t)
            } else {
                let common = common_int(&lt, &rt);
                (common.clone(), common.clone(), if op.is_cmp() { I32 } else { common })
            };
            let left = convert_to(left, lt, false);
            let right = convert_to(right, rt, false);
            Ok(folded(Expr::Binary { op, left: Box::new(left), right: Box::new(right), ty, pos }))
        }

        Expr::Unary { op, operand, pos, .. } => {
            let operand = check_value(*operand)?;
            let ty = promote_int(&int_ty_of(&operand, &pos)?);
            let operand = convert_to(operand, ty.clone(), false);
            let constant = matches!(operand, Expr::Const { .. });
            let e = Expr::Unary { op, operand: Box::new(operand), ty, pos };
            Ok(if constant { folded(e) } else { e })
        }

        Expr::LogicalNot { operand, pos } => {
            Ok(folded(Expr::LogicalNot { operand: Box::new(condition(*operand)?), pos }))
        }

        Expr::Logical { and, left, right, pos } => Ok(folded(Expr::Logical {
            and, left: Box::new(condition(*left)?), right: Box::new(condition(*right)?), pos,
        })),

        Expr::Conditional { cond, then, otherwise, ty, pos } => {
            let cond = condition(*cond)?;
            let then = check_value(*then)?;
            let otherwise = check_value(*otherwise)?;
            // A constant condition: only the branch it takes is left.
            if let Some(k) = fold(&cond) {
                return assign_convert(if k != 0 { then } else { otherwise }, &ty);
            }
            let then = Box::new(assign_convert(then, &ty)?);
            let otherwise = Box::new(assign_convert(otherwise, &ty)?);
            Ok(Expr::Conditional { cond: Box::new(cond), then, otherwise, ty, pos })
        }

        Expr::Convert { operand, ty, explicit, pos } => {
            let operand = check_value(*operand)?;
            // Pointer-to-int cast: Java wraps the pointer in `Expr.PointerToInt` (int-sized)
            // and then applies the explicit Convert to the target int type if it's narrower.
            if is_pointer(&operand) {
                let p2i = Expr::Unsupported {
                    name: "PointerToInt", ty: Type::Int(U32), pos: operand.pos().clone(),
                    side_effects: has_side_effects(&operand), const_value: None, operands: vec![operand], label: None,
                };
                if ty == U32 {
                    return Ok(p2i);
                }
                return Ok(Expr::Convert { operand: Box::new(p2i), ty, explicit, pos });
            }
            int_ty_of(&operand, &pos)?;
            // Fold a constant operand directly to avoid a Convert of Const.
            if let Expr::Const { value, pos: cp, .. } | Expr::EnumConst { value, pos: cp, .. } = &operand {
                return Ok(Expr::Const { value: ty.wrap(*value), ty, pos: cp.clone() });
            }
            Ok(Expr::Convert { operand: Box::new(operand), ty, explicit, pos })
        }

        Expr::Assign { target, value, pos } => {
            let target = check_target(*target)?;
            let value = check_expr(*value)?;
            let value = match target.ty() {
                // Only the parser's own copy of an array from its initial value; it refuses others.
                Type::Array { .. } => value,
                ty => assign_convert(value, &ty)?,
            };
            Ok(Expr::Assign { target: Box::new(target), value: Box::new(value), pos })
        }

        Expr::PostIncDec { target, increment, step, pos } => {
            let target = check_target(*target)?;
            let op = if increment { "++" } else { "--" };
            match target.ty() {
                Type::Int(_) | Type::Pointer { .. } => {}
                Type::Enum { display, .. } => return error(&pos, format!(
                    "'{op}' cannot be used on an object of type {}: it takes only its enumerators", shown(&display))),
                _ => return error(&pos, format!("'{op}' needs a number or a pointer")),
            }
            Ok(Expr::PostIncDec { target: Box::new(target), increment, step, pos })
        }

        // Call: the parser has compared the number of arguments. Each one is converted to its
        // parameter's type as by assignment. The callee is the FunctionName of a direct call.
        Expr::Call { callee, args, label: Some(label), param_types: Some(types), ty, pos } => {
            let args = args.into_iter().zip(&types).map(|(a, t)| assign_convert(check_expr(a)?, t))
                .collect::<Result<_, _>>()?;
            Ok(Expr::Call { callee, args, label: Some(label), param_types: Some(types), ty, pos })
        }
        Expr::Call { pos, .. } => error(&pos, "not supported yet: calling the result of an expression"),

        // Index / Member / Deref / AddressOf / Decay / PointerAdd all have children that
        // might contain foldable sub-expressions. The dump never descends into these one-
        // line `UNSUPPORTED Expr: X` nodes, so the recursion is for downstream use.
        Expr::Index { base, index, ty, pos } => {
            let index = check_value(*index)?;
            int_ty_of(&index, &pos)?;
            let base = check_expr(*base)?;
            // an array that is not an object of its own: `(c ? a : b)[i]` has decayed already
            Ok(Expr::Index { base: Box::new(base), index: Box::new(index), ty, pos })
        }
        Expr::Member { base, field, ty, pos } => {
            let base = check_expr(*base)?;
            if !is_lvalue(&base) {
                return error(&pos, "'.' needs a struct that is a variable or an element");
            }
            Ok(Expr::Member { base: Box::new(base), field, ty, pos })
        }
        Expr::Deref { pointer, ty, pos } => Ok(Expr::Deref {
            pointer: Box::new(check_value(*pointer)?), ty, pos,
        }),
        Expr::AddressOf { lvalue, ty, pos } => {
            let lvalue = check_expr(*lvalue)?;
            if !is_lvalue(&lvalue) {
                return error(&pos, "'&' needs a variable or an element");
            }
            Ok(Expr::AddressOf { lvalue: Box::new(lvalue), ty, pos })
        }
        Expr::Decay { array, ty, pos } => Ok(Expr::Decay {
            array: Box::new(check_expr(*array)?), ty, pos,
        }),
        Expr::PointerAdd { pointer, offset, subtract, ty, pos } => {
            let offset = check_value(*offset)?;
            int_ty_of(&offset, &pos)?;
            Ok(Expr::PointerAdd {
                pointer: Box::new(check_value(*pointer)?), offset: Box::new(offset), subtract, ty, pos,
            })
        }

        Expr::Unsupported { name: "FunctionName", pos, .. } =>
            error(&pos, "not supported yet: function pointers"),
        // The operand of a cast to a pointer is a number or a pointer; its value travels along
        // when it is constant, so that MIR lowering makes the pointer constant from it.
        Expr::Unsupported { name: "PointerCast", ty, pos, mut operands, .. } => {
            let operand = check_value(operands.remove(0))?;
            if !is_pointer(&operand) { int_ty_of(&operand, &pos)?; }
            Ok(pointer_cast(operand, ty, pos))
        }
        // Recurse into the others' operands, so that the conversions inside them get their
        // checked form.
        Expr::Unsupported { name, ty, pos, side_effects, const_value, operands, label } => {
            let check = if name == "BranchHint" { condition } else { check_value };
            let operands = operands.into_iter().map(check).collect::<Result<_, _>>()?;
            Ok(Expr::Unsupported { name, ty, pos, side_effects, const_value, operands, label })
        }
        // The parser's statement wrapper takes the ones that are a statement of their own apart.
        Expr::LvalueCompoundAssign { pos, .. } =>
            error(&pos, "not supported yet: compound assignment to an lvalue with side effects"),
    }
}

// ---------- helpers ----------

fn error<T, S: Into<String>>(pos: &SourcePos, msg: S) -> Result<T, CheckError> {
    Err(CheckError { pos: pos.clone(), msg: msg.into() })
}

/// The type a value has in arithmetic. An enum's is the promoted one (int32_t or uint32_t), as
/// `EnumDef.valueType()` on the Java side.
fn int_ty_of(e: &Expr, pos: &SourcePos) -> Result<IntType, CheckError> {
    match value_type(&e.ty()) {
        Type::Int(it) => Ok(it),
        Type::Void => error(pos, "a void value is used"),
        t => error(pos, format!("a number is needed here, not {}", t.name())),
    }
}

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

fn is_pointer(e: &Expr) -> bool {
    matches!(e.ty(), Type::Pointer { .. })
}

fn is_lvalue(e: &Expr) -> bool {
    matches!(e, Expr::Var { .. } | Expr::Index { .. } | Expr::Member { .. } | Expr::Deref { .. })
}

/// An expression whose value is discarded. Matches `AstBuilder.discarded`: a standalone
/// `x++` on a side-effect-free target becomes `x = x + 1`, which is simpler to compile and
/// what the dump records. Called on expression statements and for-loop step expressions.
fn discarded(e: Expr) -> Expr {
    match e {
        Expr::PostIncDec { target, increment, pos, .. } if !has_side_effects(&target) => {
            let one = Expr::Const { value: 1, ty: I32, pos: pos.clone() };
            let left = target.clone();
            let value = match target.ty() {
                // Integer target: build `target = target + 1` (or `- 1`). The `target + 1` must
                // undergo integer promotion and then be converted back for the assignment.
                Type::Int(ty) => {
                    let common = common_int(&ty, &I32);
                    let sum = Expr::Binary {
                        op: if increment { BinOp::Add } else { BinOp::Sub },
                        left: Box::new(convert_to(*left, common.clone(), false)),
                        right: Box::new(convert_to(one, common.clone(), false)),
                        ty: common, pos: pos.clone(),
                    };
                    convert_to(sum, ty, false)
                }
                ty => Expr::PointerAdd {
                    pointer: left, offset: Box::new(one), subtract: !increment, ty, pos: pos.clone(),
                },
            };
            Expr::Assign { target, value: Box::new(value), pos }
        }
        other => other,
    }
}

/// True when evaluating `e` changes something, so that it must not be evaluated twice. Matches
/// AstBuilder's `hasSideEffects`.
pub(crate) fn has_side_effects(e: &Expr) -> bool {
    match e {
        Expr::Assign { .. } | Expr::PostIncDec { .. } | Expr::Call { .. }
        | Expr::LvalueCompoundAssign { .. } => true,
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

/// A comparison of a pointer with a pointer, or with the null pointer constant 0, which AstBuilder
/// wraps in an `Expr.PointerCast` with the pointer's type.
fn pointer_cmp_pair(left: Expr, right: Expr, pos: &SourcePos) -> Result<(Expr, Expr), CheckError> {
    let null = |e: Expr, ty: Type| match fold(&e) {
        Some(0) => Ok(Expr::Unsupported {
            name: "PointerCast", ty, pos: pos.clone(), side_effects: false, const_value: Some(0),
            operands: Vec::new(), label: None,
        }),
        _ => error(pos, "a pointer can only be compared with a pointer or 0"),
    };
    Ok(match (is_pointer(&left), is_pointer(&right)) {
        (true, false) => { let ty = left.ty(); (left, null(right, ty)?) }
        (false, true) => { let ty = right.ty(); (null(left, ty)?, right) }
        _ => (left, right),
    })
}

fn pointer_cast(operand: Expr, ty: Type, pos: SourcePos) -> Expr {
    Expr::Unsupported {
        name: "PointerCast", ty, pos, side_effects: has_side_effects(&operand), const_value: fold(&operand),
        operands: vec![operand], label: None,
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

/// Converts a checked `value` to `target` as an assignment does; also for an argument, a return
/// value and an initialiser (Java's `AstBuilder.assignConvert`).
pub(crate) fn assign_convert(value: Expr, target: &Type) -> Result<Expr, CheckError> {
    let value = rvalue(value);
    let pos = value.pos().clone();
    match (target, value.ty()) {
        (Type::Int(_) | Type::Enum { .. }, Type::Pointer { .. }) =>
            error(&pos, "a pointer cannot be assigned to an integer without a cast"),
        (Type::Int(it), _) => {
            int_ty_of(&value, &pos)?;
            Ok(match value {
                // not by way of the integer an enum counts as in arithmetic
                Expr::EnumConst { .. } => convert_to(value, it.clone(), false),
                _ if matches!(value.ty(), Type::Enum { .. }) =>
                    Expr::Convert { operand: Box::new(value), ty: it.clone(), explicit: false, pos },
                _ => convert_to(value, it.clone(), false),
            })
        }
        (Type::Enum { .. }, t) if t == *target => Ok(value),
        (Type::Enum { display, signed_values }, _) => {
            int_ty_of(&value, &pos)?;
            Ok(to_enum(value, display.clone(), *signed_values, pos))
        }
        (Type::Pointer { .. }, t @ Type::Pointer { .. }) =>
            Ok(if t == *target { value } else { pointer_cast(value, target.clone(), pos) }),
        // The constant 0 (or nullptr).
        (Type::Pointer { .. }, _) if fold(&value) == Some(0) => Ok(pointer_cast(value, target.clone(), pos)),
        (Type::Pointer { .. }, _) =>
            error(&pos, "an integer cannot be assigned to a pointer (only the constant 0)"),
        (Type::Struct { .. }, t) if t == *target && is_lvalue(&value) => Ok(value),
        (Type::Struct { .. }, Type::Struct { .. }) => error(&pos, "incompatible struct types"),
        (_, t) => error(&pos, format!("cannot assign a value of type {} to {}", t.name(), target.name())),
    }
}

/// A value as one of an enum object. Constants are folded.
fn to_enum(value: Expr, display: String, signed_values: bool, pos: SourcePos) -> Expr {
    match value {
        Expr::Const { value, pos, .. } => Expr::EnumConst { value, display, signed_values, pos },
        _ => Expr::ToEnum { operand: Box::new(value), display, signed_values, pos },
    }
}

/// Insert a `Convert` unless the operand already has the target type. Folds Const operands
/// into a retyped Const — matches AstBuilder.
fn convert_to(e: Expr, target: IntType, explicit: bool) -> Expr {
    let pos = e.pos().clone();
    // Enum source: promote via Convert as if the enum's valueType.
    if let Type::Enum { signed_values, .. } = e.ty() {
        let int_ty = if signed_values { I32 } else { U32 };
        let promoted = match &e {
            Expr::EnumConst { value, .. } => Expr::Const { value: int_ty.wrap(*value), ty: int_ty, pos },
            _ => Expr::Convert { operand: Box::new(e), ty: int_ty, explicit: false, pos },
        };
        return convert_to(promoted, target, explicit);
    }
    if e.ty() == Type::Int(target.clone()) { return e; }
    if let Expr::Const { value, .. } = &e {
        return Expr::Const { value: target.wrap(*value), ty: target, pos };
    }
    Expr::Convert { operand: Box::new(e), ty: target, explicit, pos }
}

/// `e`, or the constant it is.
fn folded(e: Expr) -> Expr {
    match (fold(&e), e.ty()) {
        (Some(value), Type::Int(ty)) => Expr::Const { value, ty, pos: e.pos().clone() },
        _ => e,
    }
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
fn fold_binary(op: BinOp, a: i64, b: i64, ty: &IntType) -> Option<i64> {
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
