//! Remove loads of a value a register already holds — Rust port of `dampf.lir.RedundantLoads`.
//!
//! Relies on [`reg_contents`] for the dataflow. A load also sets N and Z; where a later
//! instruction reads them (a branch), an `LDA` becomes `CMP #0`, which sets them the same for the
//! value already in A, unless the carry it changes is also read. `LDX` and `LDY` go only where
//! their flags are not read.

use dampfr_frontend::collections::HashSet;
use std::collections::VecDeque;

use crate::lir::liveness;
use crate::lir::reg_contents::{self, State};
use crate::lir::{LBlock, LFunction, LInstr, LItem, LOperand};

/// Flag bits used by [`reads`] / [`writes`].
pub const N: u32 = 1;
pub const Z: u32 = 2;
pub const C: u32 = 4;
pub const V: u32 = 8;
const ALL: u32 = N | Z | C | V;

/// Whether the function's `RTL` reads A (true where unknown). Matches Java's `resultInA`.
pub struct RedundantLoads {
    pub result_in_a: bool,
}

impl Default for RedundantLoads {
    fn default() -> Self { Self { result_in_a: true } }
}

impl RedundantLoads {
    pub fn new(result_in_a: bool) -> Self { Self { result_in_a } }

    /// Remove (or turn into CMP #0) the redundant loads. Returns how many changed.
    pub fn run(&self, f: &mut LFunction) -> usize {
        let mut hoisted = 0;
        for _ in 0..64 {
            if self.hoist_over_test(f) == 0 { break; }
            hoisted += 1;
        }
        hoisted += self.hoist(f);
        hoisted + self.remove(f)
    }

    // ---------------------------------------------------------- remove (the main pass)
    //
    // For each reachable block, walks its instructions in order, keeping the running [`State`]
    // from [`reg_contents::after`]. A load whose operand the register already holds, and whose
    // flags are not live after it, is dropped; same but with C live gets rewritten to `CMP #$0000`.
    // A load of what another register holds becomes a transfer. `LDA x / COMMUTATIVE y` with A
    // holding y collapses to `COMMUTATIVE x`.
    fn remove(&self, f: &mut LFunction) -> usize {
        let entries = reg_contents::entries(f);
        let flags_out = self.flags_live_out(f);
        let mut changed = 0;
        for bi in 0..f.blocks.len() {
            if !entries.contains_key(&bi) { continue; }
            let mut s = entries[&bi].clone();
            // live-after for each instruction (walk backwards)
            let mut live_after: Vec<u32> = Vec::new();
            let mut live = flags_out[bi];
            let items = f.blocks[bi].items.clone();
            // index aligned with items but only populated at Instr positions
            live_after.resize(items.len(), 0);
            for k in (0..items.len()).rev() {
                if let LItem::Instr(in_) = &items[k] {
                    live_after[k] = live;
                    live = (live & !writes(in_)) | reads(in_, self.result_in_a);
                }
            }
            let mut out = items.clone();
            let mut k = 0usize;
            while k < out.len() {
                let (mn, op, m16, _x16, comment) = match &out[k] {
                    LItem::Instr(in_) => (
                        in_.mnemonic, in_.op(), in_.m16, in_.x16, in_.comment.clone()
                    ),
                    _ => { k += 1; continue; }
                };
                let flags = live_after[k];
                let held = op.as_ref().map(|o| match mn.as_str() {
                    "lda" => m16 && s.a.contains(o),
                    "ldx" => s.x.contains(o),
                    "ldy" => s.y.contains(o),
                    _ => false,
                }).unwrap_or(false);
                if held && (flags & (N | Z)) == 0 {
                    out.remove(k);
                    live_after.remove(k);
                    changed += 1;
                    continue;
                }
                if held && mn == "lda" && (flags & C) == 0 {
                    let cmp = LInstr::new_full("cmp", Some("#$0000".into()), comment.clone(), true, match &out[k] { LItem::Instr(in_) => in_.x16, _ => true }, false);
                    out[k] = LItem::Instr(cmp.clone());
                    changed += 1;
                    reg_contents::step(&cmp, &mut s);
                    k += 1;
                    continue;
                }
                // Transfer: load of what another register holds
                let maybe_transfer = if held { None } else {
                    if let LItem::Instr(in_) = &out[k] { transfer(in_, &s) } else { None }
                };
                if let Some(t) = maybe_transfer {
                    out[k] = LItem::Instr(t.clone());
                    changed += 1;
                    reg_contents::step(&t, &mut s);
                    k += 1;
                    continue;
                }
                // Commutative fuse: LDA x ; COMMUTATIVE y (where A holds y) → COMMUTATIVE x
                if let Some(op) = op.as_ref() {
                    if mn == "lda" && m16 {
                        if let Some(n_idx) = next_instr(&out, k) {
                            let next_clone = match &out[n_idx] {
                                LItem::Instr(in_) => in_.clone(),
                                _ => unreachable!(),
                            };
                            if next_clone.m16 {
                                if let Some(next_op) = next_clone.op() {
                                    if COMMUTATIVE.contains(&next_clone.mnemonic.as_str())
                                        && s.a.contains(next_op)
                                        && next_op != *op
                                    {
                                        let fused = next_clone.with_operand(op.text());
                                        out[n_idx] = LItem::Instr(fused);
                                        // live_after[n_idx] stays the same (same flags after)
                                        out.remove(k);
                                        live_after.remove(k);
                                        changed += 1;
                                        continue;
                                    }
                                }
                            }
                        }
                    }
                }
                if let LItem::Instr(in_) = &out[k] {
                    reg_contents::step(in_, &mut s);
                }
                k += 1;
            }
            if out != items {
                f.blocks[bi].items = out;
            }
        }
        if changed > 0 {
            let flat = f.items();
            f.rebuild(flat);
        }
        changed
    }

