//! Indent-based textual dump of the typed AST. Designed so the Java side can emit the exact
//! same text and a byte-for-byte diff catches a missing conversion, a wrong operator type or
//! a differently placed promotion.
//!
//! No positions, no labels, no addresses — only the shape and the types.

use crate::ast::*;
use std::fmt::Write;

pub fn dump(program: &Program) -> String {
    let mut s = String::new();
    writeln!(s, "Program").unwrap();
    writeln!(s, "  Globals:").unwrap();
    let init_map: std::collections::HashMap<&str, &Init> = program.initial_values.iter()
        .map(|(v, init)| (v.label.as_str(), init)).collect();
    for v in &program.globals {
        // Match `AstDump.java`: only when the Init has exactly one Item does the line carry
        // `= <value>`. Arrays, structs and strings produce several items and dump as the type
        // alone; a global without an Init entry is zero-filled and also dumps type alone.
        match init_map.get(v.label.as_str()) {
            Some(init) if init.items.len() == 1 =>
                writeln!(s, "    {}: {} = {}", v.name, type_name(&v.ty), init.items[0].value).unwrap(),
            _ => writeln!(s, "    {}: {}", v.name, type_name(&v.ty)).unwrap(),
        }
    }
    writeln!(s, "  Functions:").unwrap();
    for f in &program.functions {
        writeln!(s, "    {}() -> {}", f.name, type_name(&f.return_type)).unwrap();
        if let Some(body) = &f.body {
            dump_stmt(&mut s, body, 3);
        }
    }
    s
}

fn indent(s: &mut String, level: usize) {
    for _ in 0..level { s.push_str("  "); }
}

fn type_name(t: &Type) -> String {
    t.name()
}

fn dump_stmt(s: &mut String, stmt: &Stmt, lvl: usize) {
    match stmt {
        Stmt::Block { statements, .. } => {
            indent(s, lvl); s.push_str("Block\n");
            for st in statements { dump_stmt(s, st, lvl + 1); }
        }
        Stmt::Expr { expr, .. } => {
            indent(s, lvl); s.push_str("Expr\n");
            dump_expr(s, expr, lvl + 1);
        }
        Stmt::Return { value, .. } => {
            indent(s, lvl); s.push_str("Return\n");
            if let Some(v) = value { dump_expr(s, v, lvl + 1); }
        }
        Stmt::If { cond, then, otherwise, .. } => {
            indent(s, lvl); s.push_str("If\n");
            dump_expr(s, cond, lvl + 1);
            dump_stmt(s, then, lvl + 1);
            if let Some(o) = otherwise { dump_stmt(s, o, lvl + 1); }
        }
        Stmt::While { cond, body, .. } => {
            indent(s, lvl); s.push_str("While\n");
            dump_expr(s, cond, lvl + 1);
            dump_stmt(s, body, lvl + 1);
        }
        Stmt::DoWhile { body, cond, .. } => {
            indent(s, lvl); s.push_str("DoWhile\n");
            dump_stmt(s, body, lvl + 1);
            dump_expr(s, cond, lvl + 1);
        }
        Stmt::For { init, cond, step, body, .. } => {
            indent(s, lvl); s.push_str("For\n");
            if let Some(i) = init { dump_stmt(s, i, lvl + 1); }
            if let Some(c) = cond { dump_expr(s, c, lvl + 1); }
            for st in step { dump_expr(s, st, lvl + 1); }
            dump_stmt(s, body, lvl + 1);
        }
        Stmt::Break { .. } => { indent(s, lvl); s.push_str("Break\n"); }
        Stmt::Continue { .. } => { indent(s, lvl); s.push_str("Continue\n"); }
        Stmt::Switch { .. } => { indent(s, lvl); s.push_str("UNSUPPORTED Stmt: Switch\n"); }
        Stmt::Case { value, .. } => {
            indent(s, lvl);
            // Java's `getClass().getSimpleName()` is just "Case" for both the labelled and
            // default cases — matches the existing Rust behaviour before this grew.
            s.push_str("UNSUPPORTED Stmt: Case\n");
            let _ = value;
        }
        Stmt::Range { .. } => { indent(s, lvl); s.push_str("UNSUPPORTED Stmt: Range\n"); }
        Stmt::Unreachable { .. } => { indent(s, lvl); s.push_str("UNSUPPORTED Stmt: Unreachable\n"); }
        Stmt::Fallthrough { .. } => { indent(s, lvl); s.push_str("UNSUPPORTED Stmt: Fallthrough\n"); }
    }
}

