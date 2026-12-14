//! Dead-store elimination and store sinking — Rust port of `dampf.lir.DeadStores`.
//!
//! Removes stores to a function's own value places that no path reads afterwards (byte by byte,
//! backwards over the blocks). The own places are given as frame offsets by the code generator:
//! the values and parameters of the function and their φ places, which nothing but the function
//! itself reads (a callee's frame never overlaps its caller's, and a value has no address), and
//! which nothing reads after it returns. Stores to anything else (globals, slots, the parameters
//! of a callee, the runtime's registers) stay.
//!
//! A direct access to a place reads or writes its two bytes (one with an 8-bit register); a
//! pointer kept in a place (`[place],y`) reads its three bytes; an indexed access with a value
//! place as base reads all of them.

use dampf_rs::collections::HashMap;
use std::collections::VecDeque;

use crate::backend::place_colouring::BitSet;
use crate::lir::{reg_contents, LBlock, LFunction, LInstr, LItem, LLabel, LOperand};

/// Dead-store pass carrying the set of own frame-bytes.
pub struct DeadStores {
    own: BitSet,
}

impl DeadStores {
    /// `own`: the frame offsets of the bytes of the function's value places.
    pub fn new(own: BitSet) -> Self {
        Self { own }
    }

    /// Removes the dead stores; returns how many.
    pub fn run(&self, f: &mut LFunction) -> usize {
        let live_out = self.live_out(f);
        let mut removed = 0usize;
        for bi in 0..f.blocks.len() {
            let mut live = live_out
                .get(&bi)
                .cloned()
                .unwrap_or_else(BitSet::new);
            let mut k: isize = (f.blocks[bi].items.len() as isize) - 1;
            while k >= 0 {
                let i_opt = match &f.blocks[bi].items[k as usize] {
                    LItem::Instr(ins) => Some(ins.clone()),
                    _ => None,
                };
                let Some(ins) = i_opt else {
                    k -= 1;
                    continue;
                };
                let def = self.def(&ins);
                if let Some(d) = &def {
                    if !d.intersects(&live) {
                        f.blocks[bi].items.remove(k as usize);
                        removed += 1;
                        k -= 1;
                        continue;
                    }
                }
                self.transfer(&ins, &mut live);
                k -= 1;
            }
        }
        if removed > 0 {
            let flat = f.items();
            f.rebuild(flat);
        }
        removed
    }

    /// Moves stores at the end of a block into the successors that read the place, where some
    /// other successor does not. Up to 8 rounds. Returns how many moved.
    pub fn sink(&self, f: &mut LFunction) -> usize {
        let mut moved = 0usize;
        for _ in 0..8 {
            let n = self.sink_once(f);
            if n == 0 {
                break;
            }
            moved += n;
        }
        moved
    }

