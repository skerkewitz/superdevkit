//! The call graph of a program. It is complete, because there are no function pointers, and it must
//! be free of cycles: static frames (every local at a fixed address) are only correct without
//! recursion. Port of the first half of `dampf.check.CallGraph`.

use std::collections::{HashMap, HashSet};

use crate::ast::{Expr, Function, Program, Stmt};
use crate::source::SourcePos;

/// A call: the label of the called function, and where.
pub struct Edge {
    pub callee: String,
    pub pos: SourcePos,
}

/// Every function's direct calls, in the order of `dampf.check.CallGraph`, which is that of
/// [`each_expression`]. It decides in which order the copies are appended.
pub fn graph(functions: &[Function]) -> HashMap<String, Vec<Edge>> {
    let mut g = HashMap::new();
    for f in functions {
        let mut out = Vec::new();
        if let Some(body) = &f.body {
            each_expression(body, &mut |e| if let Expr::Call { label: Some(l), pos, .. } = e {
                out.push(Edge { callee: l.clone(), pos: pos.clone() });
            });
        }
        g.insert(f.label.clone(), out);
    }
    g
}

/// Calls `visit` with every expression in a statement: a statement's own expressions before the
/// statements in it, and an expression after those it is made of.
pub fn each_expression(s: &Stmt, visit: &mut dyn FnMut(&Expr)) {
    match s {
        Stmt::Block { statements, .. } => for s in statements { each_expression(s, visit); },
        Stmt::Expr { expr, .. } => expression(expr, visit),
        Stmt::Return { value: Some(e), .. } => expression(e, visit),
        Stmt::Return { value: None, .. } => {}
        Stmt::If { cond, then, otherwise, .. } => {
            expression(cond, visit);
            each_expression(then, visit);
            if let Some(e) = otherwise { each_expression(e, visit); }
        }
        Stmt::While { cond, body, .. } | Stmt::DoWhile { body, cond, .. } => {
            expression(cond, visit);
            each_expression(body, visit);
        }
        Stmt::For { init, cond, step, body, .. } => {
            if let Some(c) = cond { expression(c, visit); }
            for s in step { expression(s, visit); }
            if let Some(i) = init { each_expression(i, visit); }
            each_expression(body, visit);
        }
        Stmt::Switch { value, body, .. } => {
            expression(value, visit);
            for s in body { each_expression(s, visit); }
        }
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Case { .. }
        | Stmt::Range { .. } | Stmt::Unreachable { .. } | Stmt::Fallthrough { .. } => {}
    }
}

fn expression(e: &Expr, visit: &mut dyn FnMut(&Expr)) {
    match e {
        Expr::Call { args, .. } => for a in args { expression(a, visit); },
        Expr::Binary { left, right, .. } => { expression(left, visit); expression(right, visit); }
        Expr::Unary { operand, .. } => expression(operand, visit),
        Expr::LogicalNot { operand, .. } => expression(operand, visit),
        Expr::Logical { left, right, .. } => { expression(left, visit); expression(right, visit); }
        Expr::Conditional { cond, then, otherwise, .. } => {
            expression(cond, visit); expression(then, visit); expression(otherwise, visit);
        }
        Expr::Convert { operand, .. } => expression(operand, visit),
        Expr::ToEnum { operand, .. } => expression(operand, visit),
        Expr::Assign { target, value, .. } => { expression(target, visit); expression(value, visit); }
        Expr::PostIncDec { target, .. } => expression(target, visit),
        Expr::Index { base, index, .. } => { expression(base, visit); expression(index, visit); }
        Expr::Member { base, .. } => expression(base, visit),
        Expr::Deref { pointer, .. } => expression(pointer, visit),
        Expr::AddressOf { lvalue, .. } => expression(lvalue, visit),
        Expr::Decay { array, .. } => expression(array, visit),
        Expr::PointerAdd { pointer, offset, .. } => { expression(pointer, visit); expression(offset, visit); }
        Expr::Unsupported { operands, .. } => for op in operands { expression(op, visit); },
        Expr::LvalueCompoundAssign { target, rhs, .. } => { expression(target, visit); expression(rhs, visit); }
        Expr::Const { .. } | Expr::EnumConst { .. } | Expr::Var { .. } => {}
    }
    visit(e);
}

/// An error that names the cycle, e.g. `update_bubble → pop_chain → update_bubble`, at the call
/// that closes it.
pub fn check_no_recursion(program: &Program) -> Result<(), (SourcePos, String)> {
    let mut search = Search {
        calls: graph(&program.functions),
        names: program.functions.iter().map(|f| (f.label.as_str(), f.name.as_str())).collect(),
        done: HashSet::new(),
    };
    program.functions.iter().try_for_each(|f| search.visit(&f.label, &mut Vec::new()))
}

struct Search<'a> {
    calls: HashMap<String, Vec<Edge>>,
    names: HashMap<&'a str, &'a str>,
    done: HashSet<String>,
}

impl Search<'_> {
    fn visit(&mut self, f: &str, path: &mut Vec<String>) -> Result<(), (SourcePos, String)> {
        if self.done.contains(f) {
            return Ok(());
        }
        path.push(f.to_string());
        for Edge { callee, pos } in self.calls.remove(f).unwrap_or_default() {
            if let Some(start) = path.iter().position(|p| *p == callee) {
                let cycle: Vec<&str> = path[start..].iter().chain([&callee]).map(|l| self.names[l.as_str()]).collect();
                return Err((pos, format!("recursion is not supported: {}", cycle.join(" → "))));
            }
            self.visit(&callee, path)?;
        }
        path.pop();
        self.done.insert(f.to_string());
        Ok(())
    }
}
