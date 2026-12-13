//! One copy of a function per context that reaches it (ADR-6FQ4NSHE). Each interrupt
//! handler (`[[dampf::interrupt(irq)]]` / `[[dampf::interrupt(nmi)]]`) is the root of a
//! context with frames of its own, so a function reached from the main code and from a
//! handler cannot be one piece of code. Before Lower runs, every such function is copied:
//! the copy has new `Variable` objects for its parameters and locals (so Lower assigns
//! them fresh frame slots in the copy's context), and its body calls the copy's own
//! context's versions of every helper it references.
//!
//! Direct port of `dampf.check.ContextCopies` (see `ContextCopies.java`). The in-memory
//! shape of the Rust AST differs in two places:
//!
//!  - Locals are shared by `Rc<Variable>` identity rather than by `==` on a `Variable`
//!    object. A HashMap keyed on the `Rc`'s pointer (`Rc::as_ptr`) stands in for Java's
//!    `IdentityHashMap`.
//!  - Calls carry their target by `label: Option<String>` instead of by a `Function`
//!    reference. Rewriting a call means replacing that label with the copy's label.
//!
//! Function execution order in `Program.functions` matches Java: the originals first (in
//! their original order), the copies appended at the end (in the order the contexts are
//! walked: NMI before IRQ, and within each context in the order the handler first
//! reaches each function).

use crate::lower::mir_label;
use dampf_rs::ast::{Expr, Function, Init, InitItem, Interrupt, Kind, Program, Stmt, Variable};
use dampf_rs::source::SourcePos;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// The interrupt contexts of a program, by MIR label (`_on_irq`, `__irq_clamp`). Empty for a
/// program without handlers. Mirror of `dampf.check.ContextCopies.Result.contexts` and of the
/// handlers `dampf.Compiler` collects from it.
#[derive(Clone, Debug, Default)]
pub struct Contexts {
    /// The context of every function an interrupt handler reaches, copies included. The main
    /// code's functions are not in it.
    pub of: HashMap<String, Interrupt>,
    /// Each interrupt's handler.
    pub handlers: BTreeMap<Interrupt, String>,
}

/// Why a program's handlers are refused, at a place in the source. Mirror of the `CompileError`s of
/// `dampf.check.CallGraph.handlers`, with the same messages.
#[derive(Debug, PartialEq)]
pub struct Refused {
    pub pos: SourcePos,
    pub msg: String,
}