    fn sink_once(&self, f: &mut LFunction) -> usize {
        let succ = f.successors();
        let live_out = self.live_out(f);
        let mut live_in: HashMap<usize, BitSet> = HashMap::default();
        let mut pred_count: HashMap<usize, usize> = HashMap::default();
        for bi in 0..f.blocks.len() {
            let mut live = live_out
                .get(&bi)
                .cloned()
                .unwrap_or_else(BitSet::new);
            let instrs: Vec<LInstr> = f.blocks[bi].instrs().into_iter().cloned().collect();
            for k in (0..instrs.len()).rev() {
                self.transfer(&instrs[k], &mut live);
            }
            live_in.insert(bi, live);
            for &s in &succ[bi] {
                *pred_count.entry(s).or_insert(0) += 1;
            }
        }
        // For each eligible block, mark ONE store for sinking: (bi, index) -> (dropped store, copies by target block).
        struct Plan {
            source_bi: usize,
            source_k: usize,
            into: Vec<usize>,
            copy: LInstr,
        }
        let mut plans: Vec<Plan> = Vec::new();
        for bi in 0..f.blocks.len() {
            let mut distinct: Vec<usize> = Vec::new();
            for &s in &succ[bi] {
                if !distinct.contains(&s) {
                    distinct.push(s);
                }
            }
            if distinct.len() < 2 {
                continue;
            }
            let items = f.blocks[bi].items.clone();
            let mut k: isize = (items.len() as isize) - 1;
            while k >= 0 {
                let st = match &items[k as usize] {
                    LItem::Instr(ins) => ins.clone(),
                    _ => {
                        k -= 1;
                        continue;
                    }
                };
                let def = self.def(&st);
                if def.is_none() || !self.between(&st, &items, k as usize) {
                    k -= 1;
                    continue;
                }
                let def = def.unwrap();
                let mut into: Vec<usize> = Vec::new();
                let mut some_dead = false;
                let mut ok = true;
                for &s in &distinct {
                    let li_s = live_in.get(&s).cloned().unwrap_or_else(BitSet::new);
                    if !li_s.intersects(&def) {
                        some_dead = true;
                        continue;
                    }
                    // Through the long form of a branch (a block that only jumps) to where it goes.
                    let mut t = s;
                    if jump_only(&f.blocks[t])
                        && *pred_count.get(&t).unwrap_or(&0) == 1
                        && succ[t].len() == 1
                    {
                        t = succ[t][0];
                    }
                    let first = f.blocks[t].instrs().into_iter().next().cloned();
                    let anchor_dup = plans.iter().any(|p| p.into.contains(&t));
                    let ok_t = *pred_count.get(&s).unwrap_or(&0) == 1
                        && *pred_count.get(&t).unwrap_or(&0) == 1
                        && first.is_some()
                        && !jump_only(&f.blocks[t])
                        && first.as_ref().unwrap().m16 == st.m16
                        && first.as_ref().unwrap().x16 == st.x16
                        && !anchor_dup;
                    if !ok_t {
                        ok = false;
                        break;
                    }
                    into.push(t);
                }
                if !ok || !some_dead {
                    k -= 1;
                    continue;
                }
                let copy = LInstr::new_full(
                    st.mnemonic.clone(),
                    st.operand.clone(),
                    st.comment.clone(),
                    st.m16,
                    st.x16,
                    false,
                )
                .with_owner(st.owner.clone());
                plans.push(Plan {
                    source_bi: bi,
                    source_k: k as usize,
                    into,
                    copy,
                });
                break; // one store per block and round: liveness changed
            }
        }
        if plans.is_empty() {
            return 0;
        }
        // Apply: insert copies at target block starts, remove source stores.
        // The removals come first: a block can give a store away and get one in the same round,
        // and an insertion would move the store to remove. (Java replaces by object.)
        let n = plans.len();
        // 1) Remove the source stores: one per block and round, so each index still holds.
        for p in &plans {
            f.blocks[p.source_bi].items.remove(p.source_k);
        }
        // 2) Insert the copies. A block gets one per round at most, and its place is looked up in
        //    the block as it is now.
        for p in &plans {
            for &t in &p.into {
                let items = &mut f.blocks[t].items;
                let pos = anchor_pos(items);
                items.insert(pos, LItem::Instr(p.copy.clone()));
            }
        }
        // 3) Rebuild to normalize.
        let flat = f.items();
        f.rebuild(flat);
        n
    }

