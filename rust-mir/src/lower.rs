//! AST → MIR lowering. Direct port of `dampf.mir.Lower` for the subset the spike's frontend
//! produces (integer arithmetic, control flow, scalar globals; no pointers/arrays/structs/calls).
//!
//! SSA built on the fly with Braun et al.'s algorithm ("Simple and Efficient Construction of
//! Static Single Assignment Form", CC 2013). The Java `Lower` uses object identity; the Rust
//! port uses `*const Variable` pointers (every variable is in an `Rc<Variable>` so the address
//! is stable) as the identity key.

use crate::mir::*;
use dampf_rs::ast::{self as a, Expr, Stmt, Type};
use dampf_rs::source::SourcePos;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

type VarKey = *const a::Variable;

fn key(v: &Rc<a::Variable>) -> VarKey { Rc::as_ptr(v) }

pub fn lower(program: &a::Program) -> Module {
    let mut module = Module::default();

    // Globals: translate the AST's initial scalar values to a Datum list.
    for v in &program.globals {
        // Slice-2 covers scalar integer globals only. Pointer/array/struct/enum globals fall
        // outside what Lower can produce yet; panic here so prepare() in main.rs turns the
        // whole file into a skip (exit 2), matching what Java's MirGlobals does on entry.
        if !matches!(&v.ty, Type::Int(_) | Type::Void) {
            panic!("global {} has non-scalar type {} (slice-2 scope)", v.label, v.ty.name());
        }
        let size = type_size(&v.ty) as i32;
        let mut init = Vec::new();
        for (var, init_data) in &program.initial_values {
            if !Rc::ptr_eq(var, v) { continue; }
            // Slice-2 lowering reads scalar-integer globals only. The frontend now carries
            // a full `Init` tree (array / struct / string / address), but the type panic
            // above keeps this loop on the scalar path: at most one number item.
            for item in &init_data.items {
                if item.address.is_some() { continue; }
                init.push(Datum {
                    offset: item.offset, size: item.size, value: item.value, symbol: None,
                });
            }
        }
        module.globals.push(Global {
            symbol: mir_label(&v.label),
            size,
            init,
            read_only: v.read_only,
        });
    }

    for f in &program.functions {
        if f.body.is_some() {
            let mf = lower_function(f);
            module.push_function(mf);
        }
    }
    module
}

/// Translates a dampf-rs AST label (`_g_name`, `_f_name`, …) to the label Java dampf prints in
/// MIR (`_name`). Java's AstBuilder does `uniqueLabel("_" + name)` for every kind of definition;
/// dampf-rs uses different prefixes per kind because its AST dump keys off kind, not label.
/// Slice-2 only encounters `_g_` and `_f_`; other prefixes stay as-is until later slices port
/// the AST shapes that produce them.
pub fn mir_label(l: &str) -> String {
    for p in ["_g_", "_f_", "_l_", "_sl_"] {
        if let Some(rest) = l.strip_prefix(p) {
            return format!("_{rest}");
        }
    }
    l.to_string()
}

fn type_size(t: &Type) -> u32 {
    match t {
        Type::Void => 0,
        Type::Int(it) => (it.bits as u32) / 8,
        _ => panic!("type_size: {} (slice-2 scope)", t.name()),
    }
}

fn mtype_of(t: &Type) -> MType {
    match t {
        Type::Void => MType::Void,
        Type::Int(it) => mtype_of_int(it),
        _ => panic!("mtype_of: {} (slice-2 scope)", t.name()),
    }
}

fn mtype_of_int(it: &a::IntType) -> MType {
    match it.bits {
        8 => MType::I8,
        16 => MType::I16,
        32 => MType::I32,
        b => panic!("no MIR type for {}-bit int", b),
    }
}

struct Lowerer {
    mf: Function,
    cur: BlockId,
    slot_of: HashMap<VarKey, SlotId>,
    ssa: HashSet<VarKey>,
    /// defs[var][block] = latest SSA value for that variable in that block
    defs: HashMap<VarKey, HashMap<BlockId, Value>>,
    sealed: HashSet<BlockId>,
    /// Incomplete phis per unsealed block: variable → provisional Phi instruction id.
    incomplete: HashMap<BlockId, Vec<(VarKey, InstrId)>>,
    /// Phis replaced by trivial values, so we can resolve chains.
    replaced_phis: HashMap<InstrId, Value>,
    /// break/continue stack: (break_to, continue_to) per enclosing loop/switch.
    targets: Vec<(BlockId, Option<BlockId>)>,
    /// Map from Variable pointer back to Rc<Variable> so we can read its type.
    var_rc: HashMap<VarKey, Rc<a::Variable>>,
}

