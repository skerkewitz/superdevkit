//! Rust port of `dampf.backend.SwitchSelection` (~299 Java LOC): a chain of comparisons for a
//! `switch`, or a jump table where that costs fewer cycles (ADR-6FM7MWGX).
//!
//! * [`plan`] decides whether a given switch is cheaper as a table; [`table`] emits the
//!   dispatch (and returns the `Written` to be laid down after the function's code);
//!   [`chain`] emits the fall-back chain of `cmp`/`bne`/`jmp` instructions.
//!
//! The selector operates through [`Selection`] exactly like `BranchSelection`/`CallSelection`:
//! it reads `sel.ranges`, `sel.x_taken`, `sel.m8`, `sel.x_resident`, and writes LIR via
//! `sel.ins`, `sel.place`, `sel.flags_of`.
//!
//! [`ADR-6FM7MWGX`]: see `docs/adr/`.

use dampfr_frontend::collections::HashSet;

use dampfr_mir::mir::{BlockId, InstrId, MType, Op, Value};
use dampfr_mir::range::Range;
use dampfr_mir::analysis::ranges::ufull;
use dampfr_frontend::source::SourcePos;

use crate::backend::branch_selection;
use crate::backend::selection::{self as sel_mod, Selection};
use crate::lir::{Acc, Label, LOperand, Raw};
use crate::snes;

// ---------------------------------------------------------------- constants

/// At most this many table entries per case: a table is then about as large as the chain.
pub const SPREAD: i64 = 4;
/// At most this many entries (8 KB).
pub const MAX_ENTRIES: i64 = 0x1000;
/// ASL A, TAX, JMP (abs,X).
pub const JUMP_CYCLES: i32 = 2 + 2 + 6;
/// CMP #imm and a branch not taken.
pub const CHECK_CYCLES: i32 = 3 + 2;
/// SEC and SBC #imm.
pub const SUBTRACT_CYCLES: i32 = 2 + 3;
/// Up to this lo the base of the table, `table-2*lo`, cannot wrap below the start of the
/// bank: the table lies at [`snes::ROM_START`] or above, its base at half that or above.
pub const BASE_LIMIT: i64 = (snes::ROM_START / 4) as i64;

/// The BEQ of a first case 0: taken, and not taken on the way to the table.
pub const ZERO_TAKEN: i32 = 3;
pub const ZERO_NOT_TAKEN: i32 = 2;

// ---------------------------------------------------------------- Table / Written

/// A jump table: entry k for the 16-bit value `lo + k`. `subtract`: the dispatch subtracts lo
/// first (else it offsets the table's address); `below`, `above`: the value may lie below lo
/// or above hi, and a check sends it to default; `zero_first`: the first case is 0 and is
/// tested before the table (`BEQ`, no compare after the load). `cycles`: the dispatch
/// through the table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub lo: i32,
    pub size: i32,
    pub subtract: bool,
    pub below: bool,
    pub above: bool,
    pub zero_first: bool,
    pub cycles: i32,
}

impl Table {
    pub fn hi(&self) -> i32 {
        (self.lo + self.size - 1) & 0xFFFF
    }

    /// The average over n cases: with zero_first 3 for the first (a BEQ taken), the others 2
    /// more (not taken).
    pub fn average(&self, n: i32) -> f64 {
        if self.zero_first {
            (ZERO_TAKEN as f64 + (n - 1) as f64 * (self.cycles + ZERO_NOT_TAKEN) as f64) / n as f64
        } else {
            self.cycles as f64
        }
    }
}

/// A table to write after the function's code: its label, its entries, the switch's position.
#[derive(Clone, Debug)]
pub struct Written {
    pub label: String,
    pub entries: Vec<String>,
    pub pos: SourcePos,
}

// ---------------------------------------------------------------- planning

/// The average cost of the chain over n cases: 5k + 6 for the k-th, k from 0; 3 less for all
/// of them when the first case is 0, which needs no CMP after the load.
pub fn chain_cycles(n: i32, first_is_zero: bool) -> f64 {
    5.0 * (n - 1) as f64 / 2.0 + 6.0 - if first_is_zero { 3.0 } else { 0.0 }
}