    /// The bytes live at the end of each block.
    fn live_out(&self, f: &LFunction) -> HashMap<usize, BitSet> {
        let succ = f.successors();
        let mut preds: HashMap<usize, Vec<usize>> = HashMap::default();
        for bi in 0..f.blocks.len() {
            for &s in &succ[bi] {
                preds.entry(s).or_default().push(bi);
            }
        }
        let mut in_live: HashMap<usize, BitSet> = HashMap::default();
        let mut out_live: HashMap<usize, BitSet> = HashMap::default();
        let mut work: VecDeque<usize> = (0..f.blocks.len()).rev().collect();
        while let Some(bi) = work.pop_front() {
            let mut live = BitSet::new();
            for &s in &succ[bi] {
                if let Some(si) = in_live.get(&s) {
                    live.or(si);
                }
            }
            out_live.insert(bi, live.clone());
            let instrs: Vec<LInstr> = f.blocks[bi].instrs().into_iter().cloned().collect();
            for k in (0..instrs.len()).rev() {
                self.transfer(&instrs[k], &mut live);
            }
            let changed = match in_live.get(&bi) {
                Some(prev) => prev != &live,
                None => true,
            };
            if changed {
                in_live.insert(bi, live);
                for p in preds.get(&bi).cloned().unwrap_or_default() {
                    if !work.contains(&p) {
                        work.push_back(p);
                    }
                }
            }
        }
        out_live
    }

    /// Live before `i`, from live after it.
    fn transfer(&self, i: &LInstr, live: &mut BitSet) {
        if let Some(def) = self.def(i) {
            live.and_not(&def);
        }
        let op = match i.op() {
            Some(LOperand::Mem(m)) if m.frame() => m,
            _ => return,
        };
        if op.indirect {
            let at = op.offset as usize;
            live.set_range(at, at + 3);
            return;
        }
        if !reads(&i.mnemonic) {
            return;
        }
        let at = op.frame_offset();
        if at < 0 {
            // indexed: anything may be read
            live.or(&self.own);
            return;
        }
        let w = width(i) as usize;
        let a = at as usize;
        live.set_range(a, a + w);
    }

    /// The own bytes a store writes completely, or `None` if it is not such a store.
    fn def(&self, i: &LInstr) -> Option<BitSet> {
        let m = i.mnemonic.as_str();
        if !(m == "sta" || m == "stx" || m == "sty" || m == "stz") || i.operand.is_none() {
            return None;
        }
        let at = reg_contents::frame_offset(i.op().as_ref());
        if at < 0 {
            return None;
        }
        let w = width(i) as i32;
        for k in at..at + w {
            if !self.own.get(k as usize) {
                return None;
            }
        }
        let mut d = BitSet::new();
        d.set_range(at as usize, (at + w) as usize);
        Some(d)
    }

    /// Whether the instructions after the store at k, to the block's end, leave the place and
    /// the stored register alone.
    fn between(&self, st: &LInstr, items: &[LItem], k: usize) -> bool {
        let reg = match st.mnemonic.as_str() {
            "sta" => "a",
            "stx" => "x",
            "sty" => "y",
            _ => "",
        };
        let at = reg_contents::frame_offset(st.op().as_ref());
        for j in (k + 1)..items.len() {
            let i = match &items[j] {
                LItem::Instr(ins) => ins,
                LItem::Mark(_) => return false,
                _ => continue,
            };
            if i.m16 != st.m16 || i.x16 != st.x16 {
                return false;
            }
            if let Some(LOperand::Mem(m)) = i.op() {
                if m.frame() {
                    let o = m.frame_offset();
                    if o < 0 || (o - at).abs() <= 1 {
                        return false;
                    }
                }
            }
            let m = i.mnemonic.as_str();
            let allowed = match m {
                "cmp" | "cpx" | "cpy" | "clc" | "sec" | "bcc" | "bcs" | "beq" | "bne"
                | "bmi" | "bpl" | "bvc" | "bvs" | "bra" | "brl" | "jmp" => {
                    !matches!(i.op(), Some(LOperand::Raw(_)))
                }
                "ldx" | "stx" | "inx" | "dex" | "tax" => reg != "x",
                "ldy" | "sty" | "iny" | "dey" | "tay" => reg != "y",
                "stz" => true,
                _ => false,
            };
            if !allowed {
                return false;
            }
        }
        true
    }
}

/// Whether `b` is only a jump (the long form of a branch).
fn jump_only(b: &LBlock) -> bool {
    let code: Vec<&LInstr> = b.instrs();
    code.len() == 1 && !code[0].falls_through()
}