fn lower_function(f: &a::Function) -> Function {
    let mut mf = Function::new(mir_label(&f.label), mtype_of(&f.return_type), Some(f.pos.clone()));
    let entry = mf.new_block(Some("entry"));
    assert_eq!(entry, BlockId(0));

    let mut l = Lowerer {
        mf,
        cur: entry,
        slot_of: HashMap::new(),
        ssa: HashSet::new(),
        defs: HashMap::new(),
        sealed: HashSet::new(),
        incomplete: HashMap::new(),
        replaced_phis: HashMap::new(),
        targets: Vec::new(),
        var_rc: HashMap::new(),
    };

    l.seal(entry);

    // Classify params and locals.
    for p in &f.params {
        l.var_rc.insert(key(p), p.clone());
        if is_scalar(&p.ty) {
            l.ssa.insert(key(p));
        } else {
            let s = l.mf.add_slot(mir_label(&p.label), type_size(&p.ty) as i32);
            l.slot_of.insert(key(p), s);
        }
        let param_id = l.mf.add_param(p.name.clone(), mtype_of(&p.ty));
        if l.ssa.contains(&key(p)) {
            let v = Value::Param(param_id);
            l.write(key(p), l.cur, v);
        } else {
            let slot = l.slot_of[&key(p)];
            let instr = Instr {
                op: Op::Store { is_volatile: false },
                ty: MType::Void,
                ops: vec![Value::SlotAddr(slot), Value::Param(param_id)],
                pos: p.pos.clone(),
                block: None,
            };
            l.mf.add(l.cur, instr);
        }
    }
    for v in &f.locals {
        l.var_rc.insert(key(v), v.clone());
        if is_scalar(&v.ty) {
            l.ssa.insert(key(v));
        } else {
            let s = l.mf.add_slot(mir_label(&v.label), type_size(&v.ty) as i32);
            l.slot_of.insert(key(v), s);
        }
    }

    // Walk the body.
    let body = f.body.as_ref().expect("lower_function called on a declaration");
    l.statement(body);

    // If control falls off the end of the body, add an implicit return.
    if !l.mf.is_terminated(l.cur) {
        let end_pos = match body {
            Stmt::Block { end, .. } => end.clone(),
            _ => f.pos.clone(),
        };
        let r = if l.mf.result == MType::Void {
            Instr { op: Op::Ret, ty: MType::Void, ops: vec![], pos: end_pos, block: None }
        } else {
            let t = l.mf.result;
            Instr { op: Op::Ret, ty: MType::Void, ops: vec![Value::Undef(t)], pos: end_pos, block: None }
        };
        l.mf.add(l.cur, r);
    }

    l.remove_unreachable();
    l.mf
}

fn is_scalar(t: &Type) -> bool {
    matches!(t, Type::Int(_))
}

impl Lowerer {
    // -------- SSA construction --------

    fn write(&mut self, v: VarKey, b: BlockId, value: Value) {
        self.defs.entry(v).or_default().insert(b, value);
    }

    fn read(&mut self, v: VarKey, b: BlockId) -> Value {
        if let Some(m) = self.defs.get(&v) {
            if let Some(val) = m.get(&b) { return val.clone(); }
        }
        self.read_recursive(v, b)
    }

    fn read_recursive(&mut self, v: VarKey, b: BlockId) -> Value {
        let t = {
            let var = self.var_rc.get(&v).expect("unknown variable");
            mtype_of(&var.ty)
        };
        let pos = self.var_rc[&v].pos.clone();
        if !self.sealed.contains(&b) {
            // Provisional phi.
            let phi = Instr { op: Op::Phi { from: vec![] }, ty: t, ops: vec![], pos, block: None };
            let phi_id = self.mf.add(b, phi);
            self.incomplete.entry(b).or_default().push((v, phi_id));
            let val = Value::Instr(phi_id);
            self.write(v, b, val.clone());
            val
        } else if self.mf.blocks[b.0].preds.is_empty() {
            Value::Undef(t)
        } else if self.mf.blocks[b.0].preds.len() == 1 {
            let only = self.mf.blocks[b.0].preds[0];
            let val = self.read(v, only);
            self.write(v, b, val.clone());
            val
        } else {
            let phi = Instr { op: Op::Phi { from: vec![] }, ty: t, ops: vec![], pos, block: None };
            let phi_id = self.mf.add(b, phi);
            let placeholder = Value::Instr(phi_id);
            self.write(v, b, placeholder.clone());
            self.add_phi_operands(v, phi_id)
        }
    }

