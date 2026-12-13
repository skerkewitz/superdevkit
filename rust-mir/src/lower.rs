//! AST → MIR lowering. Direct port of `dampf.mir.Lower` for the subset the spike's frontend
//! produces (integer arithmetic, control flow, scalar + pointer locals, direct function calls,
//! switch, pointer arithmetic, array indexing). Non-scalar globals (arrays/structs/enums) stay
//! a skip — the Rust frontend AST still represents globals as `Vec<(Variable, i64)>` and cannot
//! express their layout yet; that lands in a separate frontend slice.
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

/// What the label of a function's C body starts with when the function is written in assembly.
pub const CHECK_PREFIX: &str = "_dampf_check";

pub fn lower(program: &a::Program) -> Module {
    lower_with_assembly(program, &HashMap::new())
}

/// With functions written in assembly (DAMPF_ASM, docs/hints.md): `asm` maps their labels in MIR to
/// the bytes of locals their code uses. Each becomes a function without code of its own
/// ([`Function::is_asm`]). Its C body is lowered too, last, as a function of its own named
/// [`CHECK_PREFIX`] + label: dampf runs it against the assembly, and what only the body calls has
/// its place in the ROM. Java: `Lower.lower(program, asm, true)`.
pub fn lower_with_assembly(program: &a::Program, asm: &HashMap<String, i32>) -> Module {
    let mut module = Module::default();

    // Globals: translate the AST's initial values (a dampf.ast.Init tree carrying scalar
    // items at byte offsets) to a MIR Datum list. Address items become `ptr @sym+off`
    // datums with the target symbol relabelled through `mir_label` so they match Java's
    // output byte-for-byte.
    let sizes = TypeSizes::new(program);
    for v in &program.globals {
        let size = sizes.of(&v.ty);
        let mut init = Vec::new();
        for (var, init_data) in &program.initial_values {
            if !Rc::ptr_eq(var, v) { continue; }
            for item in &init_data.items {
                if let Some(addr) = &item.address {
                    init.push(Datum {
                        offset: item.offset,
                        size: 4,
                        value: item.address_offset,
                        symbol: Some(mir_label(&addr.label)),
                    });
                } else {
                    init.push(Datum {
                        offset: item.offset, size: item.size, value: item.value, symbol: None,
                    });
                }
            }
        }
        module.globals.push(Global {
            symbol: mir_label(&v.label),
            size,
            init,
            read_only: v.read_only,
        });
    }

    let mut checked = Vec::new();
    for f in program.functions.iter().filter(|f| f.body.is_some()) {
        let label = mir_label(&f.label);
        match asm.get(&label) {
            Some(locals) => {
                module.push_function(asm_function(f, label, *locals, &sizes));
                checked.push(f);
            }
            None => module.push_function(lower_function(f, label, &sizes)),
        }
    }
    for f in checked {
        let label = mir_label(&f.label);
        let mut body = lower_function(f, format!("{CHECK_PREFIX}{label}"), &sizes);
        body.check_of = Some(label);
        module.push_function(body);
    }
    module
}

/// The stand-in for a function written in assembly: parameters, a slot for its `locals` bytes, a
/// return (of 0); no code is generated for it.
fn asm_function(f: &a::Function, label: String, locals: i32, sizes: &TypeSizes) -> Function {
    let mut mf = Function::new(label, mtype_of(&f.return_type, sizes), Some(f.definition_pos.clone()));
    mf.is_asm = true;
    for p in &f.params {
        mf.add_param(p.name.clone(), mtype_of(&p.ty, sizes));
    }
    if locals > 0 {
        mf.add_slot(format!("{}__locals", mf.name), locals);
    }
    let entry = mf.new_block(Some("entry"));
    let result = if mf.result == MType::Void { vec![] } else { vec![Value::constant(mf.result, 0)] };
    mf.add(entry, Instr { op: Op::Ret, ty: MType::Void, ops: result, pos: f.definition_pos.clone(), block: None });
    mf
}

/// Byte-size + field-layout lookups keyed by `Program.struct_sizes` / `struct_fields` /
/// `enum_sizes`. The Rust AST's `Type::Struct` and `Type::Enum` carry only names, so MIR
/// lowering consults these maps (populated by the parser at the end of `program()`) to
/// reproduce Java's `Type.size()` and `StructDef.field(..).offset()`.
struct TypeSizes<'a> {
    structs: &'a std::collections::HashMap<String, i32>,
    struct_fields: &'a std::collections::HashMap<String, Vec<(String, Type, i32)>>,
    enums: &'a std::collections::HashMap<String, i32>,
}

impl<'a> TypeSizes<'a> {
    fn new(program: &'a a::Program) -> Self {
        Self {
            structs: &program.struct_sizes,
            struct_fields: &program.struct_fields,
            enums: &program.enum_sizes,
        }
    }

