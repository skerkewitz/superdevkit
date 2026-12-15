//! Inlining. Direct port of `dampf.mir.Inline`.
//!
//! A call of a small function is replaced by a copy of its body. On the 65816 a call costs
//! about 30 cycles besides the work (JSL and RTL, the arguments copied into the callee's
//! frame, the result copied back), and after inlining the other passes see both sides: a
//! comparison the callee returns as a truth value becomes the caller's branch, loads of the
//! same field are shared, and so on.
//!
//! Inlined are functions of at most [`SMALL`] instructions, and functions with a single
//! call site of at most [`SINGLE`] instructions, or [`SINGLE_IN_LOOP`] where that call lies
//! in a loop of the caller and the callee has no loop of its own (the call is paid in every
//! round), as long as the caller stays below [`CALLER_LIMIT`]. Callees are inlined
//! bottom-up: the call graph has no cycles, so the leaves first, then the functions that
//! called them.
//!
//! `simplify` runs on a function after something was inlined into it, before it is
//! considered for inlining into its callers: its size is then that of the simplified body.
//!
//! A phi's `phi_known` range (Java: `Instr.Phi#known`) is copied from the callee onto the
//! new phi in the caller — Java's comment on it still applies: the copy takes the same
//! values, so what a pass knew of them still holds (an induction variable's range, without
//! which the inlined loop would index with a 24-bit pointer).

use crate::cfg;
use crate::loops;
use crate::mir::*;
use crate::pass_limit::PassLimit;
use dampfr_frontend::collections::HashMap;

pub const SMALL: usize = 60;
pub const SINGLE: usize = 150;
pub const SINGLE_IN_LOOP: usize = 600;
pub const CALLER_LIMIT: usize = 1500;

/// Runs module-level Inline. Returns whether anything was inlined. `simplify` runs on a
/// function (by index into `m.functions`) after something was inlined into it, before its
/// callers decide — matches Java's `r::function` callback. The module is passed so the
/// callback can run passes that need `&Module` (Licm, Gvn, ConstLoads). Each inlined call is one
/// application of `limit`.
pub fn run(m: &mut Module, mut simplify: impl FnMut(&mut Module, usize), limit: &PassLimit) -> bool {
    // Count call sites for every callee across the whole module.
    let mut sites: HashMap<String, usize> = HashMap::default();
    for f in &m.functions {
        for b in &f.blocks {
            for iid in &b.instrs {
                if let Op::Call { callee } = &f.nodes[iid.0].op {
                    *sites.entry(callee.clone()).or_insert(0) += 1;
                }
            }
        }
    }

    let order_idx = order(m);
    let mut changed = false;
    let mut counter: usize = 0;
    for i in order_idx {
        if m.functions[i].name.is_empty() {
            continue;
        }
        if m.functions[i].is_asm {
            continue;
        }
        let mut into = false;
        let mut again = true;
        while again {
            again = false;
            let f_name = m.functions[i].name.clone();
            // Snapshot block ids; we walk them, but inlining may add blocks.
            let block_ids: Vec<BlockId> =
                (0..m.functions[i].blocks.len()).map(BlockId).collect();
            'outer: for b in block_ids {
                // Snapshot instrs in `b`; inlining replaces `b`'s tail.
                let instrs: Vec<InstrId> = m.functions[i].blocks[b.0].instrs.clone();
                for iid in instrs {
                    // Did `b` still own the instr? `remove_from_block` sets block = None.
                    if m.functions[i].nodes[iid.0].block != Some(b) {
                        continue;
                    }
                    let callee_name = match &m.functions[i].nodes[iid.0].op {
                        Op::Call { callee } => callee.clone(),
                        _ => continue,
                    };
                    let callee_idx = match m.by_name.get(&callee_name).copied() {
                        Some(j) => j,
                        None => continue,
                    };
                    if callee_idx == i {
                        continue; // never inline a function into itself
                    }
                    if m.functions[callee_idx].is_asm {
                        continue;
                    }
                    let n = size(&m.functions[callee_idx]);
                    let one_site = sites.get(&callee_name).copied().unwrap_or(0) == 1;
                    let single = one_site
                        && (n <= SINGLE
                            || (n <= SINGLE_IN_LOOP
                                && in_loop(&m.functions[i], b)
                                && loops::find(&m.functions[callee_idx]).is_empty()));
                    let small = n <= SMALL || single;
                    if !small {
                        continue;
                    }
                    if size(&m.functions[i]) + n > CALLER_LIMIT || !limit.allows() {
                        continue;
                    }
                    inline(m, i, iid, callee_idx, counter);
                    counter += 1;
                    limit.count(&format!("Inline {callee_name}"), &f_name);
                    changed = true;
                    into = true;
                    again = true;
                    break 'outer;
                }
            }
        }
        if into {
            // Simplify the caller before it is considered for inlining into its own callers.
            simplify(m, i);
        }
    }
    changed
}