    fn add_phi_operands(&mut self, v: VarKey, phi_id: InstrId) -> Value {
        let preds = {
            let b = self.mf.nodes[phi_id.0].block.expect("phi not in a block");
            self.mf.blocks[b.0].preds.clone()
        };
        for pred in &preds {
            let operand = self.read(v, *pred);
            if let Op::Phi { from } = &mut self.mf.nodes[phi_id.0].op {
                from.push(*pred);
            }
            self.mf.nodes[phi_id.0].ops.push(operand);
        }
        self.try_remove_trivial_phi(phi_id)
    }

    fn try_remove_trivial_phi(&mut self, phi_id: InstrId) -> Value {
        let mut same: Option<Value> = None;
        for op in self.mf.nodes[phi_id.0].ops.clone() {
            if let Value::Instr(other) = &op { if *other == phi_id { continue; } }
            if let Some(s) = &same {
                if !value_eq(s, &op) {
                    return Value::Instr(phi_id);
                }
                continue;
            }
            same = Some(op);
        }
        let replacement = same.unwrap_or_else(|| Value::Undef(self.mf.nodes[phi_id.0].ty));

        // Find other phi users of this phi before replacing.
        let mut phi_users: Vec<InstrId> = Vec::new();
        for b in &self.mf.blocks {
            for id in &b.instrs {
                if *id == phi_id { continue; }
                let is_phi = matches!(self.mf.nodes[id.0].op, Op::Phi { .. });
                if is_phi && self.mf.nodes[id.0].ops.iter().any(|o| matches!(o, Value::Instr(x) if *x == phi_id)) {
                    phi_users.push(*id);
                }
            }
        }

        self.replace_uses(Value::Instr(phi_id), &replacement);
        // Remove phi from its block.
        let b = self.mf.nodes[phi_id.0].block.expect("phi has no block");
        self.mf.blocks[b.0].instrs.retain(|i| *i != phi_id);
        self.mf.nodes[phi_id.0].block = None;
        self.replaced_phis.insert(phi_id, replacement.clone());

        for u in phi_users {
            if self.mf.nodes[u.0].block.is_some() {
                self.try_remove_trivial_phi(u);
            }
        }

        // Follow the chain in case `replacement` is itself a removed phi.
        let mut v = replacement;
        loop {
            if let Value::Instr(i) = &v {
                if let Some(r) = self.replaced_phis.get(i) { v = r.clone(); continue; }
            }
            break v;
        }
    }

    fn replace_uses(&mut self, old: Value, with: &Value) {
        for i in 0..self.mf.nodes.len() {
            for k in 0..self.mf.nodes[i].ops.len() {
                if value_eq(&self.mf.nodes[i].ops[k], &old) {
                    self.mf.nodes[i].ops[k] = with.clone();
                }
            }
        }
        for m in self.defs.values_mut() {
            for val in m.values_mut() {
                if value_eq(val, &old) { *val = with.clone(); }
            }
        }
    }

    fn seal(&mut self, b: BlockId) {
        let phis = self.incomplete.remove(&b);
        self.sealed.insert(b);
        if let Some(list) = phis {
            for (v, phi) in list {
                self.add_phi_operands(v, phi);
            }
        }
    }

