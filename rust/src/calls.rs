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

/// Every function's direct calls, in the order of `dampf.check.CallGraph`: a statement's own
/// expressions before the statements in it, and a call after the calls in its arguments. The order
/// decides in which order the copies are appended.
pub fn graph(functions: &[Function]) -> HashMap<String, Vec<Edge>> {
    let mut g = HashMap::new();
    for f in functions {
        let mut out = Vec::new();
        if let Some(body) = &f.body {
            statement(body, &mut out);
        }
        g.insert(f.label.clone(), out);
    }
    g
}

fn statement(s: &Stmt, out: &mut Vec<Edge>) {
    match s {
        Stmt::Block { statements, .. } => for s in statements { statement(s, out); },
        Stmt::Expr { expr, .. } => expression(expr, out),
        Stmt::Return { value: Some(e), .. } => expression(e, out),
        Stmt::Return { value: None, .. } => {}
        Stmt::If { cond, then, otherwise, .. } => {
            expression(cond, out);
            statement(then, out);
            if let Some(e) = otherwise { statement(e, out); }
        }
        Stmt::While { cond, body, .. } | Stmt::DoWhile { body, cond, .. } => {
            expression(cond, out);
            statement(body, out);
        }
        Stmt::For { init, cond, step, body, .. } => {
            if let Some(c) = cond { expression(c, out); }
            for s in step { expression(s, out); }
            if let Some(i) = init { statement(i, out); }
            statement(body, out);
        }
        Stmt::Switch { value, body, .. } => {
            expression(value, out);
            for s in body { statement(s, out); }
        }
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Case { .. }
        | Stmt::Range { .. } | Stmt::Unreachable { .. } | Stmt::Fallthrough { .. } => {}
    }
}

fn expression(e: &Expr, out: &mut Vec<Edge>) {
    match e {
        Expr::Call { args, label, pos, .. } => {
            for a in args { expression(a, out); }
            if let Some(l) = label {
                out.push(Edge { callee: l.clone(), pos: pos.clone() });
            }
        }
        Expr::Binary { left, right, .. } => { expression(left, out); expression(right, out); }
        Expr::Unary { operand, .. } => expression(operand, out),
        Expr::LogicalNot { operand, .. } => expression(operand, out),
        Expr::Logical { left, right, .. } => { expression(left, out); expression(right, out); }
        Expr::Conditional { cond, then, otherwise, .. } => {
            expression(cond, out); expression(then, out); expression(otherwise, out);
        }
        Expr::Convert { operand, .. } => expression(operand, out),
        Expr::ToEnum { operand, .. } => expression(operand, out),
        Expr::Assign { target, value, .. } => { expression(target, out); expression(value, out); }
        Expr::PostIncDec { target, .. } => expression(target, out),
        Expr::Index { base, index, .. } => { expression(base, out); expression(index, out); }
        Expr::Member { base, .. } => expression(base, out),
        Expr::Deref { pointer, .. } => expression(pointer, out),
        Expr::AddressOf { lvalue, .. } => expression(lvalue, out),
        Expr::Decay { array, .. } => expression(array, out),
        Expr::PointerAdd { pointer, offset, .. } => { expression(pointer, out); expression(offset, out); }
        Expr::Unsupported { operands, .. } => for op in operands { expression(op, out); },
        Expr::LvalueCompoundAssign { target, rhs, .. } => { expression(target, out); expression(rhs, out); }
        Expr::Const { .. } | Expr::EnumConst { .. } | Expr::Var { .. } => {}
    }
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