/// Number of instructions in `f`.
pub(crate) fn size(f: &Function) -> usize {
    let mut n = 0;
    for b in &f.blocks {
        n += b.instrs.len();
    }
    n
}

fn in_loop(f: &Function, b: BlockId) -> bool {
    for l in loops::find(f) {
        if l.contains(b) {
            return true;
        }
    }
    false
}

/// Functions in callees-before-callers order (DFS postorder across the call graph). An
/// unknown callee (external) is treated as a leaf.
fn order(m: &Module) -> Vec<usize> {
    let n = m.functions.len();
    let mut out: Vec<usize> = Vec::with_capacity(n);
    let mut seen = vec![false; n];
    for i in 0..n {
        visit(m, i, &mut seen, &mut out);
    }
    out
}

fn visit(m: &Module, i: usize, seen: &mut Vec<bool>, out: &mut Vec<usize>) {
    if seen[i] {
        return;
    }
    seen[i] = true;
    // Collect callees in textual order (matches Java's iteration over blocks/instrs).
    let mut callees: Vec<usize> = Vec::new();
    for b in &m.functions[i].blocks {
        for iid in &b.instrs {
            if let Op::Call { callee } = &m.functions[i].nodes[iid.0].op {
                if let Some(&j) = m.by_name.get(callee) {
                    callees.push(j);
                }
            }
        }
    }
    for j in callees {
        visit(m, j, seen, out);
    }
    out.push(i);
}