    fn remove_unreachable(&mut self) {
        let mut reachable: HashSet<BlockId> = HashSet::new();
        let mut work: Vec<BlockId> = vec![BlockId(0)];
        while let Some(b) = work.pop() {
            if reachable.insert(b) {
                if let Some(t) = self.mf.terminator(b) {
                    for s in self.mf.successors_of(t) { work.push(s); }
                }
            }
        }
        let dead: Vec<BlockId> = (0..self.mf.blocks.len()).map(BlockId)
            .filter(|b| !reachable.contains(b)).collect();
        // Drop phi operands coming from dead blocks.
        for d in &dead {
            if let Some(t) = self.mf.terminator(*d) {
                for s in self.mf.successors_of(t) {
                    if reachable.contains(&s) {
                        // remove pred entry
                        let preds = &mut self.mf.blocks[s.0].preds;
                        if let Some(k) = preds.iter().position(|p| p == d) {
                            preds.remove(k);
                        }
                        // drop that incoming operand from every phi
                        for id in self.mf.blocks[s.0].instrs.clone() {
                            if let Op::Phi { from } = &mut self.mf.nodes[id.0].op {
                                if let Some(k) = from.iter().position(|f| f == d) {
                                    from.remove(k);
                                    self.mf.nodes[id.0].ops.remove(k);
                                }
                            } else {
                                break; // phis are at the front
                            }
                        }
                    }
                }
            }
        }
        // Compact: build a new block list with only reachable blocks, remapping BlockIds.
        let mut new_index: HashMap<BlockId, BlockId> = HashMap::new();
        let mut new_blocks: Vec<Block> = Vec::new();
        for (i, b) in self.mf.blocks.drain(..).enumerate() {
            let old = BlockId(i);
            if reachable.contains(&old) {
                new_index.insert(old, BlockId(new_blocks.len()));
                new_blocks.push(b);
            }
        }
        self.mf.blocks = new_blocks;
        // Remap successors inside instructions and predecessor lists.
        for b in &mut self.mf.blocks {
            for p in &mut b.preds { *p = new_index[p]; }
        }
        for n in &mut self.mf.nodes {
            if let Some(b) = &mut n.block {
                if let Some(nb) = new_index.get(b) { *b = *nb; }
            }
            match &mut n.op {
                Op::Jump { target } => *target = new_index[target],
                Op::Branch { if_true, if_false, .. } => {
                    *if_true = new_index[if_true];
                    *if_false = new_index[if_false];
                }
                Op::Switch { targets, otherwise, .. } => {
                    for t in targets.iter_mut() { *t = new_index[t]; }
                    *otherwise = new_index[otherwise];
                }
                Op::Phi { from } => {
                    for f in from.iter_mut() { *f = new_index[f]; }
                }
                _ => {}
            }
        }
        // Re-run trivial-phi removal: dropping operands may have made phis trivial.
        loop {
            let mut changed = false;
            let phis: Vec<InstrId> = self.mf.blocks.iter().flat_map(|b| b.instrs.iter().copied())
                .filter(|id| matches!(self.mf.nodes[id.0].op, Op::Phi { .. }))
                .collect();
            for id in phis {
                if self.mf.nodes[id.0].block.is_some() {
                    let before = self.mf.nodes[id.0].block;
                    let v = self.try_remove_trivial_phi(id);
                    if self.mf.nodes[id.0].block != before || matches!(v, Value::Instr(i) if i != id) {
                        changed = true;
                    }
                }
            }
            if !changed { break; }
        }
    }

    // -------- block helpers --------

    fn emit(&mut self, instr: Instr) -> InstrId {
        self.mf.add(self.cur, instr)
    }

    fn jump(&mut self, target: BlockId, pos: SourcePos) {
        if !self.mf.is_terminated(self.cur) {
            let instr = Instr { op: Op::Jump { target }, ty: MType::Void, ops: vec![], pos, block: None };
            self.mf.add(self.cur, instr);
        }
    }

    fn dead_block(&mut self) {
        let b = self.mf.new_block(Some("dead"));
        self.seal(b);
        self.cur = b;
    }

    // -------- statements --------