    // ---------------------------------------------------------- hoist

    /// A load that starts a block (flags not read) and is redundant on some ways in, not on
    /// others that only jump there: it moves to the end of those, so it is redundant on all
    /// (a loop head whose counter the back edge already holds in A).
    fn hoist(&self, f: &mut LFunction) -> usize {
        let entries = reg_contents::entries(f);
        let flags_out = self.flags_live_out(f);
        let succ_all = f.successors();
        let preds = LFunction::predecessors(&succ_all);

        let mut changed = 0usize;
        for bi in 0..f.blocks.len() {
            let in_preds = preds[bi].clone();
            let instrs = f.blocks[bi].instrs().into_iter().cloned().collect::<Vec<_>>();
            if in_preds.len() < 2 || instrs.is_empty() || in_preds.contains(&bi) || bi == 0 { continue; }
            let load = &instrs[0];
            let Some(op) = load.op() else { continue };
            let ok_shape = (load.mnemonic == "lda" && load.m16) || load.mnemonic == "ldx" || load.mnemonic == "ldy";
            if !ok_shape { continue; }
            let mut live = flags_out[bi];
            for k in (1..instrs.len()).rev() {
                live = (live & !writes(&instrs[k])) | reads(&instrs[k], self.result_in_a);
            }
            if (live & (N | Z)) != 0 { continue; }

            let mut missing = Vec::new();
            let mut some_hold = false;
            let mut ok = true;
            for &p in &in_preds {
                let Some(st0) = entries.get(&p).cloned() else { ok = false; break };
                let mut st = st0;
                for i in f.blocks[p].instrs() {
                    reg_contents::step(i, &mut st);
                }
                let held = match load.mnemonic.as_str() {
                    "lda" => st.a.contains(op),
                    "ldx" => st.x.contains(op),
                    _ => st.y.contains(op),
                };
                if held { some_hold = true; continue; }
                let last = f.blocks[p].last().cloned();
                let jumps = last.as_ref().map(|l| matches!(l.mnemonic.as_str(), "jmp" | "bra" | "brl")).unwrap_or(false);
                if succ_all[p].len() != 1
                    || long_branch(f, p, &preds)
                    || last.as_ref().map(|l| !jumps && !l.falls_through()).unwrap_or(false)
                    || last.as_ref().map(|l| l.m16 != load.m16 || l.x16 != load.x16).unwrap_or(false)
                {
                    ok = false; break;
                }
                missing.push(p);
            }
            if !ok || !some_hold || missing.is_empty() { continue; }
            for p in missing {
                let last = f.blocks[p].last().cloned();
                let jumps = last.as_ref().map(|l| !l.falls_through()).unwrap_or(false);
                let items = &mut f.blocks[p].items;
                let at = if jumps {
                    items.iter().rposition(|i| matches!(i, LItem::Instr(_))).unwrap_or(items.len())
                } else {
                    items.len()
                };
                let new = LInstr::new_full(load.mnemonic, Some(op.text().into()), None, load.m16, load.x16, false).with_owner(load.owner);
                items.insert(at, LItem::Instr(new));
                changed += 1;
            }
        }
        if changed > 0 {
            let flat = f.items();
            f.rebuild(flat);
        }
        changed
    }

