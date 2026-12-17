//! Rust port of `dampf.backend.MirCodeGen.function(f, writer)` + its companion `instr(i, next)`
//! dispatcher + `phiCopies` + `layoutOrder` + `rotateLoops` + `sourceLine`.
//!
//! The driver takes a [`Selection`] that is set up (places seeded, `rom` and `second_bank` populated,
//! `abs_frame` and `interrupt` set) and writes LIR into `sel.out`. What comes after — the registers, the
//! places and the passes on the LIR — is [`crate::backend::mir_codegen`]'s.
//!
//! The dispatcher calls [`arith_selection`], [`memory_selection`], [`branch_selection`],
//! [`call_selection`] and [`crate::backend::switch_selection`].

use dampfr_frontend::collections::{HashMap, HashSet};
use std::sync::Mutex;

use dampfr_mir::loops as mir_loops;
use dampfr_mir::mir::{BlockId, Function, InstrId, MType, Module, Op, Value};
use dampfr_mir::printer::instr_text_bare;

use crate::backend::arith_selection;
use crate::backend::branch_selection;
use crate::backend::call_selection::{self, CalleeFrames};
use crate::backend::memory_selection;
use crate::backend::selection::{self as sel_mod, Selection};
use crate::backend::switch_selection::{self, Written};
use crate::lir::{LOperand, MarkCopy};

// ---------------------------------------------------------------- layout_order

/// Walk f's blocks in the order code generation will emit them. Without a profile the walker
/// prefers edges that keep a loop body together: when a block has two successors, the one that
/// is a loop latch's single predecessor (or has a single predecessor overall) runs next so the
/// fallthrough reaches it. Entry first; blocks the walker could not reach from the entry's
/// fallthrough chain follow in their original MIR order. Matches Java `MirCodeGen.layoutOrder(f)`.
pub fn layout_order(f: &Function) -> Vec<BlockId> {
    layout_order_with(f, None)
}

/// With a profile (`counts(block_name) → runs`), pick the successor that ran more often, then
/// shuffle blocks that never ran to the end so the hot code stays together. Matches Java
/// `MirCodeGen.layoutOrder(f, counts)`.
pub fn layout_order_with(f: &Function, counts: Option<&dyn Fn(&str) -> Option<i64>>) -> Vec<BlockId> {
    if f.blocks.is_empty() {
        return Vec::new();
    }
    let loops = mir_loops::find(f);
    let mut latches_of: HashMap<BlockId, HashSet<BlockId>> = HashMap::default();
    for lp in &loops {
        for &x in &lp.blocks {
            latches_of.entry(x).or_default().extend(lp.latches.iter().copied());
        }
    }

    let mut order: Vec<BlockId> = Vec::new();
    let mut placed: HashSet<BlockId> = HashSet::default();
    let mut scan: usize = 0;
    let mut b: Option<BlockId> = Some(f.entry());

    while order.len() < f.blocks.len() {
        let cur = match b {
            Some(bb) if !placed.contains(&bb) => bb,
            _ => {
                while scan < f.blocks.len() && placed.contains(&BlockId(scan)) {
                    scan += 1;
                }
                BlockId(scan)
            }
        };
        order.push(cur);
        placed.insert(cur);

        let mut next: Option<BlockId> = None;
        if let Some(tid) = f.terminator(cur) {
            let successors = f.successors_of(tid);
            // Preserve Java's LinkedHashSet-like ordering: walk successors in declared order
            // and keep each the first time it appears.
            let mut seen: HashSet<BlockId> = HashSet::default();
            for s in successors {
                if !seen.insert(s) || placed.contains(&s) {
                    continue;
                }
                let better = match next {
                    None => true,
                    Some(n) => {
                        if let Some(c) = counts {
                            count_of(c, f, s) > count_of(c, f, n)
                        } else {
                            let latches = latches_of.get(&cur);
                            let rs = rank(latches, f, s);
                            let rn = rank(latches, f, n);
                            rs > rn
                        }
                    }
                };
                if better {
                    next = Some(s);
                }
            }
        }
        b = next;
    }

    rotate_loops(f, &mut order);

    if let Some(c) = counts {
        // Move blocks that never ran to the end (keep entry up front).
        let mut cold: Vec<BlockId> = Vec::new();
        for &x in &order {
            if x != f.entry() && count_of(c, f, x) == 0 {
                cold.push(x);
            }
        }
        order.retain(|x| !cold.contains(x));
        order.extend(cold);
    }

    order
}