/// Run the pass on `prog`, whose program starts at the function `entry`. If the program has no
/// interrupt handler, or no `entry`, `prog` is left untouched and the contexts are empty.
pub fn run(prog: &mut Program, entry: &str) -> Result<Contexts, Refused> {
    let Some(entry_idx) = prog.functions.iter().position(|f| f.name == entry) else {
        return Ok(Contexts::default());
    };
    let calls = build_call_graph(&prog.functions);
    let handlers = find_handlers(&prog.functions, &prog.functions[entry_idx], &calls)?;
    if handlers.is_empty() {
        return Ok(Contexts::default());
    }
    let main_reach = reached(&prog.functions[entry_idx].label, &calls);

    // The context each original function belongs to: the first interrupt that reaches it,
    // or None (= main code). Walk NMI before IRQ to match Java's EnumMap iteration order
    // (NMI comes first in the enum).
    let mut owner: HashMap<String, Interrupt> = HashMap::new();
    let mut reach: BTreeMap<Interrupt, Vec<String>> = BTreeMap::new();
    for kind in [Interrupt::NMI, Interrupt::IRQ] {
        if let Some(h) = handlers.get(&kind) {
            let mine = reached(h, &calls);
            for f in &mine {
                if !main_reach.contains(f) {
                    owner.entry(f.clone()).or_insert(kind);
                }
            }
            reach.insert(kind, mine);
        }
    }

    // Labels already in use — a copy's label gets a `_2`/`_3` suffix if it would collide
    // (matches Java's `unique`). As MIR labels: a C function `_irq_clamp` takes `__irq_clamp`.
    let mut labels: HashSet<String> = HashSet::new();
    for g in &prog.globals { labels.insert(mir_label(&g.label)); }
    for f in &prog.functions {
        labels.insert(mir_label(&f.label));
        for p in &f.params { labels.insert(mir_label(&p.label)); }
        for l in &f.locals { labels.insert(mir_label(&l.label)); }
    }

    // For each context, every reached function's version: the original (when this context
    // is its owner) or a new copy function. Build the copy as a prototype first; bodies
    // are rewritten in the next pass after all versions are known.
    let mut version: BTreeMap<Interrupt, HashMap<String, String>> = BTreeMap::new();
    let mut copy_templates: Vec<CopyTemplate> = Vec::new();
    let mut contexts: HashMap<String, Interrupt> = HashMap::new();
    for (&kind, reach_set) in &reach {
        let mut v: HashMap<String, String> = HashMap::new();
        for orig_label in reach_set {
            // Lookup the original function by label.
            let Some(orig) = prog.functions.iter().find(|f| &f.label == orig_label) else { continue; };
            if owner.get(orig_label).copied() == Some(kind) {
                // This context owns the original: no copy.
                v.insert(orig_label.clone(), orig_label.clone());
                contexts.insert(orig_label.clone(), kind);
            } else {
                let copy_label = unique(format!("__{}_{}", kind.key(), mir_strip(&orig.label)), &mut labels);
                let copy_name = format!("{}@{}", orig.name, kind.key());
                v.insert(orig_label.clone(), copy_label.clone());
                contexts.insert(copy_label.clone(), kind);
                copy_templates.push(CopyTemplate { orig_label: orig_label.clone(), copy_label, copy_name, kind });
            }
        }
        version.insert(kind, v);
    }

    // Now rewrite bodies. For each (orig, copy) pair, duplicate params/locals with new
    // Rc<Variable> nodes, rewrite the body against the copy's variable map and the call
    // version map. For originals owned by an interrupt context, their body is rewritten
    // in place using the context's version map (locals stay the same).
    let mut new_functions: Vec<Function> = Vec::with_capacity(copy_templates.len());
    for tpl in &copy_templates {
        let Some(orig_idx) = prog.functions.iter().position(|f| f.label == tpl.orig_label) else { continue; };
        let (new_params, new_locals, var_map) = duplicate_vars(&prog.functions[orig_idx], tpl.kind, &mut labels);
        let v = &version[&tpl.kind];
        let body = prog.functions[orig_idx].body.as_ref().map(|b| rewrite_stmt(b, &var_map, v));
        new_functions.push(Function {
            name: tpl.copy_name.clone(),
            label: tpl.copy_label.clone(),
            return_type: prog.functions[orig_idx].return_type.clone(),
            param_types: prog.functions[orig_idx].param_types.clone(),
            pos: prog.functions[orig_idx].pos.clone(),
            definition_pos: prog.functions[orig_idx].definition_pos.clone(),
            params: new_params,
            locals: new_locals,
            body,
            interrupt: None,
        });
    }

    // Rewrite originals that belong to an interrupt context (not main). Their calls go to
    // the context's own versions of each helper; their variables stay unchanged (they are
    // the context's own locals).
    for (&kind, reach_set) in &reach {
        for orig_label in reach_set {
            if owner.get(orig_label).copied() != Some(kind) { continue; }
            let v = &version[&kind];
            let empty_vars: HashMap<*const Variable, Rc<Variable>> = HashMap::new();
            if let Some(f) = prog.functions.iter_mut().find(|f| &f.label == orig_label) {
                if let Some(b) = &f.body {
                    let new_body = rewrite_stmt(b, &empty_vars, v);
                    f.body = Some(new_body);
                }
            }
        }
    }

    // Main's own functions — those reachable from the entry — keep their bodies, but
    // their calls to any shared helper must still resolve to the original: no rewrite
    // needed (main's context uses the originals directly).
    prog.functions.extend(new_functions);
    Ok(Contexts {
        of: contexts.into_iter().map(|(label, kind)| (mir_label(&label), kind)).collect(),
        handlers: handlers.into_iter().map(|(kind, label)| (kind, mir_label(&label))).collect(),
    })
}

struct CopyTemplate {
    orig_label: String,
    copy_label: String,
    copy_name: String,
    kind: Interrupt,
}

/// A call: the label of the called function, and where.
struct Edge {
    callee: String,
    pos: SourcePos,
}

/// Every function's direct calls, in the order of `dampf.check.CallGraph`: a statement's own
/// expressions before the statements in it, and a call after the calls in its arguments. The order
/// decides in which order the copies are appended.
fn build_call_graph(functions: &[Function]) -> HashMap<String, Vec<Edge>> {
    let mut g = HashMap::new();
    for f in functions {
        let mut out = Vec::new();
        if let Some(body) = &f.body {
            collect_calls_stmt(body, &mut out);
        }
        g.insert(f.label.clone(), out);
    }
    g
}

