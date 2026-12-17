//! MIR verifier. Direct port of `dampf.mir.Verifier`.
//!
//! Checks block structure, predecessor lists, phi shape, type rules per instruction, and the
//! SSA dominance rule (every definition dominates its use; for a phi operand, its definition
//! dominates the end of the predecessor the operand comes from).
//!
//! Run after lowering and after every pass so a broken pass is caught where it breaks
//! something, not three levels later as a wrong result.

use crate::mir::*;
use crate::printer::instr_text_bare;
use dampfr_frontend::collections::{HashMap, HashSet};

/// All violations in `module`, empty if the module is fine.
pub fn check(module: &Module) -> Vec<String> {
    let mut errors = Vec::new();
    for f in &module.functions {
        verify_function(module, f, &mut errors);
    }
    errors
}

/// Panics if `module` breaks a rule.
pub fn verify(module: &Module) {
    let errors = check(module);
    throw_if(&errors);
}

/// Panics if function `f` breaks a rule (for mid-pass per-function checks).
pub fn verify_fn(module: &Module, f: &Function) {
    let mut errors = Vec::new();
    verify_function(module, f, &mut errors);
    throw_if(&errors);
}

fn throw_if(errors: &[String]) {
    if !errors.is_empty() {
        let n = errors.len().min(20);
        panic!("MIR is broken:\n  {}", errors[..n].join("\n  "));
    }
}

fn error(f: &Function, b: Option<BlockId>, i: Option<InstrId>, message: &str, errors: &mut Vec<String>) {
    let mut s = f.name.clone();
    s.push(' ');
    if let Some(bid) = b {
        s.push_str(&f.blocks[bid.0].name);
        s.push_str(": ");
    }
    if let Some(iid) = i {
        s.push_str(&instr_text_bare(f, iid));
        s.push_str(": ");
    }
    s.push_str(message);
    errors.push(s);
}

fn verify_function(module: &Module, f: &Function, errors: &mut Vec<String>) {
    if f.blocks.is_empty() {
        error(f, None, None, "no blocks", errors);
        return;
    }

    // 1. Structure.
    for (bi, b) in f.blocks.iter().enumerate() {
        let bid = BlockId(bi);
        let instrs = &b.instrs;
        if instrs.is_empty() || !f.nodes[instrs.last().unwrap().0].op.is_terminator() {
            error(f, Some(bid), None, "does not end with a terminator", errors);
        }
        let mut phis_allowed = true;
        for (k, iid) in instrs.iter().enumerate() {
            let node = &f.nodes[iid.0];
            if node.block != Some(bid) {
                error(f, Some(bid), Some(*iid), "belongs to another block", errors);
            }
            if node.op.is_terminator() && k != instrs.len() - 1 {
                error(f, Some(bid), Some(*iid), "terminator in the middle of the block", errors);
            }
            let is_phi = matches!(node.op, Op::Phi { .. });
            if is_phi {
                if !phis_allowed {
                    error(f, Some(bid), Some(*iid), "phi after other instructions", errors);
                }
            } else {
                phis_allowed = false;
            }
            for s in f.successors_of(*iid) {
                if s.0 >= f.blocks.len() {
                    error(f, Some(bid), Some(*iid), "jumps to a block of another function", errors);
                }
            }
        }
    }

    // 2. Predecessors derived from terminators must match each block's `preds` list.
    let mut preds: HashMap<BlockId, Vec<BlockId>> = HashMap::default();
    for bi in 0..f.blocks.len() {
        preds.insert(BlockId(bi), Vec::new());
    }
    for bi in 0..f.blocks.len() {
        let bid = BlockId(bi);
        if let Some(t) = f.terminator(bid) {
            for s in f.successors_of(t) {
                preds.get_mut(&s).unwrap().push(bid);
            }
        }
    }
    for (bi, b) in f.blocks.iter().enumerate() {
        let bid = BlockId(bi);
        let declared = &b.preds;
        let derived = preds.get(&bid).unwrap();
        if !same_multiset(declared, derived) {
            error(
                f, Some(bid), None,
                &format!("predecessor list {} does not match the terminators {}",
                    render_blocks(f, declared), render_blocks(f, derived)),
                errors,
            );
        }
        for iid in &b.instrs {
            if let Op::Phi { from } = &f.nodes[iid.0].op {
                if !same_multiset(from, &b.preds) {
                    error(
                        f, Some(bid), Some(*iid),
                        &format!("phi operands come from {}, the predecessors are {}",
                            render_blocks(f, from), render_blocks(f, &b.preds)),
                        errors,
                    );
                }
            }
        }
    }

    // 3. Reachability and dominators.
    let dom = dominators(f);
    for bi in 0..f.blocks.len() {
        let bid = BlockId(bi);
        if !dom.contains_key(&bid) {
            error(f, Some(bid), None, "unreachable", errors);
        }
    }

    // 4. Index instructions by (block, position in block) for the SSA check.
    let mut index: HashMap<InstrId, (BlockId, usize)> = HashMap::default();
    for (bi, b) in f.blocks.iter().enumerate() {
        let bid = BlockId(bi);
        for (k, iid) in b.instrs.iter().enumerate() {
            index.insert(*iid, (bid, k));
        }
    }
    let params: HashSet<ParamId> = (0..f.params.len()).map(ParamId).collect();

    for (bi, b) in f.blocks.iter().enumerate() {
        let bid = BlockId(bi);
        for iid in &b.instrs {
            type_rules(module, f, bid, *iid, errors);
            let node = &f.nodes[iid.0];
            for (k, v) in node.ops.iter().enumerate() {
                if let Value::Param(p) = v {
                    if !params.contains(p) {
                        error(f, Some(bid), Some(*iid), "uses a parameter of another function", errors);
                    }
                }
                if let Value::Instr(d) = v {
                    let Some(&(def_block, def_pos)) = index.get(d) else {
                        error(f, Some(bid), Some(*iid), "uses an instruction that is not in the function", errors);
                        continue;
                    };
                    // For phi operand k, dominance is measured at the end of pred k.
                    let use_block = match &node.op {
                        Op::Phi { from } => from.get(k).copied().unwrap_or(bid),
                        _ => bid,
                    };
                    let same_block_use = def_block == use_block && !matches!(node.op, Op::Phi { .. });
                    let ok = if same_block_use {
                        let my_pos = index.get(iid).unwrap().1;
                        def_pos < my_pos
                    } else {
                        dom.get(&use_block).is_some_and(|s| s.contains(&def_block))
                    };
                    if !ok {
                        error(
                            f, Some(bid), Some(*iid),
                            &format!("uses {} where its definition does not dominate the use",
                                crate::printer::value_name(f, *d)),
                            errors,
                        );
                    }
                }
            }
        }
    }
}