/// Position in a block's items at which a sunk store is inserted — right after its label (comments
/// before the first instruction belong above the store).
fn anchor_pos(items: &[LItem]) -> usize {
    // If the block starts with a label, insert right after it; otherwise before the first item.
    if let Some(LItem::Label(_)) = items.first() {
        1
    } else {
        0
    }
}

/// Bytes a memory access of `i` touches: X and Y are 16 bit in dampf's code, A as the instruction runs.
fn width(i: &LInstr) -> i32 {
    match i.mnemonic.as_str() {
        "ldx" | "ldy" | "stx" | "sty" | "cpx" | "cpy" => {
            if i.x16 {
                2
            } else {
                1
            }
        }
        _ => {
            if i.m16 {
                2
            } else {
                1
            }
        }
    }
}

/// Whether the instruction reads its memory operand.
fn reads(mnemonic: &str) -> bool {
    !matches!(mnemonic, "sta" | "stx" | "sty" | "stz" | "jmp" | "jml" | "jsl" | "jsr")
}

// Silence dead_code on the un-sunk helper methods; they're `pub(crate)` on purpose.
#[allow(dead_code)]
fn _anchor_label_hint(_: &LLabel) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lir::{LBlock, LDirective, LLabel};

    fn mk_fn(blocks: Vec<Vec<LItem>>) -> LFunction {
        LFunction {
            proc: LDirective::blank_line(),
            endproc: None,
            blocks: blocks.into_iter().map(|items| LBlock { items }).collect(),
        }
    }

    fn label(name: &str) -> LItem {
        LItem::Label(LLabel { name: name.into(), text: format!("{name}:") })
    }

    fn instr(mn: &str, op: Option<&str>, m16: bool) -> LItem {
        LItem::Instr(LInstr::new(mn, op.map(str::to_string), None, m16))
    }

    fn own_range(lo: usize, hi: usize) -> BitSet {
        let mut b = BitSet::new();
        b.set_range(lo, hi);
        b
    }

    #[test]
    fn removes_sta_to_own_place_with_no_reader() {
        // lda #$1; sta <own>; rtl — store to own place, nothing reads afterward → dead.
        let mut f = mk_fn(vec![vec![
            label("a"),
            instr("lda", Some("#$1".into()), true),
            instr("sta", Some("dampf_frame+0".into()), true),
            instr("rtl", None, true),
        ]]);
        let ds = DeadStores::new(own_range(0, 8));
        assert_eq!(ds.run(&mut f), 1);
    }

    #[test]
    fn keeps_sta_if_reader_follows() {
        // lda #$1; sta <own>; lda <own>; rtl — second LDA reads it → keep.
        let mut f = mk_fn(vec![vec![
            label("a"),
            instr("lda", Some("#$1".into()), true),
            instr("sta", Some("dampf_frame+0".into()), true),
            instr("lda", Some("dampf_frame+0".into()), true),
            instr("rtl", None, true),
        ]]);
        let ds = DeadStores::new(own_range(0, 8));
        assert_eq!(ds.run(&mut f), 0);
    }

    #[test]
    fn keeps_sta_to_non_own_place() {
        // sta <global> — not in own set, stays.
        let mut f = mk_fn(vec![vec![
            label("a"),
            instr("lda", Some("#$1".into()), true),
            instr("sta", Some("my_global".into()), true),
            instr("rtl", None, true),
        ]]);
        let ds = DeadStores::new(own_range(0, 8));
        assert_eq!(ds.run(&mut f), 0);
    }

    #[test]
    fn removes_two_dead_stores_in_sequence() {
        let mut f = mk_fn(vec![vec![
            label("a"),
            instr("lda", Some("#$1".into()), true),
            instr("sta", Some("dampf_frame+0".into()), true),
            instr("sta", Some("dampf_frame+2".into()), true),
            instr("rtl", None, true),
        ]]);
        let ds = DeadStores::new(own_range(0, 8));
        assert_eq!(ds.run(&mut f), 2);
    }

    #[test]
    fn both_dead_when_nothing_reads_place() {
        // Both the 16-bit and the 8-bit store go to own bytes nothing reads → both dead.
        let mut f = mk_fn(vec![vec![
            label("a"),
            instr("lda", Some("#$1".into()), true),
            instr("sta", Some("dampf_frame+0".into()), true),
            instr("sep", Some("#$20".into()), true),
            {
                let mut i = LInstr::new("sta", Some("dampf_frame+1".into()), None, false);
                i.x16 = true;
                LItem::Instr(i)
            },
            instr("rtl", None, true),
        ]]);
        let ds = DeadStores::new(own_range(0, 8));
        assert_eq!(ds.run(&mut f), 2);
    }

    #[test]
    fn reader_at_block_exit_keeps_store() {
        // Store at end of block, reader in a successor → not dead.
        let mut f = mk_fn(vec![
            vec![
                label("a"),
                instr("lda", Some("#$1".into()), true),
                instr("sta", Some("dampf_frame+0".into()), true),
                instr("bra", Some("b".into()), true),
            ],
            vec![
                label("b"),
                instr("lda", Some("dampf_frame+0".into()), true),
                instr("rtl", None, true),
            ],
        ]);
        let ds = DeadStores::new(own_range(0, 8));
        assert_eq!(ds.run(&mut f), 0);
    }

    #[test]
    fn nothing_moves_across_a_mark() {
        let o = |key: &str| crate::lir::Owner { key: key.into(), incoming: false, word: 0 };
        let mark = LItem::Mark(crate::lir::LMark { copies: vec![crate::lir::MarkCopy { to: o("i2"), from: o("i1"), bytes: 2 }] });
        let st = LInstr::new("sta", Some("z:dampf_frame+0".into()), None, true);
        let ds = DeadStores::new(own_range(0, 8));
        let after = |m: Vec<LItem>| [vec![LItem::Instr(st.clone())], m, vec![instr("bra", Some("a"), true)]].concat();
        assert!(ds.between(&st, &after(vec![]), 0));
        assert!(!ds.between(&st, &after(vec![mark]), 0));
    }

    /// A chain of tests (a `switch`) after three stores, one for each way out. Each round moves the
    /// stores one test further, so the second test gets one and gives one away at the same time.
    /// `name`: the label of the block of the second test, or none.
    fn chain(name: Option<&str>) -> LFunction {
        let stz = |at: i32| instr("stz", Some(&format!("z:dampf_frame+{at}")), true);
        let way = |l: &str, at: i32| vec![label(l), instr("lda", Some(&format!("z:dampf_frame+{at}")), true), instr("rtl", None, true)];
        let mut second: Vec<LItem> = name.map(label).into_iter().collect();
        second.extend([instr("cpx", Some("#$0001"), true), instr("beq", Some("two"), true)]);
        mk_fn(vec![
            vec![label("a"), stz(0), stz(2), stz(4), instr("cpx", Some("#$0000"), true), instr("beq", Some("one"), true)],
            second,
            way("three", 4),
            way("one", 0),
            way("two", 2),
        ])
    }

    /// The stores left in each block.
    fn stores(f: &LFunction) -> Vec<Vec<String>> {
        f.blocks.iter().map(|b| b.instrs().iter().filter(|i| i.mnemonic == "stz").map(|i| i.operand.clone().unwrap()).collect()).collect()
    }

    #[test]
    fn a_block_that_gets_a_store_and_gives_one_away_loses_none() {
        for name in [Some("next"), None] {
            let mut f = chain(name);
            DeadStores::new(own_range(0, 8)).sink(&mut f);
            let at = |k: i32| vec![format!("z:dampf_frame+{k}")];
            assert_eq!(stores(&f), vec![vec![], vec![], at(4), at(0), at(2)], "second block: {name:?}");
        }
    }
}