    fn of(&self, t: &Type) -> i32 {
        match t {
            Type::Void => 0,
            Type::Int(it) => (it.bits as i32) / 8,
            Type::Pointer { .. } => 4,
            Type::Enum { display, .. } => self.enums.get(display).copied().unwrap_or(4),
            Type::Array { element, length } => {
                if *length < 0 { 0 } else { self.of(element) * (*length) }
            }
            Type::Struct { name } => self.structs.get(name).copied().unwrap_or(0),
        }
    }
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

fn mtype_of(t: &Type, sizes: &TypeSizes) -> MType {
    match t {
        Type::Void => MType::Void,
        Type::Int(it) => mtype_of_int(it),
        Type::Pointer { .. } => MType::Ptr,
        // Enum values lower to their integer underlying: size comes from the parser's
        // `enum_sizes` table (Java's `EnumDef.valueType().size()`). Default 4 matches
        // auto-sized enums.
        Type::Enum { .. } => match sizes.of(t) {
            1 => MType::I8,
            2 => MType::I16,
            _ => MType::I32,
        },
        // Lower never produces a value of array/struct type: they are always accessed through
        // their address. mtype_of is called for the result type of value-producing expressions
        // (loads, binary ops, …); an array or struct showing up there is a bug upstream.
        Type::Array { .. } | Type::Struct { .. } => panic!("mtype_of: {} has no MIR value type", t.name()),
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

fn mtype_signed(t: &Type) -> bool {
    match t {
        Type::Int(it) => it.signed,
        Type::Enum { signed_values, .. } => *signed_values,
        // Pointers are unsigned addresses.
        Type::Pointer { .. } => false,
        _ => false,
    }
}

struct Lowerer<'a> {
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
    /// Struct/enum size + struct field layout lookups, owned by the top-level `lower`.
    sizes: &'a TypeSizes<'a>,
    /// Struct field layouts (populated by the parser into `Program.struct_fields`). Used to
    /// compute `Expr::Member` offsets when lowering lvalues.
    struct_fields: &'a std::collections::HashMap<String, Vec<(String, Type, i32)>>,
}

fn lower_function<'a>(f: &a::Function, label: String, sizes: &'a TypeSizes<'a>) -> Function {
    let mut mf = Function::new(label, mtype_of(&f.return_type, sizes), Some(f.pos.clone()));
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
        sizes,
        struct_fields: sizes.struct_fields,
    };

    l.seal(entry);

    // An address-taken scalar must live in memory, not in an SSA value, so a &v in the body
    // can resolve to a SlotAddr. Collect those once, before classifying.
    let body = f.body.as_ref().expect("lower_function called on a declaration");
    let mut address_taken: HashSet<VarKey> = HashSet::new();
    collect_address_taken(body, &mut address_taken);

    // Classify params and locals.
    for p in &f.params {
        l.var_rc.insert(key(p), p.clone());
        if is_scalar(&p.ty) && !address_taken.contains(&key(p)) {
            l.ssa.insert(key(p));
        } else {
            let s = l.mf.add_slot(mir_label(&p.label), l.sizes.of(&p.ty));
            l.slot_of.insert(key(p), s);
        }
        let param_id = l.mf.add_param(p.name.clone(), mtype_of(&p.ty, l.sizes));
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
        if is_scalar(&v.ty) && !address_taken.contains(&key(v)) {
            l.ssa.insert(key(v));
        } else {
            let s = l.mf.add_slot(mir_label(&v.label), l.sizes.of(&v.ty));
            l.slot_of.insert(key(v), s);
        }
    }

    // Walk the body.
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
    matches!(t, Type::Int(_) | Type::Pointer { .. } | Type::Enum { .. })
}

/// Walks the body collecting variables whose address is taken (via `&v`) — those can't be SSA.
fn collect_address_taken(s: &Stmt, out: &mut HashSet<VarKey>) {
    match s {
        Stmt::Block { statements, .. } => for c in statements { collect_address_taken(c, out); },
        Stmt::Expr { expr, .. } => collect_address_taken_expr(expr, out),
        Stmt::Return { value: Some(e), .. } => collect_address_taken_expr(e, out),
        Stmt::If { cond, then, otherwise, .. } => {
            collect_address_taken_expr(cond, out);
            collect_address_taken(then, out);
            if let Some(o) = otherwise { collect_address_taken(o, out); }
        }
        Stmt::While { cond, body, .. } | Stmt::DoWhile { body, cond, .. } => {
            collect_address_taken_expr(cond, out);
            collect_address_taken(body, out);
        }
        Stmt::For { init, cond, step, body, .. } => {
            if let Some(i) = init { collect_address_taken(i, out); }
            if let Some(c) = cond { collect_address_taken_expr(c, out); }
            for e in step { collect_address_taken_expr(e, out); }
            collect_address_taken(body, out);
        }
        Stmt::Switch { value, body, .. } => {
            collect_address_taken_expr(value, out);
            for c in body { collect_address_taken(c, out); }
        }
        _ => {}
    }
}