    fn statement(&mut self, s: &Stmt) {
        if self.mf.is_terminated(self.cur) { self.dead_block(); }
        match s {
            Stmt::Block { statements, .. } => {
                for st in statements { self.statement(st); }
            }
            Stmt::Expr { expr, .. } => { self.value(expr); }
            Stmt::Return { value, pos } => {
                let ret = match value {
                    Some(e) => {
                        let v = self.value(e).expect("return value has no mir value");
                        Instr { op: Op::Ret, ty: MType::Void, ops: vec![v], pos: pos.clone(), block: None }
                    }
                    None => Instr { op: Op::Ret, ty: MType::Void, ops: vec![], pos: pos.clone(), block: None },
                };
                self.emit(ret);
                self.dead_block();
            }
            Stmt::If { cond, then, otherwise, pos } => {
                let then_b = self.mf.new_block(Some("then"));
                let join = self.mf.new_block(Some("endif"));
                let else_b = if otherwise.is_some() { self.mf.new_block(Some("else")) } else { join };
                self.branch(cond, then_b, else_b);
                self.seal(then_b);
                self.cur = then_b;
                self.statement(then);
                self.jump(join, pos.clone());
                if let Some(o) = otherwise {
                    self.seal(else_b);
                    self.cur = else_b;
                    self.statement(o);
                    self.jump(join, pos.clone());
                }
                self.seal(join);
                self.cur = join;
            }
            Stmt::While { cond, body, pos } => {
                let head = self.mf.new_block(Some("while"));
                let body_b = self.mf.new_block(Some("do"));
                let exit = self.mf.new_block(Some("endwhile"));
                self.jump(head, pos.clone());
                self.cur = head;
                self.branch(cond, body_b, exit);
                self.seal(body_b);
                self.cur = body_b;
                self.loop_body(body, exit, head);
                self.jump(head, pos.clone());
                self.seal(head);
                self.seal(exit);
                self.cur = exit;
            }
            Stmt::DoWhile { body, cond, pos } => {
                let body_b = self.mf.new_block(Some("do"));
                let cond_b = self.mf.new_block(Some("dowhile"));
                let exit = self.mf.new_block(Some("enddo"));
                self.jump(body_b, pos.clone());
                self.cur = body_b;
                self.loop_body(body, exit, cond_b);
                self.jump(cond_b, pos.clone());
                self.seal(cond_b);
                self.cur = cond_b;
                self.branch(cond, body_b, exit);
                self.seal(body_b);
                self.seal(exit);
                self.cur = exit;
            }
            Stmt::For { init, cond, step, body, pos } => {
                if let Some(i) = init { self.statement(i); }
                let head = self.mf.new_block(Some("for"));
                let body_b = self.mf.new_block(Some("body"));
                let step_b = self.mf.new_block(Some("step"));
                let exit = self.mf.new_block(Some("endfor"));
                self.jump(head, pos.clone());
                self.cur = head;
                match cond {
                    Some(c) => self.branch(c, body_b, exit),
                    None => self.jump(body_b, pos.clone()),
                }
                self.seal(body_b);
                self.cur = body_b;
                self.loop_body(body, exit, step_b);
                self.jump(step_b, pos.clone());
                self.seal(step_b);
                self.cur = step_b;
                for e in step { self.value(e); }
                self.jump(head, pos.clone());
                self.seal(head);
                self.seal(exit);
                self.cur = exit;
            }
            Stmt::Break { pos } => {
                let t = self.targets.last().expect("break outside a loop/switch").0;
                self.jump(t, pos.clone());
                self.dead_block();
            }
            Stmt::Continue { pos } => {
                let t = self.targets.iter().rev().find_map(|(_, c)| *c)
                    .expect("continue outside a loop");
                self.jump(t, pos.clone());
                self.dead_block();
            }
            Stmt::Switch { .. } => panic!("Stmt::Switch (slice-2 scope)"),
            Stmt::Case { .. } => panic!("Stmt::Case (slice-2 scope)"),
            Stmt::Range { .. } => panic!("Stmt::Range (slice-2 scope)"),
            Stmt::Unreachable { .. } => panic!("Stmt::Unreachable (slice-2 scope)"),
            Stmt::Fallthrough { .. } => panic!("Stmt::Fallthrough (slice-2 scope)"),
        }
    }

    fn loop_body(&mut self, body: &Stmt, break_to: BlockId, continue_to: BlockId) {
        self.targets.push((break_to, Some(continue_to)));
        self.statement(body);
        self.targets.pop();
    }

    // -------- branching --------