    // ---------------------------------------------------------- hoistOverTest

    /// A load of A that starts a loop's body, whose only way in is the loop's test. Moves at most
    /// one load; returns 1 if it moved one.
    pub fn hoist_over_test(&self, f: &mut LFunction) -> usize {
        let entries = reg_contents::entries(f);
        let flags_out = self.flags_live_out(f);
        let a_live = self.a_live_out(f);
        let succ_all = f.successors();
        let preds = LFunction::predecessors(&succ_all);

        for bi in 0..f.blocks.len() {
            let in_preds = preds[bi].clone();
            let instrs = f.blocks[bi].instrs().into_iter().cloned().collect::<Vec<_>>();
            if in_preds.len() != 1 || instrs.is_empty() || bi == 0 { continue; }
            let mut h = in_preds[0];
            let mut via = bi;
            let h_instrs = f.blocks[h].instrs().into_iter().cloned().collect::<Vec<_>>();
            if succ_all[h].len() == 1 && h_instrs.len() == 1 && !h_instrs[0].falls_through()
                && preds[h].len() == 1
            {
                via = h;
                h = preds[h][0];
            }
            let load = &instrs[0];
            let Some(op) = load.op() else { continue };

            let h_succ = succ_all.get(h).cloned().unwrap_or_default();
            if h == bi || h_succ.len() != 2 || !h_succ.contains(&via)
                || load.mnemonic != "lda" || !load.m16 {
                continue;
            }
            let good_op = match &op {
                LOperand::Imm(_) => true,
                LOperand::Mem(m) => m.index == crate::lir::Index::None && !m.indirect,
                _ => false,
            };
            if !good_op { continue; }
            let exit = if h_succ[0] == via { h_succ[1] } else { h_succ[0] };
            if exit == bi || self.a_live_at_start(&f.blocks[exit], &a_live, exit)
                || !leaves_a(&f.blocks[h]) || !reaches_block(&succ_all, bi, h) {
                continue;
            }
            // flags live after each instruction of b (leading load)
            let mut live = flags_out[bi];
            for k in (1..instrs.len()).rev() {
                live = (live & !writes(&instrs[k])) | reads(&instrs[k], self.result_in_a);
            }
            // flags live at test start
            let h_instrs2 = f.blocks[h].instrs().into_iter().cloned().collect::<Vec<_>>();
            let mut at_test = flags_out[h];
            for k in (0..h_instrs2.len()).rev() {
                at_test = (at_test & !writes(&h_instrs2[k])) | reads(&h_instrs2[k], self.result_in_a);
            }
            if (live & (N | Z)) != 0 || (at_test & (N | Z)) != 0 { continue; }

            let mut missing = Vec::new();
            let mut some_hold = false;
            let mut ok = true;
            for &p in &preds[h] {
                let Some(st0) = entries.get(&p).cloned() else { ok = false; break };
                let mut st = st0.clone();
                for i in f.blocks[p].instrs() {
                    reg_contents::step(i, &mut st);
                }
                let loaded_in = LInstr::new_full("lda", Some(op.text().into()), None, true, load.x16, false);
                let mut loaded = reg_contents::after(&loaded_in, &st);
                for i in f.blocks[h].instrs() {
                    reg_contents::step(i, &mut st);
                    reg_contents::step(i, &mut loaded);
                }
                if st.a.contains(op) { some_hold = true; continue; }
                if !loaded.a.contains(op) { ok = false; break; }
                let last = f.blocks[p].last().cloned();
                let jumps = last.as_ref().map(|l| matches!(l.mnemonic.as_str(), "jmp" | "bra" | "brl")).unwrap_or(false);
                if succ_all[p].len() != 1
                    || long_branch(f, p, &preds)
                    || last.as_ref().map(|l| !jumps && !l.falls_through()).unwrap_or(false)
                    || last.as_ref().map(|l| l.m16 != load.m16 || l.x16 != load.x16).unwrap_or(false)
                {
                    ok = false; break;
                }
                if reaches_block(&succ_all, h, p) {
                    ok = false; break;    // p is on the loop
                }
                missing.push(p);
            }
            if !ok || !some_hold || missing.is_empty() { continue; }
            for p in missing {
                let last = f.blocks[p].last().cloned();
                let jumps = last.as_ref().map(|l| !l.falls_through()).unwrap_or(false);
                let items = &mut f.blocks[p].items;
                let at = if jumps {
                    items.iter().rposition(|i| matches!(i, LItem::Instr(_))).unwrap_or(items.len())
                } else {
                    items.len()
                };
                let new = LInstr::new_full("lda", Some(op.text().into()), None, true, load.x16, false).with_owner(load.owner);
                items.insert(at, LItem::Instr(new));
            }
            // remove load from b: find it by identity (first instruction)
            let items_b = &mut f.blocks[bi].items;
            if let Some(pos) = items_b.iter().position(|i| matches!(i, LItem::Instr(in_) if in_ == load)) {
                items_b.remove(pos);
            }
            let flat = f.items();
            f.rebuild(flat);
            return 1;
        }
        0
    }