fn type_rules(module: &Module, f: &Function, bid: BlockId, iid: InstrId, errors: &mut Vec<String>) {
    let node = &f.nodes[iid.0];
    let ty = node.ty;
    match &node.op {
        Op::Bin(_) => {
            if !is_int(ty) || node.ops[0].ty(f) != ty || node.ops[1].ty(f) != ty {
                error(f, Some(bid), Some(iid), "operands must both have the result's integer type", errors);
            }
        }
        Op::Cmp(_) => {
            let t = node.ops[0].ty(f);
            if node.ops[1].ty(f) != t || !(is_int(t) || t == MType::Ptr) {
                error(f, Some(bid), Some(iid), "operands must have the same integer or pointer type", errors);
            }
        }
        Op::Cast(k) => {
            let from = node.ops[0].ty(f);
            let to = ty;
            let ok = match k {
                CastKind::Zext | CastKind::Sext => (is_int(from) || from == MType::I1) && is_int(to) && from.bits() < to.bits(),
                CastKind::Trunc => is_int(from) && (is_int(to) || to == MType::I1) && from.bits() > to.bits(),
                CastKind::PtrToInt => from == MType::Ptr && to == MType::I32,
                CastKind::IntToPtr => from == MType::I32 && to == MType::Ptr,
            };
            if !ok {
                error(f, Some(bid), Some(iid), &format!("invalid {:?} from {} to {}", k, from, to), errors);
            }
        }
        Op::PtrAdd => {
            let a = node.ops[0].ty(f);
            let b = node.ops[1].ty(f);
            if a != MType::Ptr || !(b == MType::I32 || b == MType::I16) {
                error(f, Some(bid), Some(iid), "ptradd needs a pointer and an i32 or i16 offset", errors);
            }
        }
        Op::Load { .. } => {
            let a = node.ops[0].ty(f);
            if a != MType::Ptr || !(is_int(ty) || ty == MType::Ptr) {
                error(f, Some(bid), Some(iid), "load needs a pointer and an integer or pointer type", errors);
            }
        }
        Op::Store { .. } => {
            let a = node.ops[0].ty(f);
            let t = node.ops[1].ty(f);
            if a != MType::Ptr || !(is_int(t) || t == MType::Ptr) {
                error(f, Some(bid), Some(iid), "store needs a pointer and an integer or pointer value", errors);
            }
        }
        Op::Copy { size } => {
            let a = node.ops[0].ty(f);
            let b = node.ops[1].ty(f);
            if a != MType::Ptr || b != MType::Ptr || *size <= 0 {
                error(f, Some(bid), Some(iid), "copy needs two pointers and a size", errors);
            }
        }
        Op::Call { callee } => match module.function(callee) {
            None => error(f, Some(bid), Some(iid), "calls an unknown function", errors),
            Some(callee_fn) => {
                if callee_fn.result != ty || callee_fn.params.len() != node.ops.len() {
                    error(f, Some(bid), Some(iid), &format!("does not match {}'s signature", callee), errors);
                } else {
                    for (k, op) in node.ops.iter().enumerate() {
                        if op.ty(f) != callee_fn.params[k].ty {
                            error(f, Some(bid), Some(iid), &format!("argument {} has the wrong type", k + 1), errors);
                        }
                    }
                }
            }
        },
        Op::Phi { .. } => {
            for op in &node.ops {
                if op.ty(f) != ty {
                    error(f, Some(bid), Some(iid), &format!("phi operand has type {}", op.ty(f)), errors);
                }
            }
        }
        Op::Branch { .. } => {
            if node.ops[0].ty(f) != MType::I1 {
                error(f, Some(bid), Some(iid), "branch condition must be i1", errors);
            }
        }
        Op::Ret => {
            let t = if node.ops.is_empty() { MType::Void } else { node.ops[0].ty(f) };
            if t != f.result {
                error(f, Some(bid), Some(iid), &format!("returns {} from a function returning {}", t, f.result), errors);
            }
        }
        Op::Switch { .. } => {
            if !is_int(node.ops[0].ty(f)) {
                error(f, Some(bid), Some(iid), "switch on a non-integer", errors);
            }
        }
        Op::Unreachable | Op::Jump { .. } => {}
    }
}