    fn branch(&mut self, e: &Expr, if_true: BlockId, if_false: BlockId) {
        match e {
            Expr::Const { value, pos, .. } => {
                let target = if *value != 0 { if_true } else { if_false };
                let instr = Instr { op: Op::Jump { target }, ty: MType::Void, ops: vec![], pos: pos.clone(), block: None };
                self.emit(instr);
            }
            Expr::LogicalNot { operand, .. } => self.branch(operand, if_false, if_true),
            Expr::Logical { and, left, right, .. } => {
                let second = self.mf.new_block(Some(if *and { "and" } else { "or" }));
                if *and { self.branch(left, second, if_false); }
                else { self.branch(left, if_true, second); }
                self.seal(second);
                self.cur = second;
                self.branch(right, if_true, if_false);
            }
            Expr::Binary { op, .. } if op.is_cmp() => {
                let c = self.compare(e).expect("comparison has no mir value");
                let instr = Instr {
                    op: Op::Branch { if_true, if_false, hint: BranchHint::None },
                    ty: MType::Void,
                    ops: vec![c],
                    pos: e.pos().clone(),
                    block: None,
                };
                self.emit(instr);
            }
            _ => {
                let v = self.value(e).expect("branch condition has no mir value");
                let ty = v.ty(&self.mf);
                let zero = Value::Const { ty, bits: 0 };
                let cmp = Instr {
                    op: Op::Cmp(Pred::Ne), ty: MType::I1,
                    ops: vec![v, zero], pos: e.pos().clone(), block: None,
                };
                let c = self.emit(cmp);
                let br = Instr {
                    op: Op::Branch { if_true, if_false, hint: BranchHint::None },
                    ty: MType::Void,
                    ops: vec![Value::Instr(c)],
                    pos: e.pos().clone(),
                    block: None,
                };
                self.emit(br);
            }
        }
    }

    // -------- expressions --------

    fn value(&mut self, e: &Expr) -> Option<Value> {
        let pos = e.pos().clone();
        Some(match e {
            Expr::Const { value, ty, .. } => {
                let mt = mtype_of_int(ty);
                Value::Const { ty: mt, bits: *value }
            }
            Expr::Var { var, .. } => {
                if self.ssa.contains(&key(var)) {
                    self.read(key(var), self.cur)
                } else {
                    let addr = self.address_of_var(var);
                    let instr = Instr {
                        op: Op::Load { is_volatile: false }, ty: mtype_of(&var.ty),
                        ops: vec![addr], pos, block: None,
                    };
                    Value::Instr(self.emit(instr))
                }
            }
            Expr::Binary { op, .. } if op.is_cmp() => {
                let c = self.compare(e).expect("comparison");
                Value::Instr(self.zext_i1_to_i32(c, pos))
            }
            Expr::Binary { .. } => {
                let v = self.binary(e).expect("binary");
                Value::Instr(v)
            }
            Expr::Unary { op, operand, ty, .. } => {
                let x = self.value(operand).expect("unary");
                let t = mtype_of_int(ty);
                let instr = match op {
                    a::UnOp::Neg => Instr {
                        op: Op::Bin(BinOp::Sub), ty: t,
                        ops: vec![Value::Const { ty: t, bits: 0 }, x],
                        pos, block: None,
                    },
                    a::UnOp::Not => Instr {
                        op: Op::Bin(BinOp::Xor), ty: t,
                        ops: vec![x, Value::Const { ty: t, bits: -1 }],
                        pos, block: None,
                    },
                };
                Value::Instr(self.emit(instr))
            }
            Expr::LogicalNot { .. } | Expr::Logical { .. } => {
                self.truth_value(e)
            }
            Expr::Conditional { cond, then, otherwise, ty, .. } => {
                let yes = self.mf.new_block(Some("then"));
                let no = self.mf.new_block(Some("else"));
                let join = self.mf.new_block(Some("cond"));
                self.branch(cond, yes, no);
                self.seal(yes);
                self.seal(no);
                self.cur = yes;
                let a_val = self.value(then).expect("conditional then");
                let yes_end = self.cur;
                self.jump(join, pos.clone());
                self.cur = no;
                let b_val = self.value(otherwise).expect("conditional else");
                let no_end = self.cur;
                self.jump(join, pos.clone());
                self.seal(join);
                self.cur = join;
                let t = mtype_of(ty);
                let phi = Instr {
                    op: Op::Phi { from: vec![yes_end, no_end] },
                    ty: t,
                    ops: vec![a_val, b_val],
                    pos, block: None,
                };
                Value::Instr(self.mf.add(join, phi))
            }
            Expr::Convert { operand, ty, .. } => {
                let x = self.value(operand).expect("convert operand");
                let from = match operand.ty() {
                    Type::Int(it) => it,
                    other => panic!("convert from {} (slice-2 scope)", other.name()),
                };
                self.convert(x, &from, ty, pos)
            }
            Expr::Assign { target, value, pos } => {
                self.assign(target, value, pos.clone()).expect("assign has value in this subset")
            }
            Expr::PostIncDec { target, increment, step, pos } => {
                self.post_inc_dec(target, *increment, *step, pos.clone())
            }
            Expr::EnumConst { .. }
            | Expr::ToEnum { .. }
            | Expr::Call { .. }
            | Expr::Index { .. }
            | Expr::Member { .. }
            | Expr::Deref { .. }
            | Expr::AddressOf { .. }
            | Expr::Decay { .. }
            | Expr::PointerAdd { .. }
            | Expr::Unsupported { .. }
            | Expr::LvalueCompoundAssign { .. } => panic!("Expr not in slice-2 scope: {:?}", e),
        })
    }