fn collect_calls_stmt(s: &Stmt, out: &mut Vec<Edge>) {
    match s {
        Stmt::Block { statements, .. } => for s in statements { collect_calls_stmt(s, out); },
        Stmt::Expr { expr, .. } => collect_calls_expr(expr, out),
        Stmt::Return { value: Some(e), .. } => collect_calls_expr(e, out),
        Stmt::Return { value: None, .. } => {}
        Stmt::If { cond, then, otherwise, .. } => {
            collect_calls_expr(cond, out);
            collect_calls_stmt(then, out);
            if let Some(e) = otherwise { collect_calls_stmt(e, out); }
        }
        Stmt::While { cond, body, .. } | Stmt::DoWhile { body, cond, .. } => {
            collect_calls_expr(cond, out);
            collect_calls_stmt(body, out);
        }
        Stmt::For { init, cond, step, body, .. } => {
            if let Some(c) = cond { collect_calls_expr(c, out); }
            for s in step { collect_calls_expr(s, out); }
            if let Some(i) = init { collect_calls_stmt(i, out); }
            collect_calls_stmt(body, out);
        }
        Stmt::Switch { value, body, .. } => {
            collect_calls_expr(value, out);
            for s in body { collect_calls_stmt(s, out); }
        }
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Case { .. }
        | Stmt::Range { .. } | Stmt::Unreachable { .. } | Stmt::Fallthrough { .. } => {}
    }
}

fn collect_calls_expr(e: &Expr, out: &mut Vec<Edge>) {
    match e {
        Expr::Call { args, label, pos, .. } => {
            for a in args { collect_calls_expr(a, out); }
            if let Some(l) = label {
                out.push(Edge { callee: l.clone(), pos: pos.clone() });
            }
        }
        Expr::Binary { left, right, .. } => { collect_calls_expr(left, out); collect_calls_expr(right, out); }
        Expr::Unary { operand, .. } => collect_calls_expr(operand, out),
        Expr::LogicalNot { operand, .. } => collect_calls_expr(operand, out),
        Expr::Logical { left, right, .. } => { collect_calls_expr(left, out); collect_calls_expr(right, out); }
        Expr::Conditional { cond, then, otherwise, .. } => {
            collect_calls_expr(cond, out); collect_calls_expr(then, out); collect_calls_expr(otherwise, out);
        }
        Expr::Convert { operand, .. } => collect_calls_expr(operand, out),
        Expr::ToEnum { operand, .. } => collect_calls_expr(operand, out),
        Expr::Assign { target, value, .. } => { collect_calls_expr(target, out); collect_calls_expr(value, out); }
        Expr::PostIncDec { target, .. } => collect_calls_expr(target, out),
        Expr::Index { base, index, .. } => { collect_calls_expr(base, out); collect_calls_expr(index, out); }
        Expr::Member { base, .. } => collect_calls_expr(base, out),
        Expr::Deref { pointer, .. } => collect_calls_expr(pointer, out),
        Expr::AddressOf { lvalue, .. } => collect_calls_expr(lvalue, out),
        Expr::Decay { array, .. } => collect_calls_expr(array, out),
        Expr::PointerAdd { pointer, offset, .. } => { collect_calls_expr(pointer, out); collect_calls_expr(offset, out); }
        Expr::Unsupported { operands, .. } => for op in operands { collect_calls_expr(op, out); },
        Expr::LvalueCompoundAssign { target, rhs, .. } => { collect_calls_expr(target, out); collect_calls_expr(rhs, out); }
        Expr::Const { .. } | Expr::EnumConst { .. } | Expr::Var { .. } => {}
    }
}