fn collect_address_taken_expr(e: &Expr, out: &mut HashSet<VarKey>) {
    match e {
        Expr::AddressOf { lvalue, .. } => {
            if let Expr::Var { var, .. } = lvalue.as_ref() { out.insert(key(var)); }
            collect_address_taken_expr(lvalue, out);
        }
        Expr::Binary { left, right, .. } | Expr::Logical { left, right, .. } => {
            collect_address_taken_expr(left, out);
            collect_address_taken_expr(right, out);
        }
        Expr::Unary { operand, .. } | Expr::LogicalNot { operand, .. }
        | Expr::Convert { operand, .. } | Expr::ToEnum { operand, .. } => {
            collect_address_taken_expr(operand, out);
        }
        Expr::Conditional { cond, then, otherwise, .. } => {
            collect_address_taken_expr(cond, out);
            collect_address_taken_expr(then, out);
            collect_address_taken_expr(otherwise, out);
        }
        Expr::Assign { target, value, .. } => {
            collect_address_taken_expr(target, out);
            collect_address_taken_expr(value, out);
        }
        Expr::PostIncDec { target, .. } => collect_address_taken_expr(target, out),
        Expr::Call { callee, args, .. } => {
            collect_address_taken_expr(callee, out);
            for a in args { collect_address_taken_expr(a, out); }
        }
        Expr::Index { base, index, .. } => {
            collect_address_taken_expr(base, out);
            collect_address_taken_expr(index, out);
        }
        Expr::Member { base, .. } => collect_address_taken_expr(base, out),
        Expr::Deref { pointer, .. } => collect_address_taken_expr(pointer, out),
        Expr::Decay { array, .. } => collect_address_taken_expr(array, out),
        Expr::PointerAdd { pointer, offset, .. } => {
            collect_address_taken_expr(pointer, out);
            collect_address_taken_expr(offset, out);
        }
        Expr::LvalueCompoundAssign { target, rhs, .. } => {
            collect_address_taken_expr(target, out);
            collect_address_taken_expr(rhs, out);
        }
        _ => {}
    }
}

impl<'a> Lowerer<'a> {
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
            mtype_of(&var.ty, self.sizes)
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
            // Instructions that belong to a block that is no longer reachable are kept in
            // `mf.nodes` (nodes is an append-only arena), but their jump targets may also
            // point to removed blocks. Skip the op remap for them — they are unreferenced,
            // and `new_index[dead]` would panic.
            if let Some(b) = &mut n.block {
                match new_index.get(b).copied() {
                    Some(nb) => *b = nb,
                    None => continue,
                }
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

    /// Tags the last `Branch` terminator in the current block with `hint`. Used by the
    /// BranchHint case of `branch` after it has recursed into the condition; the Branch has
    /// just been emitted (directly, or through a logical operator's final leaf), and this
    /// walks back through `cur.instrs` to find it. Mirrors Java `Lower.tagLastBranch`.
    fn tag_last_branch(&mut self, hint: BranchHint) {
        let block = &self.mf.blocks[self.cur.0];
        for iid in block.instrs.iter().rev() {
            if let Op::Branch { if_true, if_false, .. } = self.mf.nodes[iid.0].op.clone() {
                self.mf.nodes[iid.0].op = Op::Branch { if_true, if_false, hint };
                return;
            }
        }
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
            Stmt::Switch { value, body, pos } => self.switch_statement(value, body, pos.clone()),
            Stmt::Case { .. } => panic!("case label outside a switch body"),
            Stmt::Range { var, lo, hi, pos } => {
                if let Some(v) = var { self.range_hint(v, *lo, *hi, pos.clone()); }
                // No variable → skip (frontend didn't recover a reference to a scalar var).
            }
            Stmt::Unreachable { pos } => {
                let u = Instr { op: Op::Unreachable, ty: MType::Void, ops: vec![],
                    pos: pos.clone(), block: None };
                self.emit(u);
                self.dead_block();
            }
            Stmt::Fallthrough { .. } => {
                // [[fallthrough]] is a marker inside a switch body; no code.
            }
        }
    }