    fn compare(&mut self, e: &Expr) -> Option<Value> {
        let (op, left, right, pos) = match e {
            Expr::Binary { op, left, right, pos, .. } => (op, left, right, pos.clone()),
            _ => return None,
        };
        let l = self.value(left).expect("cmp left");
        let r = self.value(right).expect("cmp right");
        let signed = matches!(left.ty(), Type::Int(ref it) if it.signed);
        let pred = match op {
            a::BinOp::Eq => Pred::Eq,
            a::BinOp::Ne => Pred::Ne,
            a::BinOp::Lt => if signed { Pred::Slt } else { Pred::Ult },
            a::BinOp::Le => if signed { Pred::Sle } else { Pred::Ule },
            a::BinOp::Gt => if signed { Pred::Sgt } else { Pred::Ugt },
            a::BinOp::Ge => if signed { Pred::Sge } else { Pred::Uge },
            _ => panic!("not a comparison: {:?}", op),
        };
        let cmp = Instr { op: Op::Cmp(pred), ty: MType::I1, ops: vec![l, r], pos, block: None };
        Some(Value::Instr(self.emit(cmp)))
    }

    fn binary(&mut self, e: &Expr) -> Option<InstrId> {
        let (op, left, right, ty, pos) = match e {
            Expr::Binary { op, left, right, ty, pos } => (*op, left, right, ty.clone(), pos.clone()),
            _ => return None,
        };
        let l = self.value(left).expect("bin left");
        let r = self.value(right).expect("bin right");
        let signed = ty.signed;
        let mt = mtype_of_int(&ty);
        let bop = match op {
            a::BinOp::Add => BinOp::Add,
            a::BinOp::Sub => BinOp::Sub,
            a::BinOp::Mul => BinOp::Mul,
            a::BinOp::Div => if signed { BinOp::Sdiv } else { BinOp::Udiv },
            a::BinOp::Mod => if signed { BinOp::Srem } else { BinOp::Urem },
            a::BinOp::Shl => BinOp::Shl,
            a::BinOp::Shr => if signed { BinOp::Ashr } else { BinOp::Lshr },
            a::BinOp::And => BinOp::And,
            a::BinOp::Or => BinOp::Or,
            a::BinOp::Xor => BinOp::Xor,
            _ => panic!("not a non-comparison binary: {:?}", op),
        };
        let b = Instr { op: Op::Bin(bop), ty: mt, ops: vec![l, r], pos, block: None };
        Some(self.emit(b))
    }

    fn zext_i1_to_i32(&mut self, v: Value, pos: SourcePos) -> InstrId {
        let i = Instr { op: Op::Cast(CastKind::Zext), ty: MType::I32, ops: vec![v], pos, block: None };
        self.emit(i)
    }

    fn convert(&mut self, x: Value, from: &a::IntType, to: &a::IntType, pos: SourcePos) -> Value {
        let f = mtype_of_int(from);
        let t = mtype_of_int(to);
        if f == t { return x; }
        if let Value::Const { bits, .. } = x {
            let v = if from.signed { f.signed(bits) } else { f.wrap(bits) };
            return Value::Const { ty: t, bits: t.wrap(v) };
        }
        let kind = if t.bits() > f.bits() {
            if from.signed { CastKind::Sext } else { CastKind::Zext }
        } else {
            CastKind::Trunc
        };
        let i = Instr { op: Op::Cast(kind), ty: t, ops: vec![x], pos, block: None };
        Value::Instr(self.emit(i))
    }