/// The handler of each interrupt, by label, after the checks that make the contexts well formed:
/// the entry is no handler, an interrupt has at most one, and no C code calls one (ADR-6FM9TXV4).
fn find_handlers(functions: &[Function], entry: &Function, calls: &HashMap<String, Vec<Edge>>) -> Result<BTreeMap<Interrupt, String>, Refused> {
    let refuse = |pos: &SourcePos, msg: String| Err(Refused { pos: pos.clone(), msg });
    if entry.interrupt.is_some() {
        return refuse(&entry.definition_pos,
            format!("the entry function '{}' cannot be an interrupt handler (DAMPF_INTERRUPT)", entry.name));
    }
    let mut handlers: BTreeMap<Interrupt, &Function> = BTreeMap::new();
    for f in functions {
        let Some(kind) = f.interrupt else { continue };
        if let Some(first) = handlers.get(&kind) {
            return refuse(&f.definition_pos, format!("'{}' is a second {} handler; the first is '{}' at {}",
                f.name, kind.name(), first.name, first.definition_pos));
        }
        handlers.insert(kind, f);
    }
    for f in functions {
        for call in &calls[&f.label] {
            if let Some((kind, h)) = handlers.iter().find(|(_, h)| h.label == call.callee) {
                return refuse(&call.pos, format!("'{}' is the {} handler (DAMPF_INTERRUPT): the hardware calls it, C code cannot",
                    h.name, kind.name()));
            }
        }
    }
    Ok(handlers.into_iter().map(|(kind, f)| (kind, f.label.clone())).collect())
}

/// Breadth-first search over the call graph from `root`, returning every function the
/// root reaches (root included), in the order they are first reached. Matches
/// `CallGraph.reached` in Java.
fn reached(root: &str, calls: &HashMap<String, Vec<Edge>>) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut order: Vec<String> = Vec::new();
    let mut q: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    seen.insert(root.to_string());
    order.push(root.to_string());
    q.push_back(root.to_string());
    while let Some(f) = q.pop_front() {
        if let Some(cs) = calls.get(&f) {
            for c in cs {
                if seen.insert(c.callee.clone()) {
                    order.push(c.callee.clone());
                    q.push_back(c.callee.clone());
                }
            }
        }
    }
    order
}

/// Pick a label the program is not already using, by appending `_2`, `_3`, … if the base
/// is taken. The chosen label is reserved in `labels`.
fn unique(base: String, labels: &mut HashSet<String>) -> String {
    if labels.insert(base.clone()) {
        return base;
    }
    let mut i = 2usize;
    loop {
        let candidate = format!("{}_{}", base, i);
        if labels.insert(candidate.clone()) {
            return candidate;
        }
        i += 1;
    }
}

/// `_f_foo` → `foo`, `_l_f__x` → `f__x`, matching `rust_mir::lower::mir_label`'s
/// prefix strip. Used only for building a copy's label: Java puts the context prefix
/// in front of the original label (`"__irq_" + orig_mir_label`), so we must apply the
/// same prefix strip before adding our own. Falls back to stripping a leading `_`.
fn mir_strip(l: &str) -> &str {
    for p in ["_g_", "_f_", "_l_", "_sl_"] {
        if let Some(rest) = l.strip_prefix(p) {
            return rest;
        }
    }
    l.strip_prefix('_').unwrap_or(l)
}

/// Duplicates every parameter and local of `orig` as a new `Rc<Variable>` with a label
/// prefixed `__<kind>_…` (uniqued). Globals and static locals are shared across contexts
/// and are not touched by this function; see `rewrite_expr` for the Expr::Var case.
fn duplicate_vars(
    orig: &Function,
    kind: Interrupt,
    labels: &mut HashSet<String>,
) -> (Vec<Rc<Variable>>, Vec<Rc<Variable>>, HashMap<*const Variable, Rc<Variable>>) {
    let mut map: HashMap<*const Variable, Rc<Variable>> = HashMap::new();
    let params: Vec<Rc<Variable>> = orig.params.iter().map(|p| copy_var(p, kind, labels, &mut map)).collect();
    let locals: Vec<Rc<Variable>> = orig.locals.iter().map(|v| copy_var(v, kind, labels, &mut map)).collect();
    (params, locals, map)
}

fn copy_var(
    v: &Rc<Variable>,
    kind: Interrupt,
    labels: &mut HashSet<String>,
    map: &mut HashMap<*const Variable, Rc<Variable>>,
) -> Rc<Variable> {
    let base = format!("__{}_{}", kind.key(), mir_strip(&v.label));
    let label = unique(base, labels);
    let n = Rc::new(Variable {
        name: v.name.clone(),
        label,
        ty: v.ty.clone(),
        kind: v.kind,
        pos: v.pos.clone(),
        read_only: v.read_only,
        const_value: v.const_value,
    });
    map.insert(Rc::as_ptr(v), n.clone());
    n
}