/// The cheapest table for these 16-bit case values (in the order of the source), or `None`
/// where the chain costs no more on average over the cases.
pub fn plan_cases(cases: &[i32], u: Option<Range>, s: Option<Range>) -> Option<Table> {
    let n = cases.len() as i32;
    if n < 2 {
        return None;
    }
    let zero_first = cases[0] == 0;
    let ur = u.unwrap_or(Range::new(0, 0xFFFF));
    let sr = s.unwrap_or(Range::new(-0x8000, 0x7FFF));
    let mut umin: i64 = i64::MAX;
    let mut umax: i64 = i64::MIN;
    let mut smin: i64 = i64::MAX;
    let mut smax: i64 = i64::MIN;
    for &c in cases {
        let cu = c as i64;
        umin = umin.min(cu);
        umax = umax.max(cu);
        // sign-extend the low 16 bits (Java: `(short) c`)
        let sc = (c as i16) as i64;
        smin = smin.min(sc);
        smax = smax.max(sc);
    }
    // the cases' own interval, unsigned or signed, and each widened to the value's range
    // where that drops a check
    let candidates = [
        table_for(umin, umax, ur, ur, zero_first),
        table_for(umin.min(ur.lo), umax.max(ur.hi), ur, ur, zero_first),
        table_for(smin, smax, sr, ur, zero_first),
        table_for(smin.min(sr.lo), smax.max(sr.hi), sr, ur, zero_first),
    ];
    let mut best: Option<Table> = None;
    for t in &candidates {
        if (t.size as i64) <= SPREAD * n as i64
            && (t.size as i64) <= MAX_ENTRIES
            && match &best {
                None => true,
                Some(b) => t.cycles < b.cycles || (t.cycles == b.cycles && t.size < b.size),
            }
        {
            best = Some(t.clone());
        }
    }
    match best {
        Some(b) if b.average(n) < chain_cycles(n, zero_first) => Some(b),
        _ => None,
    }
}

/// The table for the values lo..hi, read as r is (signed or unsigned); `ur`: the value's
/// unsigned range, which the compares of the form without subtraction test.
fn table_for(lo: i64, hi: i64, r: Range, ur: Range, zero_first: bool) -> Table {
    let size = (hi - lo + 1) as i32;
    // subtracting lo: one unsigned compare with the size tests both ends
    let outside = r.lo < lo || r.hi > hi;
    let with_subtract = JUMP_CYCLES + SUBTRACT_CYCLES + if outside { CHECK_CYCLES } else { 0 };
    // offsetting the table's address instead: the doubled value must not overflow, the
    // table's base not wrap, and each end is an unsigned compare of its own
    if lo >= 0 && lo <= BASE_LIMIT && hi < 0x8000 {
        let below = ur.lo < lo;
        let above = ur.hi > hi;
        let with_offset = JUMP_CYCLES + if below { CHECK_CYCLES } else { 0 } + if above { CHECK_CYCLES } else { 0 };
        if with_offset <= with_subtract {
            return Table {
                lo: lo as i32,
                size,
                subtract: false,
                below,
                above,
                zero_first,
                cycles: with_offset,
            };
        }
    }
    Table {
        lo: (lo as i32) & 0xFFFF,
        size,
        subtract: true,
        below: outside,
        above: outside,
        zero_first,
        cycles: with_subtract,
    }
}

/// The table for switch `s` in block `b`, or `None` for the chain: a value of one word, a
/// table that pays, X free, and at most one successor whose φ lives in X.
pub fn plan(sel: &Selection, s_iid: InstrId, b: BlockId) -> Option<Table> {
    let node = &sel.function.nodes[s_iid.0];
    let (cases, _targets, _otherwise) = match &node.op {
        Op::Switch { cases, targets, otherwise } => (cases.clone(), targets.clone(), *otherwise),
        _ => return None,
    };
    let value = &node.ops[0];
    let ty = value.ty(&sel.function);
    if sel_mod::words(ty) != 1 || ty == MType::I1 || sel.x_taken.is_some() || sel.m8 {
        return None;
    }
    if x_inits(sel, b, s_iid).len() > 1 {
        return None;
    }
    // Dedup cases, keeping first occurrence.
    let mut seen: HashSet<i32> = HashSet::default();
    let mut uniq: Vec<i32> = Vec::new();
    for &c in &cases {
        let w = ty.wrap(c) as i32;
        if seen.insert(w) {
            uniq.push(w);
        }
    }
    let u = sel.ranges.at_unsigned(&sel.function, value, b);
    // an i8 is kept zero-extended in its word: as a signed word it is the unsigned byte
    let sg = if ty == MType::I8 { u } else { sel.ranges.at(&sel.function, value, b) };
    // Fall back to the type's full unsigned range when at() returned None (not reached).
    let u_fallback = u.or(Some(ufull(ty)));
    plan_cases(&uniq, u_fallback, sg)
}

