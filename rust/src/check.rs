//! Minimal type check — applies C's integer promotions and usual arithmetic conversions
//! and inserts explicit `Convert` nodes everywhere Java's `AstBuilder` would. Covers only the
//! subset the spike needs; grown as new tests come in.
//!
//! Model: gcc on x86-64. `int` is 32 bits, so anything narrower promotes to `int` (i32).
//!
//! What this does NOT do yet: pointer arithmetic, array-to-pointer decay, structs,
//! function calls, const folding of complex expressions, the `char` plain-char restrictions.

use crate::ast::*;
use crate::source::SourcePos;

#[derive(Debug)]
pub struct CheckError {
    pub pos: SourcePos,
    pub msg: String,
}

/// Walks the program and rewrites expressions to their typed form.
pub fn check(prog: &mut Program) -> Result<(), CheckError> {
    for f in &mut prog.functions {
        if let Some(body) = f.body.take() {
            let checked = check_stmt(body, &f.return_type)?;
            f.body = Some(checked);
        }
    }
    // Static initialisers already arrive truncated to each field's type (parse.rs calls
    // `truncate_i64` when it builds each Init.Item), so nothing to do here.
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
                None => None,
                Some(v) => {
                    let v = check_expr(v)?;
                    let v = match ret {
                        Type::Int(it) => convert_to(v, it.clone(), false),
                        Type::Pointer { .. } => {
                            if matches!(v.ty(), Type::Int(_)) {
                                let vpos = v.pos().clone();
                                let cv = fold_int(&v);
                                Expr::Unsupported { name: "PointerCast", ty: ret.clone(), pos: vpos, side_effects: false, const_value: cv, operands: Vec::new(), label: None }
                            } else { v }
                        }
                        Type::Enum { display, signed_values } => {
                            // Return from an enum-typed function: wrap any non-enum value
                            // (int from a Conditional, Const from an EnumConst fold) in
                            // `Convert to <enum display>`, matching AstBuilder.
                            if !matches!(v.ty(), Type::Enum { .. }) {
                                let vpos = v.pos().clone();
                                Expr::ToEnum {
                                    operand: Box::new(v),
                                    display: display.clone(),
                                    signed_values: *signed_values,
                                    pos: vpos,
                                }
                            } else { v }
                        }
                        _ => v,
                    };
                    Some(v)
                }
            };
            Ok(Stmt::Return { value, pos })
        }
        Stmt::If { cond, then, otherwise, pos } => Ok(Stmt::If {
            cond: check_expr(cond)?, then: Box::new(check_stmt(*then, ret)?),
            otherwise: match otherwise { Some(o) => Some(Box::new(check_stmt(*o, ret)?)), None => None },
            pos,
        }),
        Stmt::While { cond, body, pos } => Ok(Stmt::While {
            cond: check_expr(cond)?, body: Box::new(check_stmt(*body, ret)?), pos,
        }),
        Stmt::DoWhile { body, cond, pos } => Ok(Stmt::DoWhile {
            body: Box::new(check_stmt(*body, ret)?), cond: check_expr(cond)?, pos,
        }),
        Stmt::For { init, cond, step, body, pos } => Ok(Stmt::For {
            init: match init { Some(s) => Some(Box::new(check_stmt(*s, ret)?)), None => None },
            cond: cond.map(check_expr).transpose()?,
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

fn check_expr(e: Expr) -> Result<Expr, CheckError> {
    match e {
        // Literals and variables keep their declared type.
        Expr::Const { .. } | Expr::EnumConst { .. } | Expr::Var { .. } => Ok(e),
        Expr::ToEnum { operand, display, signed_values, pos } => Ok(Expr::ToEnum {
            operand: Box::new(check_expr(*operand)?), display, signed_values, pos,
        }),

        // Binary arithmetic / bitwise / shift / comparison. Matches AstBuilder:
        // - shift: promote each operand to int, result type is the promoted left type
        // - everything else: pick common type from ORIGINAL (unpromoted) operand types using
        //   Type.common, and convert each operand directly — no intermediate promote-Convert
        //   that another Convert would need to fold.
        //
        // Pointer operands: comparisons (p == q, p < q, p == 0) yield int32_t and the
        // operands pass through unchanged. Pointer +/- integer is left as-is here — the
        // dump never descends into the Binary when its operands are typed with surrounding
        // Convert/Unsupported wrappers, so no shape divergence appears.
        Expr::Binary { op, left, right, pos, .. } => {
            let mut left = check_expr(*left)?;
            let mut right = check_expr(*right)?;
            // Enum operand: convert to its promoted int type. An EnumConst folds into a
            // plain Const with the int type; a non-const enum expression gets a visible
            // Convert node (AstBuilder does the same as part of integer promotion).
            fn enum_convert(e: Expr) -> Expr {
                match &e {
                    // Enumerator literal: always int32_t (C treats enumerator values as
                    // `int` constants, independent of the enum's storage signedness).
                    Expr::EnumConst { value, pos, .. } =>
                        Expr::Const { value: *value, ty: I32, pos: pos.clone() },
                    // Non-constant enum value: promote to the enum's valueType.
                    _ => match e.ty() {
                        Type::Enum { signed_values, .. } => {
                            let int_ty = if signed_values { I32 } else { U32 };
                            let pos = e.pos().clone();
                            Expr::Convert { operand: Box::new(e), ty: int_ty, explicit: false, pos }
                        }
                        _ => e,
                    }
                }
            }
            left = enum_convert(left);
            right = enum_convert(right);
            let lt = left.ty();
            let rt = right.ty();
            let left_is_int = matches!(lt, Type::Int(_));
            let right_is_int = matches!(rt, Type::Int(_));
            if !left_is_int || !right_is_int {
                // A Binary with a pointer/array operand. Java emits one of PointerAdd /
                // PointerDiff / Binary (for comparisons); the dump renders the first two
                // as `UNSUPPORTED Expr: <Name>` with no children. We model that directly.
                if op.is_cmp() {
                    // `p == q`, `p < 0`, etc. Keep the Binary; result is int32_t. Java also
                    // emits a plain Binary here with the pointer operands dumped as-is.
                    let ty = I32;
                    // If either operand is a bare integer (such as nullptr → Const 0), wrap
                    // it as an Unsupported PointerCast of the pointer operand's type —
                    // matches AstBuilder's handling of nullptr meeting a pointer.
                    let (left, right) = pointer_cmp_pair(left, right);
                    return Ok(Expr::Binary {
                        op, left: Box::new(left), right: Box::new(right), ty, pos,
                    });
                }
                // Result type:
                //   - pointer + int / int + pointer / pointer - int → pointer type (PointerAdd)
                //   - pointer - pointer → ptrdiff_t ≈ int32_t (PointerDiff)
                // Array operands behave as pointer-to-element here (array decay).
                fn decay(t: &Type) -> Type {
                    match t {
                        Type::Array { element, .. } => Type::Pointer { target: element.clone(), volatile_target: false },
                        _ => t.clone(),
                    }
                }
                if matches!(op, BinOp::Sub) && !left_is_int && !right_is_int {
                    let se = has_side_effects(&left) || has_side_effects(&right);
                    return Ok(Expr::Unsupported {
                        name: "PointerDiff", ty: Type::Int(I32), pos, side_effects: se,
                        const_value: None,
                        operands: vec![left, right],
                        label: None,
                    });
                }
                let ptr_ty = if !left_is_int { decay(&lt) } else { decay(&rt) };
                let subtract = matches!(op, BinOp::Sub);
                // Canonicalise to pointer-on-the-left.
                let (pointer, offset) = if left_is_int { (right, left) } else { (left, right) };
                return Ok(Expr::PointerAdd {
                    pointer: Box::new(pointer), offset: Box::new(offset), subtract, ty: ptr_ty, pos,
                });
            }
            let (left, right, ty) = if op.is_shift() {
                let lt = int_ty_of(&left, &pos)?;
                let rt = int_ty_of(&right, &pos)?;
                let t = promote_int(&lt);
                let left = convert_to(left, t.clone(), false);
                let right = convert_to(right, promote_int(&rt), false);
                (left, right, t)
            } else {
                let lt = int_ty_of(&left, &pos)?;
                let rt = int_ty_of(&right, &pos)?;
                let common = common_int(&lt, &rt);
                let left = convert_to(left, common.clone(), false);
                let right = convert_to(right, common.clone(), false);
                let result_ty = if op.is_cmp() { I32 } else { common };
                (left, right, result_ty)
            };
            // Fold when both operands are constants — including Var references to constexpr
            // integer objects (`Variable.const_value`). Matches `AstBuilder.fold`.
            fn const_value(e: &Expr) -> Option<i64> {
                match e {
                    Expr::Const { value, .. } => Some(*value),
                    Expr::EnumConst { value, .. } => Some(*value),
                    Expr::Var { var, .. } => var.const_value,
                    Expr::Convert { operand, .. } => const_value(operand),
                    _ => None,
                }
            }
            if let (Some(lv), Some(rv)) = (const_value(&left), const_value(&right)) {
                if let Some(v) = fold_binary(op, lv, rv, &ty) {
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
            let mut then = check_expr(*then)?;
            let mut otherwise = check_expr(*otherwise)?;
            // Enum operand folds to int (same as Binary). Enumerator literal: always I32.
            fn enum_convert(e: Expr) -> Expr {
                match &e {
                    Expr::EnumConst { value, pos, .. } =>
                        Expr::Const { value: *value, ty: I32, pos: pos.clone() },
                    _ => match e.ty() {
                        Type::Enum { signed_values, .. } => {
                            let int_ty = if signed_values { I32 } else { U32 };
                            let pos = e.pos().clone();
                            Expr::Convert { operand: Box::new(e), ty: int_ty, explicit: false, pos }
                        }
                        _ => e,
                    }
                }
            }
            then = enum_convert(then);
            otherwise = enum_convert(otherwise);
            let then_is_ptr = matches!(then.ty(), Type::Pointer { .. } | Type::Array { .. });
            let other_is_ptr = matches!(otherwise.ty(), Type::Pointer { .. } | Type::Array { .. });
            if then_is_ptr || other_is_ptr {
                // Array branches decay to pointer-to-element so the Conditional has a plain
                // pointer type — matches AstBuilder's handling where `x ? arr_a : arr_b`
                // dumps each branch wrapped in `Decay`.
                fn decay_if_array(e: Expr) -> Expr {
                    match e.ty() {
                        Type::Array { element, .. } => {
                            let p = Type::Pointer { target: element.clone(), volatile_target: false };
                            let pos = e.pos().clone();
                            Expr::Decay { array: Box::new(e), ty: p, pos }
                        }
                        _ => e,
                    }
                }
                let then = decay_if_array(then);
                let otherwise = decay_if_array(otherwise);
                let ty = then.ty();
                return Ok(Expr::Conditional {
                    cond: Box::new(cond), then: Box::new(then), otherwise: Box::new(otherwise),
                    ty, pos,
                });
            }
            let t_ty = int_ty_of(&then, &pos)?;
            let o_ty = int_ty_of(&otherwise, &pos)?;
            let common = common_int(&t_ty, &o_ty);
            let then = convert_to(then, common.clone(), false);
            let otherwise = convert_to(otherwise, common.clone(), false);
            // Constant condition: Java folds `k ? a : b` to `a` (k != 0) or `b` (k == 0)
            // and wraps in assignConvert to the common type. See AstBuilder.conditional.
            fn const_value(e: &Expr) -> Option<i64> {
                match e {
                    Expr::Const { value, .. } => Some(*value),
                    Expr::EnumConst { value, .. } => Some(*value),
                    Expr::Var { var, .. } => var.const_value,
                    Expr::Convert { operand, .. } => const_value(operand),
                    _ => None,
                }
            }
            if let Some(k) = const_value(&cond) {
                let chosen = if k != 0 { then } else { otherwise };
                return Ok(convert_to(chosen, common, false));
            }
            Ok(Expr::Conditional {
                cond: Box::new(cond), then: Box::new(then), otherwise: Box::new(otherwise),
                ty: Type::Int(common), pos,
            })
        }

        Expr::Convert { operand, ty, explicit, pos } => {
            let operand = check_expr(*operand)?;
            // Pointer-to-int cast: Java wraps the pointer in `Expr.PointerToInt` (int-sized)
            // and then applies the explicit Convert to the target int type if it's narrower.
            if matches!(operand.ty(), Type::Pointer { .. } | Type::Array { .. }) {
                let opos = operand.pos().clone();
                let se = has_side_effects(&operand);
                let p2i = Expr::Unsupported { name: "PointerToInt", ty: Type::Int(U32), pos: opos, side_effects: se, const_value: None, operands: vec![operand], label: None };
                if ty == U32 {
                    return Ok(p2i);
                }
                return Ok(Expr::Convert { operand: Box::new(p2i), ty, explicit, pos });
            }
            // Fold a constant operand directly to avoid a Convert of Const.
            if let Expr::Const { value, pos: cp, .. } = &operand {
                return Ok(Expr::Const { value: truncate(*value, &ty), ty, pos: cp.clone() });
            }
            if let Expr::EnumConst { value, pos: cp, .. } = &operand {
                return Ok(Expr::Const { value: truncate(*value, &ty), ty, pos: cp.clone() });
            }
            Ok(Expr::Convert { operand: Box::new(operand), ty, explicit, pos })
        }

        Expr::Assign { target, value, pos } => {
            let target = check_expr(*target)?;
            let value = check_expr(*value)?;
            let value = match target.ty() {
                Type::Int(it) => convert_to(value, it, false),
                Type::Void => return Err(CheckError { pos, msg: "cannot assign to void".into() }),
                Type::Enum { display, signed_values } => {
                    // Assigning an int or EnumConst to an enum variable: wrap as Convert.
                    if !matches!(value.ty(), Type::Enum { .. }) {
                        let vpos = value.pos().clone();
                        Expr::ToEnum {
                            operand: Box::new(value),
                            display: display.clone(),
                            signed_values,
                            pos: vpos,
                        }
                    } else { value }
                }
                Type::Pointer { .. } => {
                    let vpos = value.pos().clone();
                    match value.ty() {
                        // Array-to-pointer decay: `UNSUPPORTED Expr: Decay`.
                        Type::Array { .. } => Expr::Decay {
                            array: Box::new(value), ty: target.ty(), pos: vpos,
                        },
                        // nullptr (or any integer) → pointer: wrap in PointerCast. Carry
                        // the folded value if the operand is a constant, so MIR lowering
                        // emits the right pointer constant (null pointer, I/O register, …).
                        Type::Int(_) => {
                            let v = fold_int(&value);
                            let se = has_side_effects(&value);
                            Expr::Unsupported {
                                name: "PointerCast", ty: target.ty(), pos: vpos,
                                side_effects: se, const_value: v,
                                operands: vec![value],
                                label: None,
                            }
                        }
                        _ => value,
                    }
                }
                _ => value,
            };
            Ok(Expr::Assign { target: Box::new(target), value: Box::new(value), pos })
        }

        Expr::PostIncDec { target, increment, step, pos } => {
            let target = check_expr(*target)?;
            Ok(Expr::PostIncDec { target: Box::new(target), increment, step, pos })
        }

        // Call: recurse into the callee and the arguments, then rebuild. The dump never
        // descends into a call, so nothing of this checked shape shows up — the recursion
        // only matters for downstream passes (rust-mir) that walk the real tree.
        Expr::Call { callee, args, label, param_types, ty, pos } => {
            let callee = check_expr(*callee)?;
            let args: Vec<Expr> = args.into_iter().map(check_expr).collect::<Result<_, _>>()?;
            // Implicit conversion to each parameter's declared type. Matches Java
            // AstBuilder's insertion of a Convert on each actual argument.
            let args = if let Some(ptypes) = &param_types {
                args.into_iter().enumerate().map(|(i, a)| {
                    match ptypes.get(i) {
                        Some(Type::Int(t)) => convert_to(a, t.clone(), false),
                        _ => a,
                    }
                }).collect()
            } else { args };
            Ok(Expr::Call { callee: Box::new(callee), args, label, param_types, ty, pos })
        }
        // Index / Member / Deref / AddressOf / Decay / PointerAdd all have children that
        // might contain foldable sub-expressions. The dump never descends into these one-
        // line `UNSUPPORTED Expr: X` nodes, so the recursion is again for downstream use.
        Expr::Index { base, index, ty, pos } => Ok(Expr::Index {
            base: Box::new(check_expr(*base)?),
            index: Box::new(check_expr(*index)?),
            ty, pos,
        }),
        Expr::Member { base, field, ty, pos } => Ok(Expr::Member {
            base: Box::new(check_expr(*base)?), field, ty, pos,
        }),
        Expr::Deref { pointer, ty, pos } => Ok(Expr::Deref {
            pointer: Box::new(check_expr(*pointer)?), ty, pos,
        }),
        Expr::AddressOf { lvalue, ty, pos } => Ok(Expr::AddressOf {
            lvalue: Box::new(check_expr(*lvalue)?), ty, pos,
        }),
        Expr::Decay { array, ty, pos } => Ok(Expr::Decay {
            array: Box::new(check_expr(*array)?), ty, pos,
        }),
        Expr::PointerAdd { pointer, offset, subtract, ty, pos } => Ok(Expr::PointerAdd {
            pointer: Box::new(check_expr(*pointer)?),
            offset: Box::new(check_expr(*offset)?),
            subtract, ty, pos,
        }),
        // Likewise for Unsupported: the dump never descends, the type is already resolved.
        // Recurse into preserved operands though, so Convert/ToEnum/etc. inside them get
        // their checked form (needed when MIR lowering reaches into those operands).
        Expr::Unsupported { name, ty, pos, side_effects, const_value, operands, label } => {
            let mut checked_ops = Vec::with_capacity(operands.len());
            for o in operands { checked_ops.push(check_expr(o)?); }
            Ok(Expr::Unsupported { name, ty, pos, side_effects, const_value, operands: checked_ops, label })
        }
        // Handled by the parser's statement wrapper, so we shouldn't normally see this
        // during check. Pass through unchanged for safety.
        Expr::LvalueCompoundAssign { .. } => Ok(e),
    }
}

// ---------- helpers ----------

fn int_ty_of(e: &Expr, pos: &SourcePos) -> Result<IntType, CheckError> {
    match enum_to_int(e.ty()) {
        Type::Int(it) => Ok(it),
        _ => Err(CheckError { pos: pos.clone(), msg: "expected integer expression".into() }),
    }
}

/// Collapse an enum type to its promoted int type for arithmetic (int32_t or uint32_t), as
/// `EnumDef.valueType()` does on the Java side.
fn enum_to_int(t: Type) -> Type {
    match t {
        Type::Enum { signed_values, .. } => Type::Int(if signed_values { I32 } else { U32 }),
        other => other,
    }
}

/// An expression whose value is discarded. Matches `AstBuilder.discarded`: a standalone
/// `x++` on a side-effect-free target becomes `x = x + 1`, which is simpler to compile and
/// what the dump records. Called on expression statements and for-loop step expressions.
fn discarded(e: Expr) -> Expr {
    match e {
        Expr::PostIncDec { target, increment, step: _, pos } if !has_side_effects(&target) => {
            // For a pointer target, `p++` → `p = p + 1` becomes Expr.PointerAdd in Java,
            // dumped as `UNSUPPORTED Expr: PointerAdd`. The constructed node carries the
            // pointer and a `1` offset.
            if matches!(target.ty(), Type::Pointer { .. } | Type::Array { .. }) {
                let ty = target.ty();
                let one = Expr::Const { value: 1, ty: I32, pos: pos.clone() };
                let rhs = Expr::PointerAdd {
                    pointer: Box::new((*target).clone()),
                    offset: Box::new(one),
                    subtract: !increment,
                    ty,
                    pos: pos.clone(),
                };
                return Expr::Assign { target, value: Box::new(rhs), pos };
            }
            // Integer target: build `target = target + 1` (or `- 1`). The `target + 1` must
            // undergo integer promotion and then be converted back for the assignment.
            let target_ty = match target.ty() { Type::Int(it) => it, _ => return *target };
            let one = Expr::Const { value: 1, ty: I32, pos: pos.clone() };
            let common = common_int(&target_ty, &I32);
            let left_promoted = convert_to((*target).clone(), common.clone(), false);
            let right_promoted = convert_to(one, common.clone(), false);
            let op = if increment { BinOp::Add } else { BinOp::Sub };
            // Fold constant-left (shouldn't happen for a side-effect-free lvalue, but matches
            // the rest of check_expr).
            let sum = if let (Expr::Const { value: lv, .. }, Expr::Const { value: rv, .. }) = (&left_promoted, &right_promoted) {
                if let Some(v) = fold_binary(op, *lv, *rv, &common) {
                    Expr::Const { value: v, ty: common.clone(), pos: pos.clone() }
                } else {
                    Expr::Binary { op, left: Box::new(left_promoted), right: Box::new(right_promoted), ty: common.clone(), pos: pos.clone() }
                }
            } else {
                Expr::Binary { op, left: Box::new(left_promoted), right: Box::new(right_promoted), ty: common.clone(), pos: pos.clone() }
            };
            let value = convert_to(sum, target_ty, false);
            Expr::Assign { target, value: Box::new(value), pos }
        }
        other => other,
    }
}

fn has_side_effects(e: &Expr) -> bool {
    matches!(e, Expr::Assign { .. } | Expr::PostIncDec { .. } | Expr::Call { .. })
}

/// For `pointer <cmp> int`: AstBuilder wraps the integer in an `Expr.PointerCast` with the
/// pointer's type. Only triggers when one operand is a pointer and the other an integer;
/// returns the pair as-is otherwise.
fn pointer_cmp_pair(left: Expr, right: Expr) -> (Expr, Expr) {
    let lt = left.ty();
    let rt = right.ty();
    match (&lt, &rt) {
        (Type::Pointer { .. }, Type::Int(_)) => {
            let pos = right.pos().clone();
            let v = fold_int(&right);
            (left, Expr::Unsupported { name: "PointerCast", ty: lt, pos, side_effects: false, const_value: v, operands: Vec::new(), label: None })
        }
        (Type::Int(_), Type::Pointer { .. }) => {
            let pos = left.pos().clone();
            let v = fold_int(&left);
            (Expr::Unsupported { name: "PointerCast", ty: rt, pos, side_effects: false, const_value: v, operands: Vec::new(), label: None }, right)
        }
        _ => (left, right),
    }
}

/// Integer promotion applied to a type (not an expression): types narrower than `int`
/// become `int`. Matches `Type.promote` in the Java sources.
fn promote_int(t: &IntType) -> IntType {
    if t.bits >= 32 { t.clone() } else { I32 }
}

/// Insert a Convert-to-int on an expression whose promoted type differs. Used only where
/// AstBuilder does one (currently nowhere outside of shift/unary operand prep).
/// Fold `e` to an integer constant if the shapes AstBuilder already folds in front of
/// Convert nodes are enough to see one. Shared by call-site and assignment conversions
/// that need to carry the folded value into a `const_value: Option<i64>` field.
fn fold_int(e: &Expr) -> Option<i64> {
    match e {
        Expr::Const { value, .. } => Some(*value),
        Expr::EnumConst { value, .. } => Some(*value),
        Expr::Var { var, .. } => var.const_value,
        Expr::Convert { operand, .. } => fold_int(operand),
        _ => None,
    }
}

fn promote(e: Expr) -> Expr {
    let it = match e.ty() { Type::Int(it) => it, _ => return e };
    if it.bits >= 32 { e } else { convert_to(e, I32, false) }
}

/// Dampf's common arithmetic type (`Type.common`): since no integer is wider than 32 bits in
/// the subset, the common type is always I32 or U32. Matches the Java code:
/// `!promote(a).signed() || !promote(b).signed() ? U32 : I32`.
fn common_int(a: &IntType, b: &IntType) -> IntType {
    let pa = promote_int(a);
    let pb = promote_int(b);
    if !pa.signed || !pb.signed { U32 } else { I32 }
}

/// Insert a `Convert` unless the operand already has the target type. Folds Const operands
/// into a retyped Const — matches AstBuilder.
fn convert_to(e: Expr, target: IntType, explicit: bool) -> Expr {
    // Enum source: promote via Convert as if the enum's valueType.
    if let Type::Enum { signed_values, .. } = e.ty() {
        let int_ty = if signed_values { I32 } else { U32 };
        let pos = e.pos().clone();
        let promoted = Expr::Convert { operand: Box::new(e), ty: int_ty.clone(), explicit: false, pos: pos.clone() };
        if int_ty == target { return promoted; }
        return Expr::Convert { operand: Box::new(promoted), ty: target, explicit, pos };
    }
    let current = match e.ty() {
        Type::Int(it) => it,
        _ => return e,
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
        assert_eq!(common_int(&I32, &I32), I32);
        assert_eq!(common_int(&I32, &U32), U32);
        assert_eq!(common_int(&U32, &I32), U32);
    }
}