/// A body rewritten for one context: references to copied locals/params go to the new
/// `Rc<Variable>` nodes, direct calls go to the context's version of the callee.
fn rewrite_stmt(
    s: &Stmt,
    vars: &HashMap<*const Variable, Rc<Variable>>,
    calls: &HashMap<String, String>,
) -> Stmt {
    match s {
        Stmt::Block { statements, pos, end } => Stmt::Block {
            statements: statements.iter().map(|s| rewrite_stmt(s, vars, calls)).collect(),
            pos: pos.clone(), end: end.clone(),
        },
        Stmt::Expr { expr, pos } => Stmt::Expr { expr: rewrite_expr(expr, vars, calls), pos: pos.clone() },
        Stmt::Return { value, pos } => Stmt::Return {
            value: value.as_ref().map(|e| rewrite_expr(e, vars, calls)),
            pos: pos.clone(),
        },
        Stmt::If { cond, then, otherwise, pos } => Stmt::If {
            cond: rewrite_expr(cond, vars, calls),
            then: Box::new(rewrite_stmt(then, vars, calls)),
            otherwise: otherwise.as_ref().map(|e| Box::new(rewrite_stmt(e, vars, calls))),
            pos: pos.clone(),
        },
        Stmt::While { cond, body, pos } => Stmt::While {
            cond: rewrite_expr(cond, vars, calls),
            body: Box::new(rewrite_stmt(body, vars, calls)),
            pos: pos.clone(),
        },
        Stmt::DoWhile { body, cond, pos } => Stmt::DoWhile {
            body: Box::new(rewrite_stmt(body, vars, calls)),
            cond: rewrite_expr(cond, vars, calls),
            pos: pos.clone(),
        },
        Stmt::For { init, cond, step, body, pos } => Stmt::For {
            init: init.as_ref().map(|i| Box::new(rewrite_stmt(i, vars, calls))),
            cond: cond.as_ref().map(|c| rewrite_expr(c, vars, calls)),
            step: step.iter().map(|e| rewrite_expr(e, vars, calls)).collect(),
            body: Box::new(rewrite_stmt(body, vars, calls)),
            pos: pos.clone(),
        },
        Stmt::Switch { value, body, pos } => Stmt::Switch {
            value: rewrite_expr(value, vars, calls),
            body: body.iter().map(|s| rewrite_stmt(s, vars, calls)).collect(),
            pos: pos.clone(),
        },
        Stmt::Break { pos } => Stmt::Break { pos: pos.clone() },
        Stmt::Continue { pos } => Stmt::Continue { pos: pos.clone() },
        Stmt::Case { value, pos } => Stmt::Case { value: *value, pos: pos.clone() },
        Stmt::Range { var, lo, hi, pos } => Stmt::Range {
            var: var.as_ref().map(|v| vars.get(&Rc::as_ptr(v)).cloned().unwrap_or_else(|| v.clone())),
            lo: *lo, hi: *hi, pos: pos.clone(),
        },
        Stmt::Unreachable { pos } => Stmt::Unreachable { pos: pos.clone() },
        Stmt::Fallthrough { pos } => Stmt::Fallthrough { pos: pos.clone() },
    }
}