    fn switch_statement(&mut self, value: &Expr, body: &[Stmt], pos: SourcePos) {
        let v = self.value(value).expect("switch value");
        let exit = self.mf.new_block(Some("endswitch"));
        // Pre-create a block for each case label in the body.
        let mut case_blocks: Vec<(usize, BlockId, Option<i64>)> = Vec::new();
        let mut otherwise = exit;
        for (idx, s) in body.iter().enumerate() {
            if let Stmt::Case { value: cv, .. } = s {
                let b = self.mf.new_block(Some(if cv.is_none() { "default" } else { "case" }));
                case_blocks.push((idx, b, *cv));
                if cv.is_none() { otherwise = b; }
            }
        }
        let mut cases: Vec<i64> = Vec::new();
        let mut targets: Vec<BlockId> = Vec::new();
        for (_, b, cv) in &case_blocks {
            if let Some(c) = cv {
                cases.push(*c);
                targets.push(*b);
            }
        }
        let sw = Instr {
            op: Op::Switch { cases, targets, otherwise },
            ty: MType::Void,
            ops: vec![v],
            pos: pos.clone(),
            block: None,
        };
        self.emit(sw);
        self.dead_block();
        self.targets.push((exit, None));
        let mut case_idx = 0usize;
        for (idx, s) in body.iter().enumerate() {
            if let Stmt::Case { pos: cpos, .. } = s {
                let (_, b, _) = case_blocks[case_idx];
                case_idx += 1;
                self.jump(b, cpos.clone());
                self.seal(b);
                self.cur = b;
            } else {
                let _ = idx;
                self.statement(s);
            }
        }
        self.targets.pop();
        self.jump(exit, pos);
        self.seal(exit);
        self.cur = exit;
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
            Expr::Unsupported { name: "BranchHint", operands, label, .. } => {
                // `__dampf_likely(cond)` / `__dampf_unlikely(cond)`: Java folds the hint
                // into the Branch's `hint` field via `Lower.tagLastBranch` after the
                // recursive `branch(inner, ...)` returns. The direction travels on the
                // Unsupported node's `label` ("likely" / "unlikely") — the parser sets it
                // when it builds the node.
                if let Some(cond) = operands.first() {
                    self.branch(cond, if_true, if_false);
                    let hint = match label.as_deref() {
                        Some("likely") => BranchHint::True,
                        Some("unlikely") => BranchHint::False,
                        _ => BranchHint::None,
                    };
                    if !matches!(hint, BranchHint::None) {
                        self.tag_last_branch(hint);
                    }
                    return;
                }
            }
            _ => {
                let v = self.value(e).expect("branch condition has no mir value");
                let ty = v.ty(&self.mf);
                let zero = Value::constant(ty, 0);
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
                Value::constant(mt, *value)
            }
            Expr::EnumConst { value, display, signed_values, .. } => {
                // An enum constant's MIR type is its enum's underlying integer (matches Java
                // `Lower.mtype(Type.Int)` with the enum's `valueType()`). Default 4 → i32.
                let t = mtype_of(&Type::Enum {
                    display: display.clone(), signed_values: *signed_values,
                }, self.sizes);
                Value::constant(t, *value)
            }
            Expr::Var { var, .. } => {
                if self.ssa.contains(&key(var)) {
                    self.read(key(var), self.cur)
                } else if matches!(var.ty, Type::Array { .. } | Type::Struct { .. }) {
                    // A variable whose type is array or struct has no single MIR value: using
                    // it here means its address (array-to-pointer decay for arrays; struct
                    // addresses are the only way to touch a struct by value). Match Java's
                    // AstBuilder, which inserts Decay nodes that the checker doesn't model
                    // for every lvalue that reaches a value context.
                    self.address_of_var(var)
                } else {
                    let addr = self.address_of_var(var);
                    let instr = Instr {
                        op: Op::Load { is_volatile: false }, ty: mtype_of(&var.ty, self.sizes),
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
                        ops: vec![Value::constant(t, 0), x],
                        pos, block: None,
                    },
                    a::UnOp::Not => Instr {
                        op: Op::Bin(BinOp::Xor), ty: t,
                        ops: vec![x, Value::constant(t, -1)],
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
                let t = mtype_of(ty, self.sizes);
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
                    // An enum value has the underlying int's size + signedness.
                    Type::Enum { signed_values, .. } => a::IntType::new(
                        (self.sizes.of(&operand.ty()) * 8).max(8) as u8,
                        signed_values,
                    ),
                    other => panic!("convert from {}", other.name()),
                };
                self.convert(x, &from, ty, pos)
            }
            Expr::ToEnum { operand, display, signed_values, .. } => {
                // The result type is the enum's underlying integer (Java represents enum
                // objects as `Int(enumDef)` with bits = `EnumDef.valueType().size() * 8`).
                // Convert the operand to that integer type.
                let x = self.value(operand).expect("to-enum operand");
                let from = match operand.ty() {
                    Type::Int(it) => it,
                    Type::Enum { signed_values, .. } => a::IntType::new(
                        (self.sizes.of(&operand.ty()) * 8).max(8) as u8,
                        signed_values,
                    ),
                    other => panic!("to-enum from {}", other.name()),
                };
                let bits = (self.sizes.of(&Type::Enum {
                    display: display.clone(), signed_values: *signed_values,
                }) * 8).max(8) as u8;
                let to = a::IntType::new(bits, *signed_values);
                self.convert(x, &from, &to, pos)
            }
            Expr::Assign { target, value, pos } => {
                // Struct-to-struct assignment returns None (the Copy instruction has no
                // scalar value). Statement-level Expr handles that fine; a nested use would
                // be a C error (struct assignment isn't an rvalue in C89, and dampf only
                // sees it at statement level), so a None here propagates out as Option.
                return self.assign(target, value, pos.clone());
            }
            Expr::PostIncDec { target, increment, step, pos } => {
                self.post_inc_dec(target, *increment, *step, pos.clone())
            }
            Expr::Call { callee: _, label, param_types: _, args, ty, pos } => {
                let callee = match label {
                    Some(l) => mir_label(l),
                    None => panic!("indirect Call not supported in Lower"),
                };
                let call_ty = mtype_of(ty, self.sizes);
                let mut ops: Vec<Value> = Vec::with_capacity(args.len());
                for a in args {
                    ops.push(self.value(a).expect("call arg"));
                }
                let call = Instr { op: Op::Call { callee }, ty: call_ty, ops,
                    pos: pos.clone(), block: None };
                Value::Instr(self.emit(call))
            }
            Expr::AddressOf { lvalue, .. } => self.address_of(lvalue),
            Expr::Decay { array, .. } => self.address_of(array),
            Expr::Index { ty, .. } | Expr::Member { ty, .. } | Expr::Deref { ty, .. } => {
                // Array/struct type: no value, use the address (implicit decay / struct by
                // address). Matches Java, which uses Decay/the address path for these.
                if matches!(ty, Type::Array { .. } | Type::Struct { .. }) {
                    return Some(self.address_of(e));
                }
                let addr = self.address_of(e);
                let is_vol = is_volatile(e);
                let load = Instr { op: Op::Load { is_volatile: is_vol }, ty: mtype_of(ty, self.sizes),
                    ops: vec![addr], pos, block: None };
                Value::Instr(self.emit(load))
            }
            Expr::PointerAdd { pointer, offset, subtract, ty, .. } => {
                let ptr = self.value(pointer).expect("ptr add base");
                let off = self.value(offset).expect("ptr add offset");
                let off = self.promote_to_i32(off, &offset.ty(), pos.clone());
                let scale = pointee_size(ty, self.sizes);
                let bytes = self.scaled(off, scale, pos.clone());
                let bytes = if *subtract {
                    let neg = Instr { op: Op::Bin(BinOp::Sub), ty: MType::I32,
                        ops: vec![Value::constant(MType::I32, 0), bytes],
                        pos: pos.clone(), block: None };
                    Value::Instr(self.emit(neg))
                } else { bytes };
                let add = Instr { op: Op::PtrAdd, ty: MType::Ptr,
                    ops: vec![ptr, bytes], pos, block: None };
                Value::Instr(self.emit(add))
            }
            Expr::LvalueCompoundAssign { .. } => {
                panic!("LvalueCompoundAssign should have been expanded to a Block by the parser")
            }
            Expr::Unsupported { name, ty, const_value, pos, operands, .. } => {
                // Rust frontend's catch-all for shapes AstDump drops: PointerDiff,
                // PointerCast, PointerToInt, BranchHint, FunctionName, String. Children are
                // kept on `operands` so Lower can reproduce the matching MIR.
                match *name {
                    "PointerCast" => {
                        // Pointer-to-pointer cast (e.g. `(uint8_t *)(void *)p`): no-op, Java
                        // emits no instruction. Int-to-pointer gets a `Cast(IntToPtr)`
                        // (the `inttoptr` the printer renders).
                        if let Some(op) = operands.first() {
                            if matches!(op.ty(), Type::Pointer { .. } | Type::Array { .. }) {
                                return self.value(op);
                            }
                        }
                        let src = if let Some(v) = const_value {
                            Value::constant(MType::I32, *v)
                        } else if let Some(op) = operands.first() {
                            let v = self.value(op).expect("PointerCast operand");
                            self.promote_to_i32(v, &op.ty(), pos.clone())
                        } else {
                            panic!("PointerCast without operand or const_value");
                        };
                        let cast = Instr {
                            op: Op::Cast(CastKind::IntToPtr), ty: MType::Ptr,
                            ops: vec![src], pos: pos.clone(), block: None,
                        };
                        return Some(Value::Instr(self.emit(cast)));
                    }
                    "PointerToInt" => {
                        // Pointer → i32 (or u32). Emit a `Cast(PtrToInt)` to i32 — matches
                        // Java's `Expr.PointerToInt` lowering.
                        let op = operands.first().expect("PointerToInt operand");
                        let v = self.value(op).expect("PointerToInt operand value");
                        let cast = Instr {
                            op: Op::Cast(CastKind::PtrToInt), ty: MType::I32,
                            ops: vec![v], pos: pos.clone(), block: None,
                        };
                        return Some(Value::Instr(self.emit(cast)));
                    }
                    "PointerDiff" => {
                        // `p - q` where both are pointers: lower both to i32 (PtrToInt),
                        // subtract, then divide by the pointee's size. Matches Java's
                        // `Expr.PointerDiff` which does `(l - r) / sizeof(*p)`.
                        let l_expr = operands.get(0).expect("PointerDiff left");
                        let r_expr = operands.get(1).expect("PointerDiff right");
                        let l = self.value(l_expr).expect("PointerDiff left value");
                        let r = self.value(r_expr).expect("PointerDiff right value");
                        let l_i = Instr { op: Op::Cast(CastKind::PtrToInt), ty: MType::I32,
                            ops: vec![l], pos: pos.clone(), block: None };
                        let r_i = Instr { op: Op::Cast(CastKind::PtrToInt), ty: MType::I32,
                            ops: vec![r], pos: pos.clone(), block: None };
                        let li = Value::Instr(self.emit(l_i));
                        let ri = Value::Instr(self.emit(r_i));
                        let sub = Instr { op: Op::Bin(BinOp::Sub), ty: MType::I32,
                            ops: vec![li, ri], pos: pos.clone(), block: None };
                        let diff = Value::Instr(self.emit(sub));
                        let scale = pointee_size(&l_expr.ty(), self.sizes);
                        if scale <= 1 { return Some(diff); }
                        let div = Instr { op: Op::Bin(BinOp::Sdiv), ty: MType::I32,
                            ops: vec![diff, Value::constant(MType::I32, scale as i64)],
                            pos: pos.clone(), block: None };
                        return Some(Value::Instr(self.emit(div)));
                    }
                    "BranchHint" => {
                        // Java folds likely/unlikely into a Branch's hint, not a value.
                        // In a value context, the hint is transparent — return the
                        // underlying condition's value directly (zext to i32 for use as a
                        // boolean, matching Java's zero/one promotion).
                        let op = operands.first().expect("BranchHint operand");
                        return self.value(op);
                    }
                    "String" => {
                        // A string literal in a value context decays to a pointer to its
                        // hidden global's first byte. The frontend attached the global as
                        // the first operand.
                        if let Some(Expr::Var { var, .. }) = operands.first() {
                            return Some(self.address_of_var(var));
                        }
                    }
                    "FunctionName" => {
                        // The callee of a direct call is lowered via `Call.label`; a bare
                        // FunctionName in a value context would mean an indirect reference,
                        // which the lowering slice does not yet model.
                    }
                    _ => {}
                }
                let _ = ty;
                panic!("Unsupported Expr: {name}")
            }
        })
    }

    /// Extends a narrow integer value to i32. Matches C's integer-promotion rule used
    /// implicitly for index expressions and pointer offsets. Also widens an enum whose
    /// underlying integer is narrower than i32.
    fn promote_to_i32(&mut self, v: Value, ty: &Type, pos: SourcePos) -> Value {
        let (bits, signed) = match ty {
            Type::Int(it) => (it.bits, it.signed),
            Type::Enum { signed_values, .. } => ((self.sizes.of(ty) * 8) as u8, *signed_values),
            _ => return v,
        };
        if bits >= 32 { return v; }
        // Constant-fold the extension, matching Java `Lower.convert`'s Const arm. Without
        // this, the frontend-inserted `i.index()` for e.g. `pair[k]` with a tracked
        // `k = Const(0)` emits `zext i8 0 to i32` instead of `Const(i32, 0)`, which Java
        // never produces and which only post-opt folding removes.
        if let Value::Const { ty: from_ty, bits: raw, .. } = v {
            let v32 = if signed { from_ty.signed(raw) } else { from_ty.wrap(raw) };
            return Value::constant(MType::I32, v32);
        }
        let kind = if signed { CastKind::Sext } else { CastKind::Zext };
        let i = Instr { op: Op::Cast(kind), ty: MType::I32, ops: vec![v], pos, block: None };
        Value::Instr(self.emit(i))
    }

    fn scaled(&mut self, v: Value, size: u32, pos: SourcePos) -> Value {
        if size == 1 { return v; }
        let mul = Instr { op: Op::Bin(BinOp::Mul), ty: MType::I32,
            ops: vec![v, Value::constant(MType::I32, size as i64)], pos, block: None };
        Value::Instr(self.emit(mul))
    }

    /// Address of an lvalue (Var, Deref, Index, Member). Mirrors Java `Lower.address`.
    fn address_of(&mut self, lv: &Expr) -> Value {
        let pos = lv.pos().clone();
        match lv {
            Expr::Var { var, .. } => {
                if self.ssa.contains(&key(var)) {
                    panic!("the address of SSA variable {}", var.name);
                }
                self.address_of_var(var)
            }
            Expr::Deref { pointer, .. } => self.value(pointer).expect("deref ptr"),
            Expr::Index { base, index, ty, .. } => {
                // Arrays are "in place" — &a[i] computes from the array's address. A pointer
                // value is itself a pointer; use its value directly.
                let base_val = match base.ty() {
                    Type::Array { .. } => self.address_of(base),
                    _ => self.value(base).expect("index base"),
                };
                let idx = self.value(index).expect("index value");
                let idx = self.promote_to_i32(idx, &index.ty(), pos.clone());
                let size = self.sizes.of(ty) as u32;
                let bytes = self.scaled(idx, size, pos.clone());
                let add = Instr { op: Op::PtrAdd, ty: MType::Ptr,
                    ops: vec![base_val, bytes], pos, block: None };
                Value::Instr(self.emit(add))
            }
            Expr::Member { base, field, pos, .. } => {
                // `base.field`: &base + field_offset. The Rust AST drops offsets, so look them
                // up by field name in `Program.struct_fields` (populated by the parser).
                // For `p->field` the parser inserts a Deref(p) first and wraps that in a
                // Member, so `base` is always a struct-typed lvalue here.
                let base_addr = self.address_of(base);
                let off = self.member_offset(&base.ty(), field);
                if off == 0 { base_addr } else {
                    let add = Instr { op: Op::PtrAdd, ty: MType::Ptr,
                        ops: vec![base_addr, Value::constant(MType::I32, off as i64)],
                        pos: pos.clone(), block: None };
                    Value::Instr(self.emit(add))
                }
            }
            // A string literal used as an lvalue (via address-taking of the whole thing
            // or array-to-pointer decay in an init) lowers to the hidden global's address.
            Expr::Unsupported { name: "String", operands, .. } => {
                if let Some(Expr::Var { var, .. }) = operands.first() {
                    return self.address_of_var(var);
                }
                panic!("String Unsupported without its hidden-global operand");
            }
            _ => panic!("not an lvalue: {:?}", lv),
        }
    }

    fn compare(&mut self, e: &Expr) -> Option<Value> {
        let (op, left, right, pos) = match e {
            Expr::Binary { op, left, right, pos, .. } => (op, left, right, pos.clone()),
            _ => return None,
        };
        let l = self.value(left).expect("cmp left");
        let r = self.value(right).expect("cmp right");
        let signed = mtype_signed(&left.ty());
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
            return Value::constant(t, v);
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
            ops: vec![Value::constant(MType::I32, 1), Value::constant(MType::I32, 0)],
            pos, block: None,
        };
        Value::Instr(self.mf.add(join, phi))
    }

    fn assign(&mut self, target: &Expr, value: &Expr, pos: SourcePos) -> Option<Value> {
        // Scalar SSA var: just rebind.
        if let Expr::Var { var, .. } = target {
            if self.ssa.contains(&key(var)) {
                let x = self.value(value)?;
                self.write(key(var), self.cur, x.clone());
                return Some(x);
            }
        }
        // Struct-to-struct copy: a MIR Copy of size(target.type()). The Rust frontend's AST
        // cannot represent struct values today, so this branch is unreachable for now.
        if !matches!(target.ty(), Type::Int(_) | Type::Pointer { .. } | Type::Enum { .. }) {
            let to = self.address_of(target);
            let from = self.address_of(value);
            let sz = self.sizes.of(&target.ty());
            let cp = Instr { op: Op::Copy { size: sz }, ty: MType::Void,
                ops: vec![to, from], pos, block: None };
            self.emit(cp);
            return None;
        }
        // Scalar lvalue (var-in-memory, index, deref, member): store through the address.
        let addr = self.address_of(target);
        let x = self.value(value)?;
        let is_vol = is_volatile(target);
        let instr = Instr {
            op: Op::Store { is_volatile: is_vol }, ty: MType::Void,
            ops: vec![addr, x.clone()], pos, block: None,
        };
        self.emit(instr);
        Some(x)
    }

    fn post_inc_dec(&mut self, target: &Expr, increment: bool, step: i32, pos: SourcePos) -> Value {
        // Scalar SSA var: inc/dec the value binding.
        if let Expr::Var { var, .. } = target {
            if self.ssa.contains(&key(var)) {
                let t = mtype_of(&var.ty, self.sizes);
                let old = self.read(key(var), self.cur);
                let new = self.stepped(old.clone(), &var.ty, increment, step, pos.clone());
                let _ = t;
                self.write(key(var), self.cur, new);
                return old;
            }
        }
        // Any addressable lvalue: load, inc/dec, store.
        let addr = self.address_of(target);
        let ty = target.ty();
        let t = mtype_of(&ty, self.sizes);
        let is_vol = is_volatile(target);
        let old_instr = Instr {
            op: Op::Load { is_volatile: is_vol }, ty: t,
            ops: vec![addr.clone()], pos: pos.clone(), block: None,
        };
        let old = Value::Instr(self.emit(old_instr));
        let new = self.stepped(old.clone(), &ty, increment, step, pos.clone());
        let store = Instr {
            op: Op::Store { is_volatile: is_vol }, ty: MType::Void,
            ops: vec![addr, new], pos, block: None,
        };
        self.emit(store);
        old
    }

    fn stepped(&mut self, old: Value, ty: &Type, increment: bool, step: i32, pos: SourcePos) -> Value {
        if matches!(ty, Type::Pointer { .. }) {
            // Scale by the pointee's byte size (`p++` on `int16_t *` steps 2 bytes).
            let delta = (if increment { step } else { -step }) * pointee_size(ty, self.sizes) as i32;
            let add = Instr { op: Op::PtrAdd, ty: MType::Ptr,
                ops: vec![old, Value::constant(MType::I32, delta as i64)],
                pos, block: None };
            Value::Instr(self.emit(add))
        } else {
            let t = mtype_of(ty, self.sizes);
            let i = Instr {
                op: Op::Bin(if increment { BinOp::Add } else { BinOp::Sub }),
                ty: t,
                ops: vec![old, Value::constant(t, step as i64)],
                pos, block: None,
            };
            Value::Instr(self.emit(i))
        }
    }

    /// DAMPF_RANGE(v, lo, hi): emit `cmp + Branch` pairs that lead to an `unreachable` block
    /// when `v` is outside `lo..hi`. Matches `dampf.mir.Lower.rangeHint`.
    fn range_hint(&mut self, var: &Rc<a::Variable>, lo: i64, hi: i64, pos: SourcePos) {
        let (bits, signed) = match &var.ty {
            Type::Int(it) => (it.bits, it.signed),
            Type::Enum { signed_values, .. } => ((self.sizes.of(&var.ty) * 8) as u8, *signed_values),
            _ => return,
        };
        let (tmin, tmax): (i64, i64) = match (bits, signed) {
            (8, true) => (-128, 127),
            (8, false) => (0, 255),
            (16, true) => (-32768, 32767),
            (16, false) => (0, 65535),
            (32, true) => (-2147483648, 2147483647),
            (32, false) => (0, 4294967295),
            _ => return,
        };
        let do_low = lo > tmin;
        let do_high = hi < tmax;
        if !do_low && !do_high { return; }
        let mt = mtype_of(&var.ty, self.sizes);
        let bad = self.mf.new_block(Some("hint"));
        if do_low {
            let read = self.read_var_value(var, pos.clone());
            let cmp = Instr {
                op: Op::Cmp(if signed { Pred::Sge } else { Pred::Uge }),
                ty: MType::I1,
                ops: vec![read, Value::constant(mt, lo)],
                pos: pos.clone(), block: None,
            };
            let c = Value::Instr(self.emit(cmp));
            let ok = self.mf.new_block(Some("range"));
            let br = Instr { op: Op::Branch { if_true: ok, if_false: bad, hint: BranchHint::None },
                ty: MType::Void, ops: vec![c], pos: pos.clone(), block: None };
            self.emit(br);
            self.seal(ok);
            self.cur = ok;
        }
        if do_high {
            let read = self.read_var_value(var, pos.clone());
            let cmp = Instr {
                op: Op::Cmp(if signed { Pred::Sle } else { Pred::Ule }),
                ty: MType::I1,
                ops: vec![read, Value::constant(mt, hi)],
                pos: pos.clone(), block: None,
            };
            let c = Value::Instr(self.emit(cmp));
            let ok = self.mf.new_block(Some("range"));
            let br = Instr { op: Op::Branch { if_true: ok, if_false: bad, hint: BranchHint::None },
                ty: MType::Void, ops: vec![c], pos: pos.clone(), block: None };
            self.emit(br);
            self.seal(ok);
            self.cur = ok;
        }
        let back = self.cur;
        self.cur = bad;
        let u = Instr { op: Op::Unreachable, ty: MType::Void, ops: vec![], pos: pos.clone(), block: None };
        self.emit(u);
        self.seal(bad);
        self.cur = back;
    }

    /// Load `var`'s current value (SSA read for an SSA variable, Load for an addressed one).
    fn read_var_value(&mut self, var: &Rc<a::Variable>, pos: SourcePos) -> Value {
        if self.ssa.contains(&key(var)) {
            self.read(key(var), self.cur)
        } else {
            let addr = self.address_of_var(var);
            let instr = Instr {
                op: Op::Load { is_volatile: false },
                ty: mtype_of(&var.ty, self.sizes),
                ops: vec![addr], pos, block: None,
            };
            Value::Instr(self.emit(instr))
        }
    }

    fn address_of_var(&self, var: &Rc<a::Variable>) -> Value {
        if let Some(s) = self.slot_of.get(&key(var)) {
            Value::SlotAddr(*s)
        } else {
            Value::GlobalAddr(mir_label(&var.label))
        }
    }

    /// Byte offset of `field` in struct `ty`. Returns 0 if the struct body is unknown (a
    /// forward declaration whose fields never land in `struct_fields`) — matches the
    /// permissive lookup in the Rust parser's `field_type`.
    fn member_offset(&self, ty: &Type, field: &str) -> i32 {
        let name = match ty {
            Type::Struct { name } => name,
            _ => return 0,
        };
        if let Some(fields) = self.struct_fields.get(name) {
            for (fname, _, off) in fields {
                if fname == field { return *off; }
            }
        }
        0
    }
}