fn count_of(counts: &dyn Fn(&str) -> Option<i64>, f: &Function, b: BlockId) -> i64 {
    counts(&f.blocks[b.0].name).unwrap_or(0)
}

/// Rank of `b` as a layout successor: 2 if it is a latch of the current block's loop, 1 if it
/// has a single predecessor, else 0. Matches Java `MirCodeGen.layoutOrder` scoring.
fn rank(latches: Option<&HashSet<BlockId>>, f: &Function, b: BlockId) -> i32 {
    if let Some(ls) = latches {
        if ls.contains(&b) {
            return 2;
        }
    }
    if f.blocks[b.0].preds.len() == 1 { 1 } else { 0 }
}

/// A small loop head (only φs, pointer sums, a comparison and a branch) goes right after the
/// block that jumps back to it. Matches Java `MirCodeGen.rotateLoops`.
fn rotate_loops(f: &Function, order: &mut Vec<BlockId>) {
    let loops = mir_loops::find(f);
    let mut latches: HashMap<BlockId, Vec<BlockId>> = HashMap::default();
    for lp in &loops {
        latches.insert(lp.head, lp.latches.clone());
    }
    let snapshot: Vec<BlockId> = order.clone();
    for h in snapshot {
        if order.first() == Some(&h) {
            continue;
        }
        let Some(tid) = f.terminator(h) else { continue };
        if !matches!(&f.nodes[tid.0].op, Op::Branch { .. }) {
            continue;
        }
        if !only_test(f, h) {
            continue;
        }
        let back = latches.get(&h).cloned().unwrap_or_default();
        let latch = if back.len() == 1 {
            let lb = back[0];
            if let Some(ltid) = f.terminator(lb) {
                if matches!(&f.nodes[ltid.0].op, Op::Jump { .. }) {
                    Some(lb)
                } else { None }
            } else { None }
        } else { None };
        let Some(latch) = latch else { continue };

        let lat_idx = order.iter().position(|x| *x == latch).expect("latch in order");
        if lat_idx + 1 < order.len() && order[lat_idx + 1] == h {
            continue; // already placed right after
        }
        let h_idx = order.iter().position(|x| *x == h).expect("h in order");
        order.remove(h_idx);
        let lat_idx = order.iter().position(|x| *x == latch).expect("latch still in order");
        order.insert(lat_idx + 1, h);
    }
}