/// Replaces the call `call_iid` in function `caller_idx` by a copy of `callee_idx`'s body.
/// `counter` feeds the tag that disambiguates slot and block names across sites.
fn inline(m: &mut Module, caller_idx: usize, call_iid: InstrId, callee_idx: usize, counter: usize) {
    // Clone the pieces of the callee we need (nodes, blocks, params, slots, name). This
    // leaves `m.functions[callee_idx]` untouched: a further site of the same callee on a
    // later caller still inlines the original body.
    let callee: Function = m.functions[callee_idx].clone();

    // Caller is pulled out so we can mutate it freely; we'll put it back at the end.
    let placeholder = Function::new(String::new(), MType::Void, None);
    let mut f: Function = std::mem::replace(&mut m.functions[caller_idx], placeholder);

    let call_pos = f.nodes[call_iid.0].pos.clone();
    let call_ty = f.nodes[call_iid.0].ty;
    let call_ops: Vec<Value> = f.nodes[call_iid.0].ops.clone();
    let b = f.nodes[call_iid.0].block.expect("call not in a block");

    let raw = callee.name.strip_prefix('_').unwrap_or(&callee.name).to_string();
    let tag = format!("{}{}", raw, counter);

    // --- 1. The code after the call moves to a new block `cont`. b's successors now
    //        come from `cont`.
    let cont = f.new_block(Some(&format!("after_{}", tag)));
    let at = f.blocks[b.0]
        .instrs
        .iter()
        .position(|i| *i == call_iid)
        .expect("call not in its block");
    // Move every instr from `at+1 .. end` into `cont`, in order.
    let after: Vec<InstrId> = f.blocks[b.0].instrs.drain(at + 1..).collect();
    // Remove the call itself from `b`.
    f.blocks[b.0].instrs.remove(at); // call_iid
    f.nodes[call_iid.0].block = None;
    for iid in &after {
        f.nodes[iid.0].block = Some(cont);
    }
    f.blocks[cont.0].instrs = after;

    // The old terminator (now in `cont`) still has b as the predecessor added by `f.add`
    // in the lower; move that pred entry (and the phi operand indices) from b to cont in
    // every successor.
    let cont_term = f.terminator(cont);
    if let Some(tid) = cont_term {
        let succs = f.successors_of(tid);
        for s in succs {
            for p in &mut f.blocks[s.0].preds {
                if *p == b {
                    *p = cont;
                }
            }
            let instrs_s: Vec<InstrId> = f.blocks[s.0].instrs.clone();
            for iid in instrs_s {
                if let Op::Phi { from } = &mut f.nodes[iid.0].op {
                    for q in from.iter_mut() {
                        if *q == b {
                            *q = cont;
                        }
                    }
                } else {
                    break;
                }
            }
        }
    }

    // --- 2. The callee's values, slots and blocks, copied.
    let mut map: HashMap<usize, Value> = HashMap::default(); // callee InstrId.0 -> caller Value
    let mut param_map: HashMap<usize, Value> = HashMap::default(); // callee ParamId.0 -> caller Value
    for (k, _p) in callee.params.iter().enumerate() {
        param_map.insert(k, call_ops[k].clone());
    }

    let mut slot_map: HashMap<usize, SlotId> = HashMap::default();
    for (k, s) in callee.slots.iter().enumerate() {
        let new_name = format!("{}_{}", s.name, tag);
        let new_id = f.add_slot(new_name, s.size);
        slot_map.insert(k, new_id);
    }

    // One new block per callee block, created in callee's block order.
    let mut block_map: HashMap<usize, BlockId> = HashMap::default();
    for (k, cb) in callee.blocks.iter().enumerate() {
        let hint = strip_block_prefix(&cb.name);
        let full_hint = format!("{}_{}", tag, hint);
        let nb = f.new_block(Some(&full_hint));
        block_map.insert(k, nb);
    }

    // --- 3. Copy instructions and collect return operands for the result phi.
    //
    // Phis in the caller for the result value: one operand per return in the callee. We
    // build it with raw blocks and set operands in a second pass once every callee instr
    // has a mapped id.
    let mut result_from: Vec<BlockId> = Vec::new();
    let mut result_ops: Vec<Value> = Vec::new();

    for (ck, cb) in callee.blocks.iter().enumerate() {
        let nb = block_map[&ck];
        for ciid in &cb.instrs {
            let cnode = &callee.nodes[ciid.0];
            // Build the copy of this instruction in the caller. Operands are still the
            // callee's values; they get resolved in step 4.
            let new_op: Op = match &cnode.op {
                Op::Bin(x) => Op::Bin(*x),
                Op::Cmp(p) => Op::Cmp(*p),
                Op::Cast(k) => Op::Cast(*k),
                Op::PtrAdd => Op::PtrAdd,
                Op::Load { is_volatile } => Op::Load { is_volatile: *is_volatile },
                Op::Store { is_volatile } => Op::Store { is_volatile: *is_volatile },
                Op::Copy { size } => Op::Copy { size: *size },
                Op::Call { callee: cname } => Op::Call { callee: cname.clone() },
                Op::Phi { from } => {
                    let new_from: Vec<BlockId> = from.iter().map(|b| block_map[&b.0]).collect();
                    Op::Phi { from: new_from }
                }
                Op::Jump { target } => Op::Jump { target: block_map[&target.0] },
                Op::Branch { if_true, if_false, hint } => Op::Branch {
                    if_true: block_map[&if_true.0],
                    if_false: block_map[&if_false.0],
                    hint: *hint,
                },
                Op::Switch { cases, targets, otherwise } => Op::Switch {
                    cases: cases.clone(),
                    targets: targets.iter().map(|t| block_map[&t.0]).collect(),
                    otherwise: block_map[&otherwise.0],
                },
                Op::Ret => Op::Jump { target: cont },
                Op::Unreachable => Op::Unreachable,
            };
            // On a Ret, remember the return operand for the result phi. Must do this
            // before pushing (we need the index of the new block).
            let was_ret = matches!(cnode.op, Op::Ret);
            let ret_op: Option<Value> = if was_ret && call_ty != MType::Void {
                if cnode.ops.is_empty() {
                    Some(Value::Undef(call_ty))
                } else {
                    Some(cnode.ops[0].clone())
                }
            } else {
                None
            };

            let new_ops: Vec<Value> = if was_ret {
                // Jump has no operands.
                Vec::new()
            } else {
                cnode.ops.clone()
            };

            let new_instr = Instr {
                op: new_op,
                ty: cnode.ty,
                ops: new_ops,
                pos: cnode.pos.clone(),
                block: Some(nb),
            };
            let new_id = InstrId(f.nodes.len());
            f.nodes.push(new_instr);
            f.blocks[nb.0].instrs.push(new_id);
            // Carry Phi.known across (Java Inline.java comment: a range that depends on a
            // parameter's holds for every call site).
            if matches!(cnode.op, Op::Phi { .. }) {
                if let Some(k) = callee.phi_known.get(ciid).copied() {
                    f.phi_known.insert(new_id, k);
                }
            }
            map.insert(ciid.0, Value::Instr(new_id));

            if let Some(rv) = ret_op {
                result_from.push(nb);
                result_ops.push(rv);
            }
        }
    }

    // --- 4. Fix up operand references in every copied instruction. Phi operands may
    //        refer to instructions in later blocks, so do this as a second pass.
    for ck in 0..callee.blocks.len() {
        let nb = block_map[&ck];
        let instrs_nb: Vec<InstrId> = f.blocks[nb.0].instrs.clone();
        for iid in instrs_nb {
            let old_ops: Vec<Value> = f.nodes[iid.0].ops.clone();
            let new_ops: Vec<Value> = old_ops
                .into_iter()
                .map(|v| resolve(v, &map, &param_map, &slot_map))
                .collect();
            f.nodes[iid.0].ops = new_ops;
        }
    }

    // Register pred edges for the new terminators of each copied block.
    for ck in 0..callee.blocks.len() {
        let nb = block_map[&ck];
        if let Some(tid) = f.terminator(nb) {
            let succs = f.successors_of(tid);
            for s in succs {
                f.blocks[s.0].preds.push(nb);
            }
        }
    }

    // --- 5. Terminator of `b`: jump into the mapped callee entry.
    let entry = block_map[&callee.entry().0];
    let jump = Instr {
        op: Op::Jump { target: entry },
        ty: MType::Void,
        ops: Vec::new(),
        pos: call_pos.clone(),
        block: Some(b),
    };
    let jump_id = InstrId(f.nodes.len());
    f.nodes.push(jump);
    f.blocks[b.0].instrs.push(jump_id);
    f.blocks[entry.0].preds.push(b);

    // --- 6. Build the result value and replace the call's uses.
    let value: Option<Value> = if call_ty == MType::Void {
        None
    } else if result_from.is_empty() {
        // The callee never returns. Any user sees Undef.
        Some(Value::Undef(call_ty))
    } else {
        // Build a phi in `cont` carrying every return's value.
        let resolved_ops: Vec<Value> = result_ops
            .into_iter()
            .map(|v| resolve(v, &map, &param_map, &slot_map))
            .collect();
        let phi = Instr {
            op: Op::Phi { from: result_from },
            ty: call_ty,
            ops: resolved_ops,
            pos: call_pos.clone(),
            block: Some(cont),
        };
        let pid = InstrId(f.nodes.len());
        f.nodes.push(phi);
        // Phis go before the body of `cont`.
        f.blocks[cont.0].instrs.insert(0, pid);
        Some(Value::Instr(pid))
    };

    if let Some(v) = value {
        let mut replaced: HashMap<InstrId, Value> = HashMap::default();
        replaced.insert(call_iid, v);
        cfg::replace_uses(&mut f, &replaced);
    }

    // Put the caller back into the module.
    m.functions[caller_idx] = f;
}

fn resolve(
    v: Value,
    map: &HashMap<usize, Value>,
    params: &HashMap<usize, Value>,
    slots: &HashMap<usize, SlotId>,
) -> Value {
    match v {
        Value::Instr(iid) => match map.get(&iid.0) {
            Some(nv) => nv.clone(),
            None => Value::Instr(iid),
        },
        Value::Param(p) => params.get(&p.0).cloned().unwrap_or(Value::Param(p)),
        Value::SlotAddr(s) => match slots.get(&s.0) {
            Some(ns) => Value::SlotAddr(*ns),
            None => Value::SlotAddr(s),
        },
        other => other,
    }
}

fn strip_block_prefix(name: &str) -> String {
    // Match Java's replaceFirst("^b\\d+_?", "").
    let bytes = name.as_bytes();
    if bytes.first() != Some(&b'b') {
        return name.to_string();
    }
    let mut k = 1;
    while k < bytes.len() && bytes[k].is_ascii_digit() {
        k += 1;
    }
    if k == 1 {
        return name.to_string();
    }
    if k < bytes.len() && bytes[k] == b'_' {
        k += 1;
    }
    name[k..].to_string()
}