fn rewrite_expr(
    e: &Expr,
    vars: &HashMap<*const Variable, Rc<Variable>>,
    calls: &HashMap<String, String>,
) -> Expr {
    match e {
        Expr::Const { .. } | Expr::EnumConst { .. } => e.clone(),
        Expr::Var { var, pos } => {
            // Only locals/params are in `vars`; globals and static locals are shared.
            if matches!(var.kind, Kind::Global | Kind::StaticLocal) {
                return Expr::Var { var: var.clone(), pos: pos.clone() };
            }
            let v = vars.get(&Rc::as_ptr(var)).cloned().unwrap_or_else(|| var.clone());
            Expr::Var { var: v, pos: pos.clone() }
        }
        Expr::Binary { op, left, right, ty, pos } => Expr::Binary {
            op: *op,
            left: Box::new(rewrite_expr(left, vars, calls)),
            right: Box::new(rewrite_expr(right, vars, calls)),
            ty: ty.clone(), pos: pos.clone(),
        },
        Expr::Unary { op, operand, ty, pos } => Expr::Unary {
            op: *op, operand: Box::new(rewrite_expr(operand, vars, calls)),
            ty: ty.clone(), pos: pos.clone(),
        },
        Expr::LogicalNot { operand, pos } => Expr::LogicalNot {
            operand: Box::new(rewrite_expr(operand, vars, calls)), pos: pos.clone(),
        },
        Expr::Logical { and, left, right, pos } => Expr::Logical {
            and: *and,
            left: Box::new(rewrite_expr(left, vars, calls)),
            right: Box::new(rewrite_expr(right, vars, calls)),
            pos: pos.clone(),
        },
        Expr::Conditional { cond, then, otherwise, ty, pos } => Expr::Conditional {
            cond: Box::new(rewrite_expr(cond, vars, calls)),
            then: Box::new(rewrite_expr(then, vars, calls)),
            otherwise: Box::new(rewrite_expr(otherwise, vars, calls)),
            ty: ty.clone(), pos: pos.clone(),
        },
        Expr::Convert { operand, ty, explicit, pos } => Expr::Convert {
            operand: Box::new(rewrite_expr(operand, vars, calls)),
            ty: ty.clone(), explicit: *explicit, pos: pos.clone(),
        },
        Expr::ToEnum { operand, display, signed_values, pos } => Expr::ToEnum {
            operand: Box::new(rewrite_expr(operand, vars, calls)),
            display: display.clone(), signed_values: *signed_values, pos: pos.clone(),
        },
        Expr::Assign { target, value, pos } => Expr::Assign {
            target: Box::new(rewrite_expr(target, vars, calls)),
            value: Box::new(rewrite_expr(value, vars, calls)),
            pos: pos.clone(),
        },
        Expr::PostIncDec { target, increment, step, pos } => Expr::PostIncDec {
            target: Box::new(rewrite_expr(target, vars, calls)),
            increment: *increment, step: *step, pos: pos.clone(),
        },
        Expr::Call { callee, args, label, param_types, ty, pos } => {
            let new_label = label.as_ref().and_then(|l| calls.get(l).cloned()).or_else(|| label.clone());
            Expr::Call {
                callee: Box::new(rewrite_expr(callee, vars, calls)),
                args: args.iter().map(|a| rewrite_expr(a, vars, calls)).collect(),
                label: new_label,
                param_types: param_types.clone(),
                ty: ty.clone(),
                pos: pos.clone(),
            }
        }
        Expr::Index { base, index, ty, pos } => Expr::Index {
            base: Box::new(rewrite_expr(base, vars, calls)),
            index: Box::new(rewrite_expr(index, vars, calls)),
            ty: ty.clone(), pos: pos.clone(),
        },
        Expr::Member { base, field, ty, pos } => Expr::Member {
            base: Box::new(rewrite_expr(base, vars, calls)),
            field: field.clone(), ty: ty.clone(), pos: pos.clone(),
        },
        Expr::Deref { pointer, ty, pos } => Expr::Deref {
            pointer: Box::new(rewrite_expr(pointer, vars, calls)),
            ty: ty.clone(), pos: pos.clone(),
        },
        Expr::AddressOf { lvalue, ty, pos } => Expr::AddressOf {
            lvalue: Box::new(rewrite_expr(lvalue, vars, calls)),
            ty: ty.clone(), pos: pos.clone(),
        },
        Expr::Decay { array, ty, pos } => Expr::Decay {
            array: Box::new(rewrite_expr(array, vars, calls)),
            ty: ty.clone(), pos: pos.clone(),
        },
        Expr::PointerAdd { pointer, offset, subtract, ty, pos } => Expr::PointerAdd {
            pointer: Box::new(rewrite_expr(pointer, vars, calls)),
            offset: Box::new(rewrite_expr(offset, vars, calls)),
            subtract: *subtract, ty: ty.clone(), pos: pos.clone(),
        },
        Expr::Unsupported { name, ty, pos, side_effects, const_value, operands, label } => Expr::Unsupported {
            name,
            ty: ty.clone(),
            pos: pos.clone(),
            side_effects: *side_effects,
            const_value: *const_value,
            operands: operands.iter().map(|o| rewrite_expr(o, vars, calls)).collect(),
            label: label.clone(),
        },
        Expr::LvalueCompoundAssign { target, op, rhs, pos } => Expr::LvalueCompoundAssign {
            target: Box::new(rewrite_expr(target, vars, calls)),
            op: *op,
            rhs: Box::new(rewrite_expr(rhs, vars, calls)),
            pos: pos.clone(),
        },
    }
}

// Silence unused-import warnings for `Init`/`InitItem`: they're part of the AST but this
// pass does not rewrite initialisers (they live on globals, which are shared).
#[allow(dead_code)]
fn _init_unused(_a: Init, _b: InitItem) {}