/// Whether a block holds only the head of a counted loop: φs, pointer sums, a comparison, and
/// its terminator. Matches Java `MirCodeGen.onlyTest`.
fn only_test(f: &Function, b: BlockId) -> bool {
    for &iid in &f.blocks[b.0].instrs {
        let node = &f.nodes[iid.0];
        let ok = match &node.op {
            Op::Phi { .. } | Op::Cmp(_) | Op::PtrAdd => true,
            op if op.is_terminator() => true,
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------- function driver

/// Drives MIR → LIR for a single function: writes the `.proc` header, every block in the
/// chosen layout order (with source-line markers, φ copies, selector calls per instruction,
/// `.endproc`), and returns the order the blocks were written in. The caller passes a
/// [`Selection`] that is ready for emission: its `function`, `ranges`, `layout`, `rom`,
/// `second_bank`, `place` and `incoming` maps, `abs_frame` and `interrupt` are all set.
///
/// This port leaves the dependent orchestration (register choice, place colouring, the LIR
/// pass pipeline) in Java: the writer `sel.out` holds the post-selection LIR exactly as
/// Java's `AsmWriter` would — before `PlaceColouring.assignPlaces` substitutes the frame
/// addresses. Later slices tie `generate()` together.
///
/// Matches Java `MirCodeGen.function(f, writer)`. Returns the block order in a form the
/// caller can hand to later passes (timing, PlaceColouring).
pub fn drive_function(
    sel: &mut Selection,
    module: &Module,
    callee_bases: &CalleeFrames,
    block_counts: Option<&dyn Fn(&str) -> Option<i64>>,
) -> Vec<BlockId> {
    // Reset the per-function tracker state (Java resets this at the top of function()).
    sel.last_transfer = false;
    sel.a_holds.clear();
    sel.y_holds = None;
    sel.x_holds = None;
    sel.ptr_p_val = None;
    sel.ptr_q_val = None;
    sel.m8 = false;

    // Function header + .proc. Java emits the leading blank, segment and `.proc`; our
    // AsmWriter has a dedicated open_proc for the directive.
    let pos_text = match &sel.function.pos {
        Some(p) => format!("({})", p),
        None => String::new(),
    };
    let name = sel.function.name.clone();
    sel.out.blank();
    sel.out.raw(&format!("; ---- {}    {}", name, pos_text));
    sel.out.raw(&format!("        .segment \"{}\"", code_segment(&name)));
    sel.out.open_proc(&name);

    // SelectionPlan: find forwards, masks, Y indexes, X counters — in Java's order.
    crate::backend::selection_plan::find_masks(sel);
    // Seed fused/folded from the frame layout before the plan may read them.
    sel.fused.clear();
    sel.folded.clear();
    for i in sel.layout.fused.iter().copied().collect::<Vec<_>>() { sel.fused.insert(i); }
    for i in sel.layout.folded.iter().copied().collect::<Vec<_>>() { sel.folded.insert(i); }
    crate::backend::selection_plan::find_x_counters(sel);
    crate::backend::selection_plan::find_y_indexes(sel);
    crate::backend::selection_plan::find_forwards(sel);
    // Java: sel.forward.removeAll(sel.xSteps.keySet()); sel.forward.removeAll(sel.xBounds);
    let x_step_ids: Vec<InstrId> = sel.x_steps.keys().copied().collect();
    for i in x_step_ids {
        sel.forward.remove(&i);
    }
    let bounds: Vec<sel_mod::ValueKey> = sel.x_bounds.iter().copied().collect();
    for k in bounds {
        if let sel_mod::ValueKey::Instr(i) = k {
            sel.forward.remove(&i);
        }
    }

    // Decide block order.
    let order = layout_order_with(&sel.function, block_counts);

    // Track source line across blocks — Java carries `lastPos` outside the block loop.
    let mut last_file: Option<String> = None;
    let mut last_line: u32 = 0;
    let mut tables: Vec<Written> = Vec::new();

    for k in 0..order.len() {
        let b = order[k];
        let next = if k + 1 < order.len() { Some(order[k + 1]) } else { None };

        // Label the block and clear register tracker (any path may enter).
        let block_name = sel.function.blocks[b.0].name.clone();
        sel.place(&block_name);

        sel.x_taken = sel.x_blocks.get(&b).copied();

        let instr_ids: Vec<InstrId> = sel.function.blocks[b.0].instrs.clone();
        for iid in instr_ids {
            let node = sel.function.nodes[iid.0].clone();

            // Phi: emit the note, then copy incoming → place (unless X-resident).
            if let Op::Phi { .. } = &node.op {
                let note = instr_text_bare(&sel.function, iid);
                sel.out.note(&note);
                if sel.x_resident.contains_key(&iid) {
                    continue;
                }
                let words = sel_mod::words(node.ty);
                for w in 0..words as i32 {
                    let to = sel.place_of(&Value::Instr(iid), w);
                    let from = sel.incoming_of(iid, w);
                    sel.copy(to, from);
                }
                continue;
            }

            // Source-line header on a new file:line, before non-φ instructions.
            let pos = &node.pos;
            let file = pos.file.as_str();
            let line = pos.line;
            if last_file.as_deref() != Some(file) || last_line != line {
                source_line(sel, file, line);
                last_file = Some(file.to_string());
                last_line = line;
            }

            // Note for the MIR instruction, like Java's sel.out.note(Printer.instr(i)).
            let note = instr_text_bare(&sel.function, iid);
            sel.out.note(&note);

            // Fused (comparison compared at the branch) and folded (handled by load/store):
            // nothing to emit.
            if sel.fused.contains(&iid) || sel.folded.contains(&iid) {
                continue;
            }
            if sel.layout.step_stores.contains(&iid) {
                continue; // the step's INC or DEC wrote the variable
            }

            // Switch: planned here. A jump-table plan emits the dispatch + records the
            // table to write after the function's code; a `None` plan falls through to
            // `instr()` which emits the chain form (long cmp/bne/jmp).
            if matches!(&node.op, Op::Switch { .. }) {
                if let Some(t) = switch_selection::plan(sel, iid, b) {
                    let x_init = switch_selection::x_inits(sel, b, iid);
                    // φ copies, but X for a successor's loop counter on the way there: the
                    // stub behind the jump does the ldx, so `load_x = false` here.
                    phi_copies(sel, b, iid, false);
                    let written = switch_selection::table(sel, iid, b, &t, &x_init);
                    tables.push(written);
                    continue;
                }
                // fall through to `instr()` which dispatches to `switch_selection::chain`.
            }

            // Terminator: before emitting the branch/jump/return/… copy incoming φ values.
            if node.op.is_terminator() {
                phi_copies(sel, b, iid, true);
            }

            // Per-op dispatch.
            instr(sel, iid, next, module, callee_bases);
        }
    }

    sel.flush_held();

    // The jump tables of this function's switches, in its segment: `JMP (abs,X)` reads them
    // from the bank of the code (C lines: the switch's). Java: the loop after `flushHeld()`.
    for t in &tables {
        source_line(sel, t.pos.file.as_str(), t.pos.line);
        last_file = Some(t.pos.file.as_str().to_string());
        last_line = t.pos.line;
        sel.out.label(&t.label);
        let mut k = 0usize;
        while k < t.entries.len() {
            let end = (k + 4).min(t.entries.len());
            let words: Vec<String> = t.entries[k..end]
                .iter()
                .map(|e| format!(".loword({e})"))
                .collect();
            sel.out.raw(&format!("        .word   {}", words.join(", ")));
            k = end;
        }
    }
    let _ = (last_file, last_line); // silence unused in the empty-tables case

    sel.out.close_proc();
    order
}

/// A C source line header: a blank line, then the `"; file:line   text"` and `.dbg line`
/// directives. Java: `MirCodeGen.sourceLine`.
fn source_line(sel: &mut Selection, file: &str, line: u32) {
    sel.out.blank();
    let text = sel.sources.text(file, line);
    let header = format!("; {}:{}   {}", basename(file), line, text);
    sel.out.source_header(&header);
    sel.out.dbg_line(file, line);
}

fn basename(path: &str) -> &str {
    std::path::Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path)
}

/// The text of the C lines, for the comments: each file is read once for a module.
#[derive(Default)]
pub struct SourceLines(Mutex<HashMap<String, Vec<String>>>);

impl SourceLines {
    fn text(&self, file: &str, line: u32) -> String {
        let mut files = self.0.lock().expect("no thread panicked while it read a file");
        if !files.contains_key(file) {
            files.insert(file.to_string(), Self::read(file));
        }
        // line 0: no line
        (line as usize).checked_sub(1).and_then(|l| files[file].get(l)).cloned().unwrap_or_default()
    }

    /// The lines of a header of the kit or of a file; none if it cannot be read.
    fn read(file: &str) -> Vec<String> {
        if let Some(text) = dampfr_frontend::pp::own_header(file) {
            return text.lines().map(|l| l.trim().to_string()).collect();
        }
        let bytes = std::fs::read(file).unwrap_or_default();
        bytes.split(|&b| b == b'\n').filter_map(|l| std::str::from_utf8(l).ok()).map(|l| l.trim().to_string()).collect()
    }
}

/// Per-instruction dispatcher. Delegates to the per-kind selector modules; mirrors Java's
/// `MirCodeGen.instr(Instr i, Block next)` switch.
pub(crate) fn instr(
    sel: &mut Selection,
    iid: InstrId,
    next: Option<BlockId>,
    module: &Module,
    callee_bases: &CalleeFrames,
) {
    let node = sel.function.nodes[iid.0].clone();
    match &node.op {
        Op::Bin(_) => {
            if sel.x_steps.contains_key(&iid) {
                let c = *sel.x_steps.get(&iid).unwrap();
                if (-3..=3).contains(&c) {
                    for _ in 0..c.abs() {
                        sel.x_op(if c > 0 { "inx" } else { "dex" }, None);
                    }
                } else {
                    sel.x_op("txa", None);
                    sel.x_op("clc", None);
                    sel.x_op("adc", Some(LOperand::Imm(sel_mod::imm(c))));
                    sel.x_op("tax", None);
                }
            } else if sel.layout.steps.contains_key(&iid) {
                arith_selection::memory_step(sel, iid);
            } else {
                arith_selection::bin(sel, iid);
            }
        }
        Op::Cmp(_) => branch_selection::cmp(sel, iid),
        Op::Cast(_) => arith_selection::cast(sel, iid),
        Op::PtrAdd => ptr_add(sel, iid),
        Op::Load { .. } => memory_selection::load(sel, iid),
        Op::Store { .. } => memory_selection::store(sel, iid),
        Op::Copy { .. } => memory_selection::copy(sel, iid),
        Op::Call { .. } => call_selection::call(sel, module, iid, callee_bases),
        Op::Phi { .. } => panic!("Phi after the start of a block"),
        Op::Jump { target } => {
            if Some(*target) != next {
                branch_selection::jump_to(sel, *target);
            }
        }
        Op::Branch { if_true, if_false, .. } => {
            // Fused Cmp → compare-and-branch; else load + bne.
            let cond = &node.ops[0];
            let fused = match cond {
                Value::Instr(cid) if sel.fused.contains(cid) => Some(*cid),
                _ => None,
            };
            let next_b = next.unwrap_or(sel.function.entry());
            if let Some(cid) = fused {
                branch_selection::compare_and_branch(sel, cid, *if_true, *if_false, next_b);
            } else {
                let op0 = sel.operand_of(cond, 0);
                sel.load_always(&op0);
                branch_selection::jump_on(sel, "bne", None, false, *if_true, *if_false, next_b);
            }
        }
        Op::Switch { .. } => switch_selection::chain(sel, iid, next),
        Op::Unreachable => {
            // C23 unreachable(): no code.
        }
        Op::Ret => {
            // Non-void: load the return value into A (and X for i32/ptr), then RTL.
            if !node.ops.is_empty() {
                let v = node.ops[0].clone();
                let vt = v.ty(&sel.function);
                if sel_mod::words(vt) == 2 {
                    let hi = sel.operand_of(&v, 1);
                    sel.ins("lda", Some(hi));
                    sel.ins("tax", None);
                }
                let lo = sel.operand_of(&v, 0);
                sel.ins("lda", Some(lo));
            }
            sel.ins("rtl", None);
        }
    }
}

/// `Op::PtrAdd` — Java has this inlined in `instr()`. Pointer + offset: carry-add low word
/// (and i32 high word too), bank byte carried from the base or kept from p's place when it
/// shares one with its base.
fn ptr_add(sel: &mut Selection, iid: InstrId) {
    let node = sel.function.nodes[iid.0].clone();
    let base = node.ops[0].clone();
    let offset = node.ops[1].clone();
    let off_ty = offset.ty(&sel.function);

    sel.ins("clc", None);
    let off_lo = sel.operand_of(&offset, 0);
    if off_ty == MType::I16 && sel.a_holds.contains(&off_lo) {
        let base_lo = sel.operand_of(&base, 0);
        sel.ins("adc", Some(base_lo));
    } else {
        let base_lo = sel.operand_of(&base, 0);
        sel.ins("lda", Some(base_lo));
        sel.ins("adc", Some(off_lo));
    }
    sel.result(iid, 0);

    if off_ty == MType::I32 {
        let base_hi = sel.operand_of(&base, 1);
        let off_hi = sel.operand_of(&offset, 1);
        sel.ins("lda", Some(base_hi));
        sel.ins("adc", Some(off_hi));
        sel.result(iid, 1);
    } else {
        let base_hi = sel.operand_of(&base, 1);
        let dest_hi = sel.dest_of(iid, 1);
        // (the same bytes, whoever owns them: `sel_mod::same` would never hold for two values)
        if base_hi == LOperand::Mem(dest_hi.clone()) {
            // the bank word is in the sum's place already: it shares it with its base
            if let (LOperand::Mem(from), Some(to)) = (&base_hi, &dest_hi.owner) {
                if let Some(from) = &from.owner {
                    sel.out.mark(vec![MarkCopy { to: *to, from: *from, bytes: 2 }]);
                }
            }
        } else {
            sel.ins("lda", Some(base_hi));
            sel.result(iid, 1);
        }
    }
}

/// Before `terminator` in block `b`: every φ of every successor gets this block's operand.
/// `load_x` means also load X for an X-resident φ at a new loop entry. Matches Java
/// `MirCodeGen.phiCopies`.
fn phi_copies(sel: &mut Selection, b: BlockId, terminator: InstrId, load_x: bool) {
    let successors = sel.function.successors_of(terminator);
    // Java uses a LinkedHashSet to dedupe successors while preserving insertion order.
    let mut seen: HashSet<BlockId> = HashSet::default();
    let mut unique: Vec<BlockId> = Vec::new();
    for s in successors {
        if seen.insert(s) {
            unique.push(s);
        }
    }

    let mut x_init: Option<Value> = None;

    for s in unique {
        let instr_ids: Vec<InstrId> = sel.function.blocks[s.0].instrs.clone();
        for iid in instr_ids {
            let node = sel.function.nodes[iid.0].clone();
            let Op::Phi { from } = &node.op else { break };
            let idx = from.iter().position(|bb| *bb == b);
            let Some(idx) = idx else { continue };
            let v = node.ops[idx].clone();

            if sel.x_resident.contains_key(&iid) {
                // Entering a loop that keeps its counter in X: X gets the start value after
                // the other copies. On the back edge the step has updated X already.
                let resident = sel.x_resident.get(&iid).copied();
                let v_is_resident = match (resident, &v) {
                    (Some(rid), Value::Instr(vid)) => rid == *vid,
                    _ => false,
                };
                if !v_is_resident {
                    x_init = Some(v.clone());
                }
                continue;
            }

            let words = sel_mod::words(node.ty);
            for w in 0..words as i32 {
                let to = sel.incoming_of(iid, w);
                let v_op = sel.operand_of(&v, w);
                // stz if the incoming value is zero and A doesn't already hold it.
                if v_op == LOperand::Imm(sel_mod::imm(0)) && !sel.a_holds.contains(&LOperand::Imm(sel_mod::imm(0))) {
                    sel.ins("stz", Some(LOperand::Mem(to)));
                    continue;
                }
                // copy-from-frame fast path: if the source is a frame place and A doesn't
                // already hold it, use Selection::copy so it can later become an LCopy node.
                if let LOperand::Mem(from_mem) = &v_op {
                    if from_mem.owner.is_some() && from_mem.frame() && !sel.a_holds.contains(&v_op) {
                        sel.copy(to, from_mem.clone());
                        continue;
                    }
                }
                sel.ins("lda", Some(v_op));
                sel.ins("sta", Some(LOperand::Mem(to)));
            }
        }
    }

    if let Some(v) = x_init {
        if load_x {
            let op0 = sel.operand_of(&v, 0);
            sel.ins("ldx", Some(op0));
        }
    }
}

/// `NaiveCodeGen.codeSegment(label)` — `"C" + label`.
fn code_segment(label: &str) -> String {
    format!("C{label}")
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests;