    // ---------------------------------------------------------- flag live-out and A live-out

    /// Flag bits live out at the end of each block.
    pub fn flags_live_out(&self, f: &LFunction) -> Vec<u32> {
        liveness::of(f, &f.successors(), |i| (writes(i), reads(i, self.result_in_a))).at_end
    }

    /// Whether A is read at the end of each block before it is written.
    pub fn a_live_out(&self, f: &LFunction) -> Vec<bool> {
        let live = liveness::of(f, &f.successors(), |i| (writes_a(i).into(), self.reads_a(i).into()));
        live.at_end.into_iter().map(|a| a != 0).collect()
    }

    fn a_live_at_start(&self, b: &LBlock, a_live_out: &[bool], bi: usize) -> bool {
        let mut live = a_live_out[bi];
        for i in b.instrs().into_iter().rev() {
            if writes_a(i) { live = false; }
            if self.reads_a(i) { live = true; }
        }
        live
    }

    fn reads_a(&self, i: &LInstr) -> bool {
        let m = i.mnemonic.as_str();
        if m == "rtl" || m == "rts" { return self.result_in_a; }
        if m == "jsl" || m == "jsr" {
            return match i.op() {
                Some(LOperand::Label(l)) => l.name.starts_with("dampf_"),
                _ => true,
            };
        }
        if m == "lda" { return !i.m16; }
        if matches!(m, "inc" | "dec" | "asl" | "lsr" | "rol" | "ror") {
            return matches!(i.op(), None | Some(LOperand::Acc(_)));
        }
        !NO_A.contains(&m)
    }
}

/// Transfer instruction a load of what another register holds becomes; `None` otherwise.
fn transfer(in_: &LInstr, s: &State) -> Option<LInstr> {
    let op = in_.op()?;
    if !in_.m16 || !in_.x16 { return None; }
    let t = match in_.mnemonic.as_str() {
        "lda" => if s.x.contains(op) { Some("txa") } else if s.y.contains(op) { Some("tya") } else { None },
        "ldx" => if s.a.contains(op) { Some("tax") } else if s.y.contains(op) { Some("tyx") } else { None },
        "ldy" => if s.a.contains(op) { Some("tay") } else if s.x.contains(op) { Some("txy") } else { None },
        _ => None,
    }?;
    Some(LInstr::new_full(t, None, in_.comment.clone(), true, true, false))
}

/// A block that only jumps and that a conditional branch falls through into — the long form of
/// that branch, which [`branch_relax`] folds back unless something is put in between.
fn long_branch(f: &LFunction, bi: usize, preds: &[Vec<usize>]) -> bool {
    let b = &f.blocks[bi];
    if b.instrs().len() != 1 || b.last().map(|l| l.falls_through()).unwrap_or(true) { return false; }
    for &q in &preds[bi] {
        if let Some(last) = f.blocks[q].last() {
            if last.is_conditional_branch() { return true; }
        }
    }
    false
}

/// Whether a path of one edge or more leads from `a` to `b`.
fn reaches_block(succ: &[Vec<usize>], a: usize, b: usize) -> bool {
    let mut seen: HashSet<usize> = HashSet::default();
    let mut work: VecDeque<usize> = succ.get(a).cloned().unwrap_or_default().into();
    while let Some(x) = work.pop_front() {
        if x == b { return true; }
        if seen.insert(x) {
            for &y in &succ[x] { work.push_back(y); }
        }
    }
    false
}