fn dump_expr(s: &mut String, expr: &Expr, lvl: usize) {
    indent(s, lvl);
    match expr {
        Expr::Const { value, ty, .. } => {
            s.push_str(&format!("Const {} : {}\n", value, ty.name()));
        }
        Expr::EnumConst { value, display, .. } => {
            s.push_str(&format!("Const {} : {}\n", value, shown(display)));
        }
        Expr::Var { var, .. } => {
            s.push_str(&format!("Var {} : {}\n", var.name, type_name(&var.ty)));
        }
        Expr::Binary { op, left, right, ty, .. } => {
            s.push_str(&format!("Binary {} : {}\n", op.symbol(), ty.name()));
            dump_expr(s, left, lvl + 1);
            dump_expr(s, right, lvl + 1);
        }
        Expr::Unary { op, operand, ty, .. } => {
            s.push_str(&format!("Unary {} : {}\n", op.symbol(), ty.name()));
            dump_expr(s, operand, lvl + 1);
        }
        Expr::LogicalNot { operand, .. } => {
            s.push_str("LogicalNot : int32_t\n");
            dump_expr(s, operand, lvl + 1);
        }
        Expr::Logical { and, left, right, .. } => {
            s.push_str(&format!("Logical {} : int32_t\n", if *and { "&&" } else { "||" }));
            dump_expr(s, left, lvl + 1);
            dump_expr(s, right, lvl + 1);
        }
        Expr::Conditional { cond, then, otherwise, ty, .. } => {
            s.push_str(&format!("Conditional : {}\n", type_name(ty)));
            dump_expr(s, cond, lvl + 1);
            dump_expr(s, then, lvl + 1);
            dump_expr(s, otherwise, lvl + 1);
        }
        Expr::Convert { operand, ty, explicit, .. } => {
            s.push_str(&format!("Convert{} to {}\n", if *explicit { " (cast)" } else { "" }, ty.name()));
            dump_expr(s, operand, lvl + 1);
        }
        Expr::ToEnum { operand, display, .. } => {
            s.push_str(&format!("Convert to {}\n", shown(display)));
            dump_expr(s, operand, lvl + 1);
        }
        Expr::Assign { target, value, .. } => {
            s.push_str("Assign\n");
            dump_expr(s, target, lvl + 1);
            dump_expr(s, value, lvl + 1);
        }
        Expr::PostIncDec { target, increment, .. } => {
            s.push_str(&format!("Post{}\n", if *increment { "Inc" } else { "Dec" }));
            dump_expr(s, target, lvl + 1);
        }
        Expr::Call { .. } => {
            // Matches AstDump.java's default case: just the line, no indented children.
            s.push_str("UNSUPPORTED Expr: Call\n");
        }
        Expr::Index { .. } => { s.push_str("UNSUPPORTED Expr: Index\n"); }
        Expr::Member { .. } => { s.push_str("UNSUPPORTED Expr: Member\n"); }
        Expr::Deref { .. } => { s.push_str("UNSUPPORTED Expr: Deref\n"); }
        Expr::AddressOf { .. } => { s.push_str("UNSUPPORTED Expr: AddressOf\n"); }
        Expr::Decay { .. } => { s.push_str("UNSUPPORTED Expr: Decay\n"); }
        Expr::PointerAdd { .. } => { s.push_str("UNSUPPORTED Expr: PointerAdd\n"); }
        Expr::Unsupported { name, .. } => {
            s.push_str("UNSUPPORTED Expr: ");
            s.push_str(name);
            s.push('\n');
        }
        // Should be rewritten into a Stmt::Block by the statement handler before dump.
        // If one leaks through (compound assign used in expression context), fall back to
        // a one-line placeholder so the dump is still readable.
        Expr::LvalueCompoundAssign { .. } => {
            s.push_str("UNSUPPORTED Expr: LvalueCompoundAssign\n");
        }
    }
}