    fn truth_value(&mut self, e: &Expr) -> Value {
        let pos = e.pos().clone();
        let yes = self.mf.new_block(Some("true"));
        let no = self.mf.new_block(Some("false"));
        let join = self.mf.new_block(Some("bool"));
        self.branch(e, yes, no);
        self.seal(yes);
        self.seal(no);
        let yes_j = Instr { op: Op::Jump { target: join }, ty: MType::Void, ops: vec![], pos: pos.clone(), block: None };
        self.mf.add(yes, yes_j);
        let no_j = Instr { op: Op::Jump { target: join }, ty: MType::Void, ops: vec![], pos: pos.clone(), block: None };
        self.mf.add(no, no_j);
        self.seal(join);
        self.cur = join;
        let phi = Instr {
            op: Op::Phi { from: vec![yes, no] },
            ty: MType::I32,
            ops: vec![Value::Const { ty: MType::I32, bits: 1 }, Value::Const { ty: MType::I32, bits: 0 }],
            pos, block: None,
        };
        Value::Instr(self.mf.add(join, phi))
    }

    fn assign(&mut self, target: &Expr, value: &Expr, pos: SourcePos) -> Option<Value> {
        match target {
            Expr::Var { var, .. } if self.ssa.contains(&key(var)) => {
                let x = self.value(value)?;
                self.write(key(var), self.cur, x.clone());
                Some(x)
            }
            Expr::Var { var, .. } => {
                let addr = self.address_of_var(var);
                let x = self.value(value)?;
                let instr = Instr {
                    op: Op::Store { is_volatile: false }, ty: MType::Void,
                    ops: vec![addr, x.clone()], pos, block: None,
                };
                self.emit(instr);
                Some(x)
            }
            _ => panic!("spike AST: assignment target must be a Var"),
        }
    }

    fn post_inc_dec(&mut self, target: &Expr, increment: bool, step: i32, pos: SourcePos) -> Value {
        let var = match target {
            Expr::Var { var, .. } => var.clone(),
            _ => panic!("spike AST: ++/-- target must be a Var"),
        };
        let t = mtype_of(&var.ty);
        if self.ssa.contains(&key(&var)) {
            let old = self.read(key(&var), self.cur);
            let new = {
                let i = Instr {
                    op: Op::Bin(if increment { BinOp::Add } else { BinOp::Sub }),
                    ty: t,
                    ops: vec![old.clone(), Value::Const { ty: t, bits: step as i64 }],
                    pos, block: None,
                };
                Value::Instr(self.emit(i))
            };
            self.write(key(&var), self.cur, new);
            old
        } else {
            let addr = self.address_of_var(&var);
            let old_instr = Instr {
                op: Op::Load { is_volatile: false }, ty: t,
                ops: vec![addr.clone()], pos: pos.clone(), block: None,
            };
            let old = Value::Instr(self.emit(old_instr));
            let new_instr = Instr {
                op: Op::Bin(if increment { BinOp::Add } else { BinOp::Sub }),
                ty: t,
                ops: vec![old.clone(), Value::Const { ty: t, bits: step as i64 }],
                pos: pos.clone(), block: None,
            };
            let new = Value::Instr(self.emit(new_instr));
            let store = Instr {
                op: Op::Store { is_volatile: false }, ty: MType::Void,
                ops: vec![addr, new], pos, block: None,
            };
            self.emit(store);
            old
        }
    }

    fn address_of_var(&self, var: &Rc<a::Variable>) -> Value {
        if let Some(s) = self.slot_of.get(&key(var)) {
            Value::SlotAddr(*s)
        } else {
            Value::GlobalAddr(mir_label(&var.label))
        }
    }
}

fn value_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Const { ty: t1, bits: b1 }, Value::Const { ty: t2, bits: b2 }) => t1 == t2 && b1 == b2,
        (Value::Param(x), Value::Param(y)) => x == y,
        (Value::GlobalAddr(x), Value::GlobalAddr(y)) => x == y,
        (Value::SlotAddr(x), Value::SlotAddr(y)) => x == y,
        (Value::Undef(t1), Value::Undef(t2)) => t1 == t2,
        (Value::Instr(x), Value::Instr(y)) => x == y,
        _ => false,
    }
}