/// Byte size of a pointer's pointee — the factor used to scale `+1` on a pointer.
/// `ty` is the Pointer expression's type. Pointer-to-array keeps the full array size (so
/// `t++` on `uint8_t (*t)[4]` advances by 4 bytes, matching C's pointer arithmetic rules).
fn pointee_size(ty: &Type, sizes: &TypeSizes) -> u32 {
    match ty {
        Type::Pointer { target, .. } => match target.as_ref() {
            Type::Void => 1,
            t => sizes.of(t) as u32,
        },
        _ => 1,
    }
}

/// Whether the lvalue accesses volatile memory. Mirrors Java `Lower.isVolatile`.
fn is_volatile(lv: &Expr) -> bool {
    match lv {
        Expr::Deref { pointer, .. } => matches!(pointer.ty(),
            Type::Pointer { volatile_target, .. } if volatile_target),
        Expr::Index { base, .. } => matches!(base.ty(),
            Type::Pointer { volatile_target, .. } if volatile_target),
        Expr::Member { base, .. } => is_volatile(base),
        _ => false,
    }
}

fn value_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Const { ty: t1, bits: b1, .. }, Value::Const { ty: t2, bits: b2, .. }) => t1 == t2 && b1 == b2,
        (Value::Param(x), Value::Param(y)) => x == y,
        (Value::GlobalAddr(x), Value::GlobalAddr(y)) => x == y,
        (Value::SlotAddr(x), Value::SlotAddr(y)) => x == y,
        (Value::Undef(t1), Value::Undef(t2)) => t1 == t2,
        (Value::Instr(x), Value::Instr(y)) => x == y,
        _ => false,
    }
}