/// Whether the test block's code leaves A alone — reads nor writes it.
fn leaves_a(h: &LBlock) -> bool {
    for i in h.instrs() {
        match i.mnemonic.as_str() {
            "cpx" | "cpy" | "ldx" | "ldy" | "inx" | "iny" | "dex" | "dey" | "stx" | "sty"
            | "bcc" | "bcs" | "beq" | "bne" | "bmi" | "bpl" | "bvc" | "bvs" | "bra" | "brl" | "jmp" | "clc" | "sec" => {}
            _ => return false,
        }
    }
    true
}

/// Next instruction after `k` in the items (comments skipped), or `None`.
fn next_instr(items: &[LItem], k: usize) -> Option<usize> {
    for j in (k + 1)..items.len() {
        if matches!(items[j], LItem::Instr(_)) { return Some(j); }
        if matches!(items[j], LItem::Label(_)) { return None; }
    }
    None
}

const COMMUTATIVE: &[&str] = &["adc", "and", "ora", "eor"];

/// Instructions that read no byte of A.
const NO_A: &[&str] = &[
    "ldx", "ldy", "stx", "sty", "stz", "inx", "iny", "dex", "dey", "cpx", "cpy",
    "txy", "tyx", "tsx", "txs", "clc", "sec", "cli", "sei", "clv", "rep", "sep",
    "bra", "brl", "jmp", "jml", "beq", "bne", "bcc", "bcs", "bmi", "bpl", "bvc", "bvs",
    "nop", "phx", "phy", "plx", "ply", "txa", "tya", "pla", "tdc", "tsc",
];

/// Whether an instruction writes A (as a known fact; conservatively `false` for many ops).
fn writes_a(i: &LInstr) -> bool {
    match i.mnemonic.as_str() {
        "lda" | "txa" | "tya" | "pla" | "tdc" | "tsc" => i.m16,
        _ => false,
    }
}

/// The flags an instruction reads (bit mask).
pub fn reads(i: &LInstr, _result_in_a: bool) -> u32 {
    match i.mnemonic.as_str() {
        "beq" | "bne" => Z,
        "bmi" | "bpl" => N,
        "bcc" | "bcs" | "adc" | "sbc" | "rol" | "ror" => C,
        "bvc" | "bvs" => V,
        "php" => ALL,
        // instructions that neither read nor write flags intentionally, or that only write them
        "lda" | "ldx" | "ldy" | "sta" | "stx" | "sty" | "stz" | "and" | "ora" | "eor"
        | "cmp" | "cpx" | "cpy" | "bit"
        | "inc" | "dec" | "inx" | "iny" | "dex" | "dey" | "asl" | "lsr"
        | "tax" | "tay" | "txa" | "tya" | "txy" | "tyx" | "tsx" | "txs"
        | "tcd" | "tdc" | "xba" | "pha" | "phx" | "phy" | "pla" | "plx" | "ply"
        | "clc" | "sec" | "clv" | "rep" | "sep"
        | "jmp" | "jml" | "bra" | "brl" | "jsl" | "jsr" | "rtl" | "rts"
        | "trb" | "tsb" | "nop" => 0,
        _ => ALL,
    }
}

/// The flags an instruction sets for sure.
pub fn writes(i: &LInstr) -> u32 {
    match i.mnemonic.as_str() {
        "lda" | "ldx" | "ldy" | "and" | "ora" | "eor" | "inc" | "dec" | "inx" | "iny" | "dex" | "dey"
        | "tax" | "tay" | "txa" | "tya" | "txy" | "tyx" | "tsx" | "tcd" | "tdc" | "xba" | "pla" | "plx" | "ply" => N | Z,
        "cmp" | "cpx" | "cpy" | "asl" | "lsr" | "rol" | "ror" => N | Z | C,
        "adc" | "sbc" => ALL,
        "bit" => match i.op() { Some(LOperand::Imm(_)) => Z, _ => N | V | Z },
        "clc" | "sec" => C,
        "clv" => V,
        "trb" | "tsb" => Z,
        "jsl" | "jsr" => ALL,
        _ => 0,
    }
}

#[cfg(test)]
mod tests;