fn is_int(t: MType) -> bool {
    matches!(t, MType::I8 | MType::I16 | MType::I32)
}

fn same_multiset(a: &[BlockId], b: &[BlockId]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut rest: Vec<BlockId> = b.to_vec();
    for x in a {
        match rest.iter().position(|y| y == x) {
            None => return false,
            Some(k) => { rest.swap_remove(k); }
        }
    }
    true
}

fn render_blocks(f: &Function, bs: &[BlockId]) -> String {
    let mut s = String::from("[");
    for (k, b) in bs.iter().enumerate() {
        if k != 0 { s.push_str(", "); }
        s.push_str(&f.blocks[b.0].name);
    }
    s.push(']');
    s
}

/// Dominator sets of the reachable blocks (simple iterative algorithm; functions are small).
pub fn dominators(f: &Function) -> HashMap<BlockId, HashSet<BlockId>> {
    let mut reachable: Vec<BlockId> = Vec::new();
    let mut seen: HashSet<BlockId> = HashSet::default();
    let mut work: Vec<BlockId> = vec![BlockId(0)];
    while let Some(b) = work.pop() {
        if seen.insert(b) {
            reachable.push(b);
            if let Some(t) = f.terminator(b) {
                for s in f.successors_of(t) {
                    work.push(s);
                }
            }
        }
    }
    let mut dom: HashMap<BlockId, HashSet<BlockId>> = HashMap::default();
    let all: HashSet<BlockId> = reachable.iter().copied().collect();
    for b in &reachable {
        dom.insert(*b, all.clone());
    }
    dom.insert(f.entry(), [f.entry()].into_iter().collect());
    let mut changed = true;
    while changed {
        changed = false;
        for &b in &reachable {
            if b == f.entry() { continue; }
            let mut d: Option<HashSet<BlockId>> = None;
            for p in &f.blocks[b.0].preds {
                if !dom.contains_key(p) { continue; }
                let dp = &dom[p];
                d = Some(match d.take() {
                    None => dp.clone(),
                    Some(cur) => cur.intersection(dp).copied().collect(),
                });
            }
            let mut d = d.unwrap_or_default();
            d.insert(b);
            if dom[&b] != d {
                dom.insert(b, d);
                changed = true;
            }
        }
    }
    dom
}