/// The successors whose φ lives in X (a loop counter), with the value X starts with there.
/// Preserves insertion order of successors (Java uses `LinkedHashSet`).
pub fn x_inits(sel: &Selection, b: BlockId, terminator: InstrId) -> Vec<(BlockId, Value)> {
    let mut out: Vec<(BlockId, Value)> = Vec::new();
    let mut seen: HashSet<BlockId> = HashSet::default();
    let successors = sel.function.successors_of(terminator);
    for succ in successors {
        if !seen.insert(succ) {
            continue;
        }
        for iid in &sel.function.blocks[succ.0].instrs {
            let node = &sel.function.nodes[iid.0];
            let from = match &node.op {
                Op::Phi { from } => from.clone(),
                _ => break,
            };
            let idx = match from.iter().position(|bb| *bb == b) {
                Some(i) => i,
                None => continue,
            };
            let v = node.ops[idx].clone();
            if let Some(&resident) = sel.x_resident.get(iid) {
                let is_resident = matches!(&v, Value::Instr(vid) if *vid == resident);
                if !is_resident {
                    // Record once per successor block.
                    if !out.iter().any(|(bb, _)| *bb == succ) {
                        out.push((succ, v));
                    }
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- chain

/// The chain: every case compared in turn, then default. Each case in the long form (`BNE
/// next / JMP case`), which `BranchRelax` makes a `BEQ` where that reaches.
pub fn chain(sel: &mut Selection, s_iid: InstrId, next: Option<BlockId>) {
    let node = sel.function.nodes[s_iid.0].clone();
    let (cases, targets, otherwise) = match &node.op {
        Op::Switch { cases, targets, otherwise } => (cases.clone(), targets.clone(), *otherwise),
        _ => panic!("switch_selection::chain on non-switch"),
    };
    let value = node.ops[0].clone();
    let ty = value.ty(&sel.function);
    let words = sel_mod::words(ty) as i32;
    for (k, &c) in cases.iter().enumerate() {
        let wrapped = ty.wrap(c);
        let next_case = sel.next_label();
        for w in 0..words {
            let op = sel.operand_of(&value, w);
            sel.ins("lda", Some(op));
            let shift = (16 * w).min(63);
            let piece = (wrapped as i64) >> shift & 0xFFFF;
            sel.ins("cmp", Some(LOperand::Imm(sel_mod::imm(piece))));
            sel.ins_relax(
                "bne",
                Some(LOperand::Label(Label::new(next_case.clone()))),
                words == 1,
            );
        }
        let target_name = sel.function.blocks[targets[k].0].name.clone();
        sel.ins_relax("jmp", Some(LOperand::Label(Label::new(target_name))), true);
        sel.place(&next_case);
    }
    if Some(otherwise) != next {
        let otherwise_name = sel.function.blocks[otherwise.0].name.clone();
        sel.ins_relax("jmp", Some(LOperand::Label(Label::new(otherwise_name))), true);
    }
}

// ---------------------------------------------------------------- table emission

/// The dispatch through table `t`, after the φ copies (`x_init`: the successor whose φ lives
/// in X and its start value, loaded behind the jump on the way there). Returns the table's
/// label and entries, which the function writes after its code.
pub fn table(
    sel: &mut Selection,
    s_iid: InstrId,
    b: BlockId,
    t: &Table,
    x_init: &[(BlockId, Value)],
) -> Written {
    let node = sel.function.nodes[s_iid.0].clone();
    let (cases, targets, otherwise) = match &node.op {
        Op::Switch { cases, targets, otherwise } => (cases.clone(), targets.clone(), *otherwise),
        _ => panic!("switch_selection::table on non-switch"),
    };
    let value = node.ops[0].clone();
    let ty = value.ty(&sel.function);
    let block_name = sel.function.blocks[b.0].name.clone();
    let table_name = format!("{}_table", block_name);

    // Where each successor is entered: its block, or a stub that loads X first
    // (ordered to match Java's LinkedHashMap insertion order).
    let mut entry: Vec<(BlockId, String)> = Vec::new();
    let mut stubs: Vec<(BlockId, String)> = Vec::new();
    for (succ, _v) in x_init {
        let stub_name = format!("{}_x{}", block_name, stubs.len());
        stubs.push((*succ, stub_name.clone()));
        entry.push((*succ, stub_name));
    }
    let entry_of = |blk: BlockId, default_name: &str| -> String {
        entry
            .iter()
            .find(|(bb, _)| *bb == blk)
            .map(|(_, n)| n.clone())
            .unwrap_or_else(|| default_name.to_string())
    };
    let otherwise_name = sel.function.blocks[otherwise.0].name.clone();
    let otherwise_label = entry_of(otherwise, &otherwise_name);

    let value_op = sel.operand_of(&value, 0);

    if t.zero_first {
        // the first case, 0, before the table: often the common one ("nothing to do here")
        sel.flags_of(&value_op);
        let other = sel.next_label();
        sel.ins_relax("bne", Some(LOperand::Label(Label::new(other.clone()))), true);
        let first_target = targets[0];
        let first_target_name = sel.function.blocks[first_target.0].name.clone();
        let first_label = entry_of(first_target, &first_target_name);
        sel.ins_relax("jmp", Some(LOperand::Label(Label::new(first_label))), true);
        sel.place(&other); // (A still holds the value)
    } else {
        sel.ins("lda", Some(value_op.clone()));
    }
    if t.subtract {
        sel.ins("sec", None);
        sel.ins("sbc", Some(LOperand::Imm(sel_mod::imm(t.lo as i64))));
        if t.below || t.above {
            sel.ins("cmp", Some(LOperand::Imm(sel_mod::imm(t.size as i64))));
            to_default(sel, "bcs", &otherwise_label);
        }
    } else {
        if t.below {
            sel.ins("cmp", Some(LOperand::Imm(sel_mod::imm(t.lo as i64))));
            to_default(sel, "bcc", &otherwise_label);
        }
        if t.above {
            sel.ins("cmp", Some(LOperand::Imm(sel_mod::imm((t.hi() + 1) as i64))));
            to_default(sel, "bcs", &otherwise_label);
        }
    }
    sel.ins("asl", Some(LOperand::Acc(Acc)));
    sel.ins("tax", None);
    let base = if t.subtract { 0 } else { 2 * t.lo };
    let jump_text = if base == 0 {
        format!("(.loword({}),x)", table_name)
    } else {
        format!("(.loword({}-{}),x)", table_name, base)
    };
    sel.ins("jmp", Some(LOperand::Raw(Raw { text: jump_text })));

    // Emit each X-stub: `place; ldx <start>; jump to the successor block`.
    for (succ, stub_name) in &stubs {
        sel.place(stub_name);
        let start_value = x_init
            .iter()
            .find(|(bb, _)| bb == succ)
            .map(|(_, v)| v.clone())
            .expect("stub without x_init");
        let op0 = sel.operand_of(&start_value, 0);
        sel.ins("ldx", Some(op0));
        branch_selection::jump_to(sel, *succ);
    }

    // The entries: default for every slot; then each case value fills its slot with the
    // target. The first of equal cases wins, which matches Java's "walk backwards" rule.
    let mut entries: Vec<String> = vec![otherwise_label.clone(); t.size as usize];
    for c in (0..cases.len()).rev() {
        let k = ((ty.wrap(cases[c]) as i64 - t.lo as i64) & 0xFFFF) as usize;
        let target = targets[c];
        let target_name = sel.function.blocks[target.0].name.clone();
        let label = entry_of(target, &target_name);
        entries[k] = label;
    }

    Written {
        label: table_name,
        entries,
        pos: node.pos.clone(),
    }
}

/// A branch to default when the condition holds, in the long form `BranchRelax` shortens.
fn to_default(sel: &mut Selection, branch: &str, otherwise_label: &str) {
    let inside = sel.next_label();
    sel.ins_relax(
        branch_selection::inverse(branch),
        Some(LOperand::Label(Label::new(inside.clone()))),
        true,
    );
    sel.ins_relax(
        "jmp",
        Some(LOperand::Label(Label::new(otherwise_label.to_string()))),
        true,
    );
    sel.place(&inside);
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_cycles_matches_java() {
        // 5*(n-1)/2 + 6, minus 3 when first is zero.
        assert!((chain_cycles(1, false) - 6.0).abs() < 1e-9);
        assert!((chain_cycles(2, false) - 8.5).abs() < 1e-9);
        assert!((chain_cycles(4, false) - 13.5).abs() < 1e-9);
        assert!((chain_cycles(4, true) - 10.5).abs() < 1e-9);
    }

    #[test]
    fn table_for_offset_wins_when_no_check() {
        // 0..3 within the unsigned range 0..3: no checks, pure offset dispatch.
        let r = Range::new(0, 3);
        let t = table_for(0, 3, r, r, false);
        assert!(!t.subtract);
        assert!(!t.below);
        assert!(!t.above);
        assert_eq!(t.size, 4);
        assert_eq!(t.cycles, JUMP_CYCLES);
    }

    #[test]
    fn table_for_subtract_when_lo_too_high() {
        // lo too close to the bank wrap → force subtract.
        let r = Range::new(0x4000, 0x4003);
        let t = table_for(0x4000, 0x4003, r, r, false);
        assert!(t.subtract);
        assert_eq!(t.size, 4);
    }

    #[test]
    fn plan_small_n_returns_none() {
        assert_eq!(plan_cases(&[1], None, None), None);
    }

    #[test]
    fn plan_returns_table_for_dense_cases() {
        // Eight consecutive cases from 0: a jump table is clearly cheaper.
        let cases: Vec<i32> = (0..8).collect();
        let r = Range::new(0, 7);
        let t = plan_cases(&cases, Some(r), Some(r));
        assert!(t.is_some(), "expected a table for 0..7");
        let t = t.unwrap();
        assert_eq!(t.lo, 0);
        assert_eq!(t.size, 8);
        assert!(!t.subtract);
    }

    #[test]
    fn plan_spread_limit_blocks_sparse_cases() {
        // Three cases spread over a large range: `size > SPREAD * n` so no candidate stays.
        let cases = vec![0, 100, 1000];
        let r = Range::new(0, 1000);
        let t = plan_cases(&cases, Some(r), Some(r));
        assert!(t.is_none(), "sparse cases must fall back to chain");
    }

    #[test]
    fn plan_zero_first_detected() {
        let cases = vec![0, 1, 2, 3, 4, 5];
        let r = Range::new(0, 5);
        let t = plan_cases(&cases, Some(r), Some(r)).unwrap();
        assert!(t.zero_first);
    }

    #[test]
    fn check_of_a_table_branches_straight_to_default() {
        use crate::lir::passes::branch_relax;
        let mut f = dampfr_mir::mir::Function::new("f".to_string(), MType::Void, None);
        f.new_block(Some("entry"));
        let ranges = dampfr_mir::analysis::Ranges::analyze(&f);
        let mut sel = Selection::analyse(f, ranges);
        sel.out.open_proc("f");
        sel.place("b0");
        to_default(&mut sel, "bcs", "b1_default");
        sel.ins("tax", None);
        sel.place("b1_default");
        sel.ins("rtl", None);
        sel.out.close_proc();
        let mut lf = sel.out.into_function();
        branch_relax::run(&mut lf);
        let code: Vec<String> = lf.instrs().iter()
            .map(|i| format!("{} {}", i.mnemonic, i.operand.as_deref().unwrap_or(""))).collect();
        assert_eq!(code, ["bcs b1_default", "tax ", "rtl "]);
    }
}
