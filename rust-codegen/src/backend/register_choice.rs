//! Rust port of `dampf.backend.RegisterChoice` (B3 of docs/archive/compiler-flaws.md).
//!
//! Keeps places in X or Y instead of the frame where that saves cycles, on the LIR selection
//! wrote, before the places get addresses. A candidate is a group of places (marked places + the
//! coalesced copies) of one word that goes to register R for its whole live range when
//!
//! * every item that names it has a form with R (see [`replacement`]),
//! * nothing else writes R while it is live, and R holds nothing else where it is written,
//! * no flags that are read change,
//! * the weighted cycles saved are more than none.
//!
//! A candidate may also take R for one loop only (loaded on the ways in, stored on the ways
//! out), or for the part of a loop that leaves R alone.
//!
//! Candidates are taken greedily by the cycles they save, X first, then Y.
//!
//! Java's `LCopy` (a φ copy, one item until the places have addresses) is an `lda` / `sta` pair
//! flagged `from_copy` here; [`is_copy`] and [`plan`] treat the pair as that one item. A mark
//! ([`crate::lir::LMark`]) names its places like an instruction that reads and writes them, for no
//! cycles, and goes where its group takes a register. Forms of several instructions do not reach
//! across one.

use std::collections::{HashMap, HashSet};

use crate::backend::place_colouring::{owner_group, Analysis, BitSet, Group};
use crate::lir::reg_contents;
use crate::lir::{DirectiveKind, LBlock, LFunction, LInstr, LItem, LMark, LOperand, Mem, Owner};
use crate::lir::passes::redundant_loads::{self, reads as flag_reads, writes as flag_writes};
use crate::target::cycles65816;

// ---------------------------------------------------------------- Reg

/// The index register a candidate may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reg {
    X,
    Y,
}

impl Reg {
    pub fn name(self) -> &'static str { if self == Reg::X { "x" } else { "y" } }
    pub fn load(self) -> &'static str { if self == Reg::X { "ldx" } else { "ldy" } }
    pub fn store(self) -> &'static str { if self == Reg::X { "stx" } else { "sty" } }
    pub fn inc(self) -> &'static str { if self == Reg::X { "inx" } else { "iny" } }
    pub fn dec(self) -> &'static str { if self == Reg::X { "dex" } else { "dey" } }
    pub fn to_a(self) -> &'static str { if self == Reg::X { "txa" } else { "tya" } }
    pub fn from_a(self) -> &'static str { if self == Reg::X { "tax" } else { "tay" } }
    pub fn other(self) -> Reg { if self == Reg::X { Reg::Y } else { Reg::X } }
    /// The transfer from this register to the other (`txy`, `tyx`).
    pub fn to_other(self) -> &'static str { if self == Reg::X { "txy" } else { "tyx" } }
}

// ---------------------------------------------------------------- Context (what the caller returns)

/// Function-level information `RegisterChoice` needs about the function being looked at:
/// * `returns_x`: the function returns a value of two words, its high word in X;
/// * `returns_a`: the function returns a value in A.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReturnShape {
    pub returns_x: bool,
    pub returns_a: bool,
}

// ---------------------------------------------------------------- NZ_* and other flag constants

const NZ_A: i32 = 1;
const NZ_X: i32 = 2;
const NZ_Y: i32 = 4;

// Local names matching Java's `CARRY` / `OVERFLOW` on top of `RedundantLoads.N`, `Z`.
const CARRY: u32 = redundant_loads::C;
const OVERFLOW: u32 = redundant_loads::V;
const N: u32 = redundant_loads::N;
const Z: u32 = redundant_loads::Z;

// ---------------------------------------------------------------- Plan / Replacement / Round

/// A candidate's plan: what each of its items becomes, and the weighted cycles it saves.
#[derive(Clone, Debug)]
struct Plan {
    #[allow(dead_code)]
    group: usize,
    #[allow(dead_code)]
    reg: Reg,
    replace: HashMap<usize, Vec<LItem>>,
    benefit: f64,
    /// Where the plan affects the code: the [`positions`] of the items, not their flat indices.
    region: BitSet,
}

/// What an item that names g becomes with g in r: the items, the cycles of the old code, whether
/// it now sets N and Z where the old code did not (or no longer sets them), and whether it writes r.
#[derive(Clone, Debug)]
struct Replacement {
    items: Vec<LItem>,
    before: u32,
    flags_changed: bool,
    writes_reg: bool,
}

struct Round {
    flags_out: HashMap<usize, u32>,
    r_live_out: HashMap<usize, bool>,
    read: BitSet,
    /// The position of every item, by flat index (see [`positions`]).
    position: Vec<usize>,
    /// Groups each block's items name (by rep index).
    named: HashMap<usize, HashSet<usize>>,
    /// Loads of A that RedundantLoads will take anyway (flat item indexes).
    free: HashSet<usize>,
    a_live_out: HashMap<usize, bool>,
    other_live_out: HashMap<usize, bool>,
}

// ---------------------------------------------------------------- run

/// Puts places in registers where it pays; returns how many groups went. Equivalent to the
/// simplest `RegisterChoice.run` overload in Java (no part-of-loop pass). `analyse` derives the
/// places of the code as it is: it runs again before every round, because `Analysis.access` and
/// `Analysis.live_in` are keyed by positions that each applied plan moves.
pub fn run(
    lf: &mut LFunction,
    analyse: &dyn Fn(&LFunction) -> Analysis,
    tracked: &dyn Fn(&Owner) -> bool,
    weights: &HashMap<usize, f64>,
    loops: &[HashSet<usize>],
    shape: ReturnShape,
) -> usize {
    let mut block_weights: HashMap<usize, f64> = weights.clone();
    let mut block_loops: Vec<HashSet<usize>> = loops.to_vec();
    let mut n = 0;
    for &r in &[Reg::X, Reg::Y] {
        n += rounds(lf, analyse, tracked, r, &mut block_weights, false, &mut block_loops, shape, None);
    }
    if n > 0 && drop_flag_transfers(lf, shape) {
        // one more application: the sweep that removes TXA / TYA that only set N and Z.
    }
    n
}

/// Second phase, matches Java's `RegisterChoice.runParts`: tries to put each tracked group in
/// a register for a *part* of a loop (the blocks where the register is not clobbered and holds
/// nothing else), loaded on every way in and stored on every way out. One group per round so the
/// finish passes see each decision before the next part decision depends on it.
///
/// With `worst = Some(f)`: the worst-case undo guard. After every applied part plan, `worst(lf)`
/// gives the finished code's worst case; a plan whose application makes the worst case grow is
/// reverted (the group stays off `r`). Mirrors Java's `runParts(..., worst, ...)`.
/// With `worst = None`: parts are applied unconditionally (kept for tests).
pub fn run_parts(
    lf: &mut LFunction,
    analyse: &dyn Fn(&LFunction) -> Analysis,
    tracked: &dyn Fn(&Owner) -> bool,
    part_weights: &HashMap<usize, f64>,
    worst: Option<&dyn Fn(&LFunction) -> i64>,
    loops: &[HashSet<usize>],
    shape: ReturnShape,
) -> usize {
    let mut block_weights: HashMap<usize, f64> = part_weights.clone();
    let mut block_loops: Vec<HashSet<usize>> = loops.to_vec();
    let mut n = 0;
    for &r in &[Reg::X, Reg::Y] {
        n += rounds(lf, analyse, tracked, r, &mut block_weights, true, &mut block_loops, shape, worst);
    }
    if n > 0 && drop_flag_transfers(lf, shape) {
        // one more application: the sweep that removes TXA / TYA that only set N and Z.
    }
    n
}

/// One round of choosing for register `r` until nothing goes. The weights/loops maps are mutated
/// to follow the new block structure after each `apply`. With `parts_only` the whole-function
/// and whole-loop plans are skipped; each round tries one *part* of a loop (a subset of its
/// blocks that leaves `r` alone), one group at a time, matching Java's `runParts` behaviour.
/// With `worst = Some(f)`: after each apply, `worst(lf)` is compared to the previous worst case;
/// a plan that makes it grow is reverted. Matches Java's undo in `rounds` when `partsOnly`.
fn rounds(
    lf: &mut LFunction,
    analyse: &dyn Fn(&LFunction) -> Analysis,
    tracked: &dyn Fn(&Owner) -> bool,
    r: Reg,
    block_weights: &mut HashMap<usize, f64>,
    parts_only: bool,
    block_loops: &mut Vec<HashSet<usize>>,
    shape: ReturnShape,
    worst: Option<&dyn Fn(&LFunction) -> i64>,
) -> usize {
    let mut n = 0usize;
    let mut worst_now: i64 = match worst {
        Some(w) if parts_only => w(lf),
        _ => 0,
    };
    // Groups already taken as a part this phase: Java's `inPart`. A part plan whose replacements
    // are applied still names its group on the entry/exit loads/stores, so analysis sees it as
    // live; without this guard the group would be considered again every round and keep stealing
    // Y after X on the same code.
    // Keyed by the members (Java's `key(g)`): the groups are found again in every round.
    let mut in_part: HashSet<Vec<(String, bool)>> = HashSet::new();
    loop {
        let an = &analyse(lf);
        let code = without_copies(lf);
        let round = Round {
            flags_out: flags_live_out(&code, shape),
            r_live_out: register_live_out(lf, r, shape),
            read: read_units(an),
            position: positions(lf),
            named: named_groups(lf, an),
            free: free_loads(lf, &code),
            a_live_out: a_live_out(lf, shape),
            other_live_out: register_live_out(lf, r.other(), shape),
        };

        let mut plans: Vec<Plan> = Vec::new();
        for gi in 0..an.groups.len() {
            let g = &an.groups[gi];
            if g.into.is_some() || g.fixed.is_some() || g.direct || g.bytes != 2 || !all_tracked(g, tracked, an) {
                continue;
            }
            let mut best: Option<Plan> = None;
            if !parts_only {
                if let Some(p) = plan(lf, an, &round, gi, r, block_weights, None, false, shape) {
                    best = Some(p);
                }
                for loop_set in block_loops.iter() {
                    if let Some(q) = plan(lf, an, &round, gi, r, block_weights, Some(loop_set), false, shape) {
                        if best.as_ref().map(|b| q.benefit > b.benefit).unwrap_or(true) {
                            best = Some(q);
                        }
                    }
                }
            } else if !in_part.contains(&member_key(an, gi)) {
                for loop_set in block_loops.iter() {
                    for part in parts(lf, an, &round, gi, r, block_weights, loop_set, shape) {
                        if let Some(q) = plan(lf, an, &round, gi, r, block_weights, Some(&part), true, shape) {
                            if best.as_ref().map(|b| q.benefit > b.benefit).unwrap_or(true) {
                                best = Some(q);
                            }
                        }
                    }
                }
            }
            if let Some(p) = best {
                if p.benefit > 0.0 {
                    plans.push(p);
                }
            }
        }

        plans.sort_by(|a, b| b.benefit.partial_cmp(&a.benefit).unwrap_or(std::cmp::Ordering::Equal));

        let mut taken = BitSet::new();
        let mut replace: HashMap<usize, Vec<LItem>> = HashMap::new();
        let mut chosen = 0usize;
        for p in plans {
            // Java takes one part per round so the worst-case guard can judge each one on the
            // finished code the previous ones produced. Rust mirrors the shape but without the
            // undo check (`run_parts` doc).
            if parts_only && chosen > 0 {
                break;
            }
            if !p.region.intersects(&taken) {
                taken.or(&p.region);
                if parts_only {
                    in_part.insert(member_key(an, p.group));
                }
                replace.extend(p.replace);
                chosen += 1;
            }
        }
        if chosen == 0 {
            return n;
        }

        let was_block = blocks_of_items(lf);
        let before: Option<Vec<LItem>> = if parts_only && worst.is_some() {
            Some(lf.items())
        } else {
            None
        };
        let mut origin = apply(lf, &replace, &was_block);
        // parts_only undo: if the finished code's worst case grew, revert. Matches Java's
        // `rounds` block `if (partsOnly) { long now = worst.applyAsLong(lf); ... }` — `n--`
        // cancels the `n += chosen` below since `chosen == 1` in parts-only mode.
        let mut undone = 0usize;
        if parts_only {
            if let (Some(w), Some(before)) = (worst, before) {
                let now = w(lf);
                if now > worst_now {
                    lf.rebuild(before);
                    origin = was_block;
                    undone = 1;
                } else {
                    worst_now = now;
                }
            }
        }
        follow(lf, &origin, block_weights, block_loops);
        n += chosen - undone;
    }
}

// ---------------------------------------------------------------- bookkeeping

/// The position of every item, by flat index: what the regions of two plans are compared by.
///
/// **All blank lines have one position, on purpose.** Java keeps the positions in an
/// `IdentityHashMap`, and every blank line of a function is the one object
/// `LDirective.BLANK_LINE`. So two plans whose regions both have a blank line in them (there is
/// one before every C line) overlap wherever they are, and the second waits for the next round.
/// That makes no plan wrong, but it decides which are taken, and Rust has to choose as Java does.
///
/// The number is the one Java ends up with: `put(item, position.size())` gives the line the
/// position of its last occurrence, and as the map does not grow for a key it has, the item after
/// that occurrence gets the same number once more. A φ copy is one item in Java, so both halves
/// of the pair have one position.
///
/// `BLANK_LINE` is the only item Java shares. The other place where that shows is
/// [`blocks_of_items`].
fn positions(lf: &LFunction) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let mut size = 0usize; // Java's `position.size()`
    let mut blanks: Vec<usize> = Vec::new();
    for b in &lf.blocks {
        for (k, it) in b.items.iter().enumerate() {
            if is_copy(it) && k > 0 && matches!(it, LItem::Instr(i) if i.mnemonic == "sta") {
                out.push(out[out.len() - 1]); // the copy's load is at k - 1
                continue;
            }
            out.push(size);
            let blank = is_blank(it);
            if !blank || blanks.is_empty() {
                size += 1;
            }
            if blank {
                blanks.push(out.len() - 1);
            }
        }
    }
    if let Some(&last) = blanks.last() {
        let at = out[last];
        for k in blanks {
            out[k] = at;
        }
    }
    out
}

fn is_blank(it: &LItem) -> bool {
    matches!(it, LItem::Directive(d) if d.kind == DirectiveKind::Blank)
}

/// The block of every item, by flat index.
///
/// **All blank lines are in the last block that has one, on purpose**, as in Java's `origins`,
/// another map by item (see [`positions`]). [`follow`] asks for the first item of a block, and a
/// block without a label can start with a blank line: the C line after a small block copy, which
/// ends with the branch of its loop. After the first round such a block has the weight and the
/// loops of another one. That is a worse estimate, not wrong code: a plan for a set of blocks
/// loads and stores on every way into and out of it, whatever the set.
///
/// **What follows in Java is a bug and is not copied here.** The loop seems to be left to that
/// block then, and [`loop_edges`] may put a store at its first item. Java's `apply` looks that up
/// by item again and puts the store before *every* blank line of the function, where the register
/// holds something else. Rust's `replace` goes by flat index: one store, in its place.
fn blocks_of_items(lf: &LFunction) -> Vec<usize> {
    let last_blank = lf.blocks.iter().rposition(|b| b.items.iter().any(is_blank));
    let mut out = Vec::new();
    for (bi, b) in lf.blocks.iter().enumerate() {
        out.extend(b.items.iter().map(|it| if is_blank(it) { last_blank.unwrap_or(bi) } else { bi }));
    }
    out
}

/// The members of group `gi` by name: the same in every round (Java's `key`).
fn member_key(an: &Analysis, gi: usize) -> Vec<(String, bool)> {
    let mut k: Vec<(String, bool)> = an.groups[gi].members.iter()
        .map(|p| an.place_info.get(p.key.0).cloned().unwrap_or_else(|| (format!("#{}", p.key.0), p.incoming)))
        .collect();
    k.sort();
    k
}

/// Whether `it` is half of a φ copy: the `lda` / `sta` pair `Selection::copy` writes where Java
/// has one `LCopy` item. The pair is judged and replaced as one, and what looks at instructions
/// only (Java's `LBlock.instrs()`) passes over it.
fn is_copy(it: &LItem) -> bool {
    matches!(it, LItem::Instr(i) if i.from_copy && i.m16)
}

/// The code without its φ copies, the blocks as they are (Java's `LBlock.instrs()`).
fn without_copies(lf: &LFunction) -> LFunction {
    let mut out = lf.clone();
    for b in &mut out.blocks {
        b.items.retain(|it| !is_copy(it));
    }
    out
}

/// Gives the blocks of the code as it is now the weights and loops of the blocks they came from.
/// `origin`: the former block of every item of `lf`, by its flat index now.
fn follow(
    lf: &LFunction,
    origin: &[usize],
    weights: &mut HashMap<usize, f64>,
    loops: &mut [HashSet<usize>],
) {
    let mut was: HashMap<usize, usize> = HashMap::new();
    let mut flat = 0usize;
    for (bi, b) in lf.blocks.iter().enumerate() {
        if !b.items.is_empty() {
            was.insert(bi, origin[flat]);
        }
        flat += b.items.len();
    }
    let mut new_weights: HashMap<usize, f64> = HashMap::new();
    for (&b, &old) in &was {
        if let Some(&w) = weights.get(&old) {
            new_weights.insert(b, w);
        }
    }
    *weights = new_weights;
    for k in 0..loops.len() {
        let old_loop = loops[k].clone();
        let mut new_loop: HashSet<usize> = HashSet::new();
        for (&b, &old) in &was {
            if old_loop.contains(&old) {
                new_loop.insert(b);
            }
        }
        loops[k] = new_loop;
    }
}

/// The groups each block's items name (by rep index). Matches Java's `named`.
fn named_groups(lf: &LFunction, an: &Analysis) -> HashMap<usize, HashSet<usize>> {
    let mut out: HashMap<usize, HashSet<usize>> = HashMap::new();
    for (bi, b) in lf.blocks.iter().enumerate() {
        let mut s: HashSet<usize> = HashSet::new();
        for it in &b.items {
            match it {
                LItem::Instr(i) => {
                    if let Some((gi, _)) = place_at(an, i) {
                        s.insert(crate::backend::place_colouring::rep(&an.groups, gi));
                    }
                }
                LItem::Mark(m) => s.extend(marked_groups(an, m)),
                _ => {}
            }
        }
        out.insert(bi, s);
    }
    out
}

/// The `(group, word)` an instruction's operand names, if it is a frame place `Analysis` knows,
/// by the instruction's [`crate::lir::Owner`]. Before the colouring, places of different values
/// can have the same operand text, so the text says nothing. Only a hand-built analysis without
/// `place_info` (the unit tests) is asked by text.
fn place_at(an: &Analysis, i: &LInstr) -> Option<(usize, i32)> {
    if an.place_info.is_empty() {
        return an.place_at_op.get(i.operand.as_deref()?).copied();
    }
    owner_group(an, i.owner.as_ref())
}

/// The groups (by rep index) a mark names.
fn marked_groups<'a>(an: &'a Analysis, m: &'a LMark) -> impl Iterator<Item = usize> + 'a {
    m.copies.iter()
        .flat_map(|c| [&c.to, &c.from])
        .filter_map(|o| owner_group(an, Some(o)))
        .map(|(gi, _)| crate::backend::place_colouring::rep(&an.groups, gi))
}

/// The bytes any item in the function reads (matches Java's `readUnits`).
fn read_units(an: &Analysis) -> BitSet {
    let mut read = BitSet::new();
    for a in an.access.values() {
        for &u in &a.reads {
            read.set(u);
        }
    }
    read
}

/// Loads of A that `RedundantLoads` will take anyway (A holds what they load on every way in).
/// Matches Java's `freeLoads`, which passes over the φ copies: `code` is `lf` without them.
/// Returns a set of flat item indices of `lf`.
fn free_loads(lf: &LFunction, code: &LFunction) -> HashSet<usize> {
    let mut out: HashSet<usize> = HashSet::new();
    let entries = reg_contents::entries(code);
    let mut flat = 0usize;
    for (bi, b) in lf.blocks.iter().enumerate() {
        let mut st_opt = entries.get(&bi).cloned();
        for it in &b.items {
            if let (LItem::Instr(i), false) = (it, is_copy(it)) {
                if let Some(st) = &st_opt {
                    if i.mnemonic == "lda" && i.m16 {
                        if let Some(op) = i.op() {
                            if st.a.contains(&op) {
                                out.insert(flat);
                            }
                        }
                    }
                    st_opt = Some(reg_contents::after(i, st));
                }
            }
            flat += 1;
        }
    }
    out
}

/// Flag state at the end of each block (bit mask, `N | Z | C | V`).
fn flags_live_out(lf: &LFunction, shape: ReturnShape) -> HashMap<usize, u32> {
    redundant_loads::RedundantLoads::new(shape.returns_a).flags_live_out(lf)
}

/// Whether A is read at the end of each block before it is written.
fn a_live_out(lf: &LFunction, shape: ReturnShape) -> HashMap<usize, bool> {
    // Mirrors Java's `aLiveOut`: a standalone backward dataflow on A, honouring the function's
    // result-in-A convention (so `RTL`/`RTS` "reads A" exactly when the function returns a value
    // in A). The Java version is the same as `RedundantLoads.aLiveOut`, kept local for clarity.
    use std::collections::VecDeque;
    let succ = lf.successors();
    let preds = redundant_loads::predecessors(lf);
    let mut in_: HashMap<usize, bool> = HashMap::new();
    let mut out: HashMap<usize, bool> = HashMap::new();
    let mut work: VecDeque<usize> = (0..lf.blocks.len()).rev().collect();
    while let Some(bi) = work.pop_front() {
        let mut live = false;
        for &s in &succ[bi] {
            live |= *in_.get(&s).unwrap_or(&false);
        }
        out.insert(bi, live);
        for i in lf.blocks[bi].instrs().into_iter().rev() {
            if writes_a(i) { live = false; }
            if reads_a(i, shape) { live = true; }
        }
        if in_.get(&bi).copied() != Some(live) {
            in_.insert(bi, live);
            for &p in preds.get(&bi).unwrap_or(&vec![]) {
                if !work.contains(&p) {
                    work.push_back(p);
                }
            }
        }
    }
    out
}

/// Whether register `r` is read at the end of each block before it is written.
fn register_live_out(lf: &LFunction, r: Reg, shape: ReturnShape) -> HashMap<usize, bool> {
    use std::collections::VecDeque;
    let succ = lf.successors();
    let preds = redundant_loads::predecessors(lf);
    let mut in_: HashMap<usize, bool> = HashMap::new();
    let mut out: HashMap<usize, bool> = HashMap::new();
    let mut work: VecDeque<usize> = (0..lf.blocks.len()).rev().collect();
    while let Some(bi) = work.pop_front() {
        let mut live = false;
        for &s in &succ[bi] {
            live |= *in_.get(&s).unwrap_or(&false);
        }
        out.insert(bi, live);
        for i in lf.blocks[bi].instrs().into_iter().rev() {
            if writes(i, r, shape) { live = false; }
            if reads(i, r, shape) { live = true; }
        }
        if in_.get(&bi).copied() != Some(live) {
            in_.insert(bi, live);
            for &p in preds.get(&bi).unwrap_or(&vec![]) {
                if !work.contains(&p) {
                    work.push_back(p);
                }
            }
        }
    }
    out
}

/// Whether register `r` is read at the start of `b` before it is written.
fn live_at_start(b: &LBlock, live_out: bool, r: Reg, shape: ReturnShape) -> bool {
    let mut live = live_out;
    let code = b.instrs();
    for i in code.into_iter().rev() {
        if writes(i, r, shape) { live = false; }
        if reads(i, r, shape) { live = true; }
    }
    live
}

/// The flags read at the start of `b` before they are written.
fn flags_at_start(b: &LBlock, live_out: u32, shape: ReturnShape) -> u32 {
    let mut live = live_out;
    let code = b.instrs();
    for i in code.into_iter().rev().filter(|i| !(i.from_copy && i.m16)) {
        live = (live & !flag_writes(i)) | flag_reads(i, shape.returns_a);
    }
    live
}

/// Whether every member of group `g` passes the tracked predicate. Uses
/// `Analysis.place_info` to recover the real `(key, incoming)` pair for each member.
/// Falls back to a dummy Owner with empty key for hand-built test analyses whose
/// `place_info` is empty — the test closure can still accept/reject based on that.
fn all_tracked(g: &Group, tracked: &dyn Fn(&Owner) -> bool, an: &Analysis) -> bool {
    for p in &g.members {
        let o = if an.place_info.is_empty() {
            Owner { key: String::new(), incoming: false, word: 0 }
        } else {
            let idx = p.key.0;
            let (key, incoming) = &an.place_info[idx];
            Owner { key: key.clone(), incoming: *incoming, word: 0 }
        };
        if !tracked(&o) {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------- apply

/// Rewrites `lf` with `replace`: every flat item index in the map is replaced by the vec of new
/// items; anything missing stays. Matches Java's `apply` (TRANSFERS de-duplication). `block_of`:
/// the block of every item before; returns the same for the items as they are now.
fn apply(lf: &mut LFunction, replace: &HashMap<usize, Vec<LItem>>, block_of: &[usize]) -> Vec<usize> {
    let items = lf.items();
    let mut out: Vec<LItem> = Vec::with_capacity(items.len());
    let mut origin: Vec<usize> = Vec::with_capacity(items.len());
    for (k, it) in items.into_iter().enumerate() {
        let new_items = replace.get(&k).cloned().unwrap_or_else(|| vec![it]);
        for n in new_items {
            // TAX right after TAX (two stores of the same place, now one register): one is enough
            if let (LItem::Instr(ni), Some(LItem::Instr(p))) = (&n, last_instr(&out)) {
                if TRANSFERS.contains(&ni.mnemonic.as_str()) && p.mnemonic == ni.mnemonic && p.m16 == ni.m16 {
                    continue;
                }
            }
            out.push(n);
            origin.push(block_of[k]);
        }
    }
    lf.rebuild(out);
    origin
}

const TRANSFERS: &[&str] = &["tax", "tay", "txa", "tya"];

/// The last instruction in `out`, or `None` if a label, a φ copy, a mark or nothing comes after it.
/// Matches Java's `last` in `apply`.
fn last_instr(out: &[LItem]) -> Option<&LItem> {
    for it in out.iter().rev() {
        match it {
            LItem::Instr(_) if is_copy(it) => return None,
            LItem::Instr(_) => return Some(it),
            LItem::Label(_) | LItem::Mark(_) => return None,
            _ => continue,
        }
    }
    None
}

// ---------------------------------------------------------------- drop_flag_transfers

/// Takes out a `TXA` or `TYA` that only sets N and Z for a branch where they describe that
/// register on every way in already, A not read afterwards and the carry untouched by both.
/// Returns whether any went. Matches Java's `dropFlagTransfers`.
pub fn drop_flag_transfers(lf: &mut LFunction, shape: ReturnShape) -> bool {
    let preds = redundant_loads::predecessors(lf);
    let mut out: HashMap<usize, i32> = HashMap::new();
    let mut changed = true;
    while changed {
        changed = false;
        for bi in 0..lf.blocks.len() {
            let mut st = entry(bi, lf, &preds, &out);
            for it in &lf.blocks[bi].items {
                if let LItem::Instr(i) = it {
                    // (a φ copy: what it leaves in N and Z is not known here)
                    st = if is_copy(it) { 0 } else { nz_after(i, st) };
                }
            }
            if out.get(&bi).copied() != Some(st) {
                out.insert(bi, st);
                changed = true;
            }
        }
    }

    let a_live = a_live_out(lf, shape);
    let mut any = false;
    for bi in 0..lf.blocks.len() {
        let items = lf.blocks[bi].items.clone();
        // A read after each instruction, backwards.
        let mut a_after: Vec<bool> = vec![false; items.len()];
        let mut live = *a_live.get(&bi).unwrap_or(&true);
        for k in (0..items.len()).rev() {
            a_after[k] = live;
            if is_copy(&items[k]) { continue; }
            if let LItem::Instr(i) = &items[k] {
                if writes_a(i) { live = false; }
                if reads_a(i, shape) { live = true; }
            }
        }
        let mut st = entry(bi, lf, &preds, &out);
        let mut keep: Vec<bool> = vec![true; items.len()];
        let mut k = 0usize;
        while k < items.len() {
            if is_copy(&items[k]) {
                st = 0;
                k += 1;
                continue;
            }
            if let LItem::Instr(i) = &items[k] {
                let described = match i.mnemonic.as_str() {
                    "txa" => NZ_X,
                    "tya" => NZ_Y,
                    _ => 0,
                };
                if described != 0 && (st & described) != 0 && !a_after[k] && i.m16 && i.x16 {
                    keep[k] = false;
                    any = true;
                    k += 1;
                    continue;
                }
                st = nz_after(i, st);
            }
            k += 1;
        }
        if keep.iter().any(|&kk| !kk) {
            let new: Vec<LItem> = items.into_iter().enumerate().filter(|(j, _)| keep[*j]).map(|(_, it)| it).collect();
            lf.blocks[bi].items = new;
        }
    }
    if any {
        let flat = lf.items();
        lf.rebuild(flat);
    }
    any
}

/// Which registers' values N and Z describe after `i`, given before. Matches Java's `nzAfter`.
fn nz_after(i: &LInstr, before: i32) -> i32 {
    let m = i.mnemonic.as_str();
    if (flag_writes(i) & (N | Z)) == 0 {
        let a = writes_a(i)
            || reads_a(i, ReturnShape { returns_a: false, returns_x: false }) && m != "sta" && m != "pha"
                && !m.starts_with('t') && m != "cmp";
        let mut out = before;
        if writes(i, Reg::X, ReturnShape::default()) { out &= !NZ_X; }
        if writes(i, Reg::Y, ReturnShape::default()) { out &= !NZ_Y; }
        if a || m == "rep" || m == "sep" { out &= !NZ_A; }
        return if m == "rep" || m == "sep" { 0 } else { out };
    }
    if !i.m16 || !i.x16 {
        return 0;
    }
    match m {
        "txa" | "tax" => NZ_A | NZ_X,
        "tya" | "tay" => NZ_A | NZ_Y,
        "ldx" | "inx" | "dex" | "plx" | "tyx" => NZ_X,
        "ldy" | "iny" | "dey" | "ply" | "txy" => NZ_Y,
        "lda" | "and" | "ora" | "eor" | "adc" | "sbc" | "pla" | "xba" => NZ_A,
        "asl" | "lsr" | "rol" | "ror" | "inc" | "dec" => match i.op() {
            None | Some(LOperand::Acc(_)) => NZ_A,
            _ => 0,
        },
        _ => 0,
    }
}

/// What N and Z describe where `b` starts: on every way in (nothing for the first block).
fn entry(
    bi: usize,
    _lf: &LFunction,
    preds: &HashMap<usize, Vec<usize>>,
    out: &HashMap<usize, i32>,
) -> i32 {
    if bi == 0 {
        return 0;
    }
    let mut st = NZ_A | NZ_X | NZ_Y;
    let in_ = preds.get(&bi).cloned().unwrap_or_default();
    if in_.is_empty() {
        return 0;
    }
    for p in in_ {
        st &= out.get(&p).copied().unwrap_or(NZ_A | NZ_X | NZ_Y);
    }
    st
}

// ---------------------------------------------------------------- parts (per loop)

/// The parts of a loop where group `gi` may take register `r`, without the loop's blocks that
/// use `r` for something else (an instruction that writes r and does not name g, or r read at
/// the block's start): all such blocks out, plus a "hot" subset of those that run at least a
/// quarter as often as the loop's heaviest block. Empty where nothing would go. Matches Java's
/// `RegisterChoice.parts`.
#[allow(clippy::too_many_arguments)]
fn parts(
    lf: &LFunction,
    an: &Analysis,
    round: &Round,
    gi: usize,
    r: Reg,
    weights: &HashMap<usize, f64>,
    loop_set: &HashSet<usize>,
    shape: ReturnShape,
) -> Vec<HashSet<usize>> {
    let mut free: HashSet<usize> = HashSet::new();
    let mut most: f64 = 0.0;
    for &bi in loop_set {
        let w = weights.get(&bi).copied().unwrap_or(1.0);
        if w > most { most = w; }
        let mut other = live_at_start(
            &lf.blocks[bi],
            round.r_live_out.get(&bi).copied().unwrap_or(false),
            r,
            shape,
        );
        for it in &lf.blocks[bi].items {
            if let LItem::Instr(i) = it {
                if writes(i, r, shape) && !touches(an, gi, it) {
                    other = true;
                    break;
                }
            }
        }
        if !other {
            free.insert(bi);
        }
    }
    let mut out: Vec<HashSet<usize>> = Vec::new();
    if free.is_empty() || free.len() == loop_set.len() {
        return out;
    }
    let mut hot: HashSet<usize> = HashSet::new();
    for &b in &free {
        if weights.get(&b).copied().unwrap_or(1.0) * 4.0 >= most {
            hot.insert(b);
        }
    }
    out.push(free.clone());
    if !hot.is_empty() && hot.len() < free.len() {
        out.push(hot);
    }
    out
}

// ---------------------------------------------------------------- plan (per group, per reg)

#[allow(clippy::too_many_arguments)]
fn plan(
    lf: &LFunction,
    an: &Analysis,
    round: &Round,
    gi: usize,
    r: Reg,
    weights: &HashMap<usize, f64>,
    only: Option<&HashSet<usize>>,
    part: bool,
    shape: ReturnShape,
) -> Option<Plan> {
    // The byte units that are g (and the coalesced groups whose rep is g).
    let mut units = BitSet::new();
    for u in 0..an.by_unit.len() {
        if an.by_unit[u] == 0 && !has_group(an, 0, u) { continue; }
        let gu = crate::backend::place_colouring::rep(&an.groups, an.by_unit[u]);
        if gu == gi {
            units.set(u);
        }
    }
    if !units.intersects(&round.read) {
        return None;
    }

    let successors_all = lf.successors();
    let mut replace: HashMap<usize, Vec<LItem>> = HashMap::new();
    let mut region = BitSet::new();
    let mut benefit: f64 = 0.0;
    let mut reads_count = 0usize;

    let mut flat_base = 0usize;
    for (bi, b) in lf.blocks.iter().enumerate() {
        let block_items_count = b.items.len();
        let block_flat_start = flat_base;
        flat_base += block_items_count;

        if only.map(|s| !s.contains(&bi)).unwrap_or(false) {
            continue; // in the place outside the loop
        }

        let mut live = an.live_out(&successors_all[bi]);
        let has_named = round.named.get(&bi).map(|s| s.contains(&gi)).unwrap_or(false);
        if !live.intersects(&units) && !has_named {
            continue;
        }

        let mut flags = round.flags_out.get(&bi).copied().unwrap_or(0);
        let mut r_live = round.r_live_out.get(&bi).copied().unwrap_or(false);
        let mut a_live = round.a_live_out.get(&bi).copied().unwrap_or(true);
        let w = weights.get(&bi).copied().unwrap_or(1.0);
        let items = b.items.clone();
        let mut a_live_after: HashMap<usize, bool> = HashMap::new();
        let mut done: HashSet<usize> = HashSet::new();

        for k in (0..items.len()).rev() {
            let flat_k = block_flat_start + k;
            let it = &items[k];
            if is_copy(it) && k > 0 && matches!(it, LItem::Instr(i) if i.mnemonic == "sta") {
                // a φ copy, `lda from` at k - 1 and `sta to` here, as one item (Java's LCopy)
                let (to, from) = (touches(an, gi, it), touches(an, gi, &items[k - 1]));
                if live.intersects(&units) || to || from {
                    region.set(round.position[flat_k]);
                }
                if to || from {
                    let (LItem::Instr(st), LItem::Instr(ld)) = (it, &items[k - 1]) else { unreachable!() };
                    if to && !from && ((flags & (N | Z)) != 0 || r_live) {
                        return None; // LDX writes flags that are read, or r holds something else read later
                    }
                    let (new, before) = match (to, from) {
                        (true, true) => (vec![], 0),
                        (true, false) => (vec![with_op_of(r.load(), ld, None)], cycles_of(ld) + cycles_of(st)),
                        _ => (vec![with_op_of(r.store(), st, None)], cycles_of(ld) + cycles_of(st)),
                    };
                    let new: Vec<LItem> = new.into_iter().map(LItem::Instr).collect();
                    benefit += w * (before as f64 - cycles_of_list(&new) as f64);
                    if from {
                        reads_count += 1;
                    }
                    replace.insert(flat_k - 1, new);
                    replace.insert(flat_k, vec![]);
                }
                for x in [flat_k, flat_k - 1] {
                    if let Some(acc) = an.access.get(&x) {
                        for &u in &acc.writes { live.clear(u); }
                        for &u in &acc.reads { live.set(u); }
                    }
                }
                a_live = false; // LDA, STA (or nothing): A is written before it is read
                continue;
            }
            if is_copy(it) {
                continue; // the copy's load: done with its store
            }
            a_live_after.insert(k, a_live);
            let g_live_after = live.intersects(&units);
            let named = touches(an, gi, it);
            if g_live_after || named {
                region.set(round.position[flat_k]);
            }

            // Compute "fused" opportunity (step / compare / load-form).
            let fused_opt = if named && !done.contains(&k) {
                fused(an, gi, r, &items, k, &a_live_after, flags, &round.free, block_flat_start)
            } else {
                None
            };

            if let Some(fused_cycles) = fused_opt {
                if r_live && is_step(&items, k) {
                    return None;
                }
                let affected = fused_replace(an, gi, r, &items, k, &mut replace, &mut done, block_flat_start);
                for x in &affected {
                    region.set(round.position[block_flat_start + *x]);
                }
                benefit += w * fused_cycles;
                // the "load" that counts as a read: LDA (of the CPX form) or the LDA of step
                let load_idx = match it {
                    LItem::Instr(i) if i.mnemonic == "lda" => Some(k),
                    _ => step_form(an, gi, &items, k).map(|f| f[0]),
                };
                if let Some(li) = load_idx {
                    if !round.free.contains(&(block_flat_start + li)) {
                        reads_count += 1;
                    }
                }
            } else if named && done.contains(&k) {
                // replaced with the instruction after it
            } else if named
                && r == Reg::Y
                && matches!(it, LItem::Instr(_))
                && if let LItem::Instr(ld) = it { plain_of(an, gi, ld, "ldx") } else { false }
                && y_indexed(an, &units, &replace, &items, k, round.other_live_out.get(&bi).copied().unwrap_or(true), block_flat_start).is_some()
            {
                let uses = y_indexed(an, &units, &replace, &items, k, round.other_live_out.get(&bi).copied().unwrap_or(true), block_flat_start).unwrap();
                for &u in &uses {
                    if let LItem::Instr(use_i) = &items[u] {
                        if let Some(LOperand::Mem(m)) = use_i.op() {
                            let new_mem = Mem {
                                width: m.width,
                                base: m.base.clone(),
                                offset: m.offset,
                                index: crate::lir::Index::Y,
                                indirect: false,
                                owner: m.owner.clone(),
                            };
                            let replaced = use_i.with_op(&LOperand::Mem(new_mem));
                            replace.insert(block_flat_start + u, vec![LItem::Instr(replaced)]);
                        }
                    }
                }
                for j in k..=*uses.last().unwrap() {
                    region.set(round.position[block_flat_start + j]);
                }
                replace.insert(flat_k, vec![]);
                let ldx_cycles = if let LItem::Instr(ldx_i) = it { cycles_of(ldx_i) } else { 0 };
                benefit += w * (if round.free.contains(&flat_k) { 0 } else { ldx_cycles } as f64);
                reads_count += 1;
            } else if named {
                let nz = (flags & (N | Z)) != 0;
                let rp = if let LItem::Instr(i) = it {
                    if i.mnemonic == "lda" && i.m16 && !nz && a_holds(an, gi, &items, k, false) {
                        Some(Replacement { items: vec![], before: 0, flags_changed: false, writes_reg: false })
                    } else {
                        replacement(an, gi, r, it, shape)
                    }
                } else {
                    replacement(an, gi, r, it, shape)
                };
                let mut rp = rp;
                let load_idx = if rp.is_none() { swappable(an, gi, &items, k) } else { -1i32 };
                if load_idx >= 0 {
                    if let (LItem::Instr(op_i), LItem::Instr(q_i)) = (&items[k], &items[load_idx as usize]) {
                        let transfer = LInstr::new_full(r.to_a(), None, q_i.comment.clone(), true, true, false);
                        let before = cycles_of(q_i) + cycles_of(op_i) - cycles_of(&transfer);
                        let swapped = with_op_of(&op_i.mnemonic, q_i, op_i.comment.clone());
                        replace.insert(block_flat_start + load_idx as usize, vec![LItem::Instr(transfer.clone())]);
                        rp = Some(Replacement {
                            items: vec![LItem::Instr(swapped)],
                            before,
                            flags_changed: false,
                            writes_reg: false,
                        });
                    }
                }
                let Some(mut rp) = rp else { return None; };
                if rp.flags_changed && (flags & (N | Z)) != 0 {
                    match keep_flags(rp.clone(), r, &items, k, flags) {
                        Some(r2) => rp = r2,
                        None => return None,
                    }
                }
                if rp.writes_reg && r_live {
                    return None;
                }
                replace.insert(flat_k, rp.items.clone());
                let free = round.free.contains(&flat_k);
                let before = if free {
                    if nz { 3 } else { 0 }
                } else {
                    rp.before
                };
                benefit += w * (before as f64 - cycles_of_list(&rp.items) as f64);
                if !free {
                    if let Some(acc) = an.access.get(&flat_k) {
                        if acc.reads.iter().any(|&u| units.get(u)) {
                            reads_count += 1;
                        }
                    }
                }
            } else if let LItem::Instr(i) = it {
                if writes(i, r, shape) && g_live_after {
                    return None;
                }
            }

            // Update liveness, flags, register-livenesses, A-liveness backward.
            if let Some(acc) = an.access.get(&flat_k) {
                for &u in &acc.writes { live.clear(u); }
                for &u in &acc.reads { live.set(u); }
            }
            if let LItem::Instr(i) = it {
                flags = (flags & !flag_writes(i)) | flag_reads(i, shape.returns_a);
                if writes(i, r, shape) { r_live = false; }
                if reads(i, r, shape) { r_live = true; }
                if writes_a(i) { a_live = false; }
                if reads_a(i, shape) { a_live = true; }
            }
        }
    }

    if reads_count == 0 {
        return None;
    }
    if only.is_some() {
        let edges = if part {
            part_edges(lf, an, round, gi, r, weights, only.unwrap(), &units, &mut replace, &mut region, shape)
        } else {
            loop_edges(lf, an, round, gi, r, weights, only.unwrap(), &units, &mut replace, &mut region, shape)
        };
        let Some(edges) = edges else { return None; };
        benefit -= edges;
    }
    Some(Plan { group: gi, reg: r, replace, benefit, region })
}

// Workaround: Analysis.by_unit uses 0 as a sentinel; distinguish between "byte 0 of group 0" and
// "no group". For simplicity we treat `by_unit[u] == 0 && u >= groups[0].first + groups[0].bytes`
// as "no group". This matches Java's `byUnit` list where null means empty.
fn has_group(an: &Analysis, _gi: usize, u: usize) -> bool {
    for g in &an.groups {
        let f = g.first;
        if u >= f && u < f + g.bytes as usize {
            return true;
        }
    }
    false
}

// ---------------------------------------------------------------- touches / owner

/// Whether item `it` names a place of group `gi` (by rep).
fn touches(an: &Analysis, gi: usize, it: &LItem) -> bool {
    match it {
        LItem::Instr(i) => place_at(an, i)
            .is_some_and(|(og, _)| crate::backend::place_colouring::rep(&an.groups, og) == gi),
        LItem::Mark(m) => marked_groups(an, m).any(|g| g == gi),
        _ => false,
    }
}

// ---------------------------------------------------------------- comparable / plain_of

fn comparable(op: Option<&LOperand>) -> bool {
    match op {
        Some(LOperand::Imm(_)) => true,
        Some(LOperand::Mem(m)) if m.index == crate::lir::Index::None && !m.indirect && m.width != crate::lir::Width::Long => true,
        _ => false,
    }
}

fn plain_of(an: &Analysis, gi: usize, i: &LInstr, mnemonic: &str) -> bool {
    if i.mnemonic != mnemonic || !i.m16 || !i.x16 || i.from_copy {
        return false;
    }
    let Some((og, word)) = place_at(an, i) else { return false; };
    if crate::backend::place_colouring::rep(&an.groups, og) != gi || word != 0 {
        return false;
    }
    match i.op() {
        Some(LOperand::Mem(m)) if m.index == crate::lir::Index::None && !m.indirect => true,
        _ => false,
    }
}

// ---------------------------------------------------------------- step / step_form / load_form

fn step(i: &LInstr, carry: &LInstr) -> i32 {
    let imm = match i.op() {
        Some(LOperand::Imm(k)) => k,
        _ => return 0,
    };
    let Some(v) = imm.value() else { return 0; };
    if !i.m16 { return 0; }
    if i.mnemonic == "adc" && carry.mnemonic == "clc" && v >= 0xFFFD {
        return (v as i32) - 0x10000;
    }
    if !(1..=3).contains(&v) {
        return 0;
    }
    if i.mnemonic == "adc" && carry.mnemonic == "clc" {
        return v as i32;
    }
    if i.mnemonic == "sbc" && carry.mnemonic == "sec" {
        return -(v as i32);
    }
    0
}

fn prev_instr(items: &[LItem], k: usize) -> i32 {
    for j in (0..k).rev() {
        match &items[j] {
            it if is_copy(it) => return -1,
            LItem::Mark(_) => return -1,
            LItem::Instr(_) => return j as i32,
            _ => continue,
        }
    }
    -1
}

fn next_instr(items: &[LItem], k: usize) -> i32 {
    for j in (k + 1)..items.len() {
        match &items[j] {
            it if is_copy(it) => return -1,
            LItem::Mark(_) => return -1,
            LItem::Instr(_) => return j as i32,
            _ => continue,
        }
    }
    -1
}

fn step_form(an: &Analysis, gi: usize, items: &[LItem], k: usize) -> Option<Vec<usize>> {
    let mut stores: Vec<usize> = Vec::new();
    let mut j = k as i32;
    while j >= 0 {
        if let LItem::Instr(st) = &items[j as usize] {
            if plain_of(an, gi, st, "sta") {
                stores.insert(0, j as usize);
                j = prev_instr(items, j as usize);
                continue;
            }
        }
        break;
    }
    if stores.is_empty() {
        return None;
    }
    let a = j;
    let c = if a < 0 { -1 } else { prev_instr(items, a as usize) };
    let l = if c < 0 { -1 } else { prev_instr(items, c as usize) };
    let (l, c) = if c >= 0 {
        if let LItem::Instr(first) = &items[c as usize] {
            if first.mnemonic == "lda" && l >= 0 {
                (c, l)  // CLC / LDA p / ADC #c: swap so (l, c) match the invariant
            } else {
                (l, c)
            }
        } else {
            (l, c)
        }
    } else {
        (l, c)
    };
    if l < 0 { return None; }
    let load = match &items[l as usize] {
        LItem::Instr(ldi) => ldi.clone(),
        _ => return None,
    };
    if !plain_of(an, gi, &load, "lda") {
        return None;
    }
    let (a_i, c_i) = match (&items[a as usize], &items[c as usize]) {
        (LItem::Instr(a_i), LItem::Instr(c_i)) => (a_i.clone(), c_i.clone()),
        _ => return None,
    };
    if step(&a_i, &c_i) == 0 {
        return None;
    }
    let mut form = vec![l as usize, c as usize, a as usize];
    form.extend(stores);
    Some(form)
}

fn load_form(an: &Analysis, gi: usize, items: &[LItem], k: usize) -> Option<Vec<usize>> {
    let mut stores: Vec<usize> = Vec::new();
    let mut j = k as i32;
    while j >= 0 {
        if let LItem::Instr(st) = &items[j as usize] {
            if plain_of(an, gi, st, "sta") {
                stores.insert(0, j as usize);
                j = prev_instr(items, j as usize);
                continue;
            }
        }
        break;
    }
    if stores.is_empty() || j < 0 {
        return None;
    }
    let q = match &items[j as usize] {
        LItem::Instr(q) => q.clone(),
        _ => return None,
    };
    if q.mnemonic != "lda" || !q.m16 || touches(an, gi, &items[j as usize]) {
        return None;
    }
    let qop = q.op();
    if !comparable(qop.as_ref()) {
        return None;
    }
    let mut form = vec![j as usize];
    form.extend(stores);
    Some(form)
}

fn is_step(items: &[LItem], k: usize) -> bool {
    matches!(&items[k], LItem::Instr(i) if i.mnemonic == "sta")
}

// ---------------------------------------------------------------- a_holds

fn a_holds(an: &Analysis, gi: usize, items: &[LItem], k: usize, estimate: bool) -> bool {
    for j in (0..k).rev() {
        let LItem::Instr(i) = &items[j] else { continue; };
        if is_copy(&items[j]) { return false; }
        let mine = touches(an, gi, &items[j])
            && place_at(an, i).map(|(_, w)| w == 0).unwrap_or(false)
            && match i.op() {
                Some(LOperand::Mem(m)) => m.index == crate::lir::Index::None && !m.indirect,
                _ => false,
            };
        match i.mnemonic.as_str() {
            "lda" => {
                let n = next_instr(items, j);
                let cmp_after = if n >= 0 {
                    match &items[n as usize] {
                        LItem::Instr(c) => c.mnemonic == "cmp",
                        _ => false,
                    }
                } else { false };
                return mine && i.m16 && !cmp_after;
            }
            "sta" => {
                let bad = if estimate { false } else {
                    step_form(an, gi, items, j).is_some() || load_form(an, gi, items, j).is_some()
                };
                return mine && i.m16 && !bad;
            }
            "stz" | "inc" | "dec" | "stx" | "sty" => {
                if mine { return false; }
            }
            "ldx" | "ldy" | "cpx" | "cpy" | "cmp" | "clc" | "sec" | "inx" | "dex" | "iny" | "dey"
            | "tax" | "tay" | "txy" | "tyx" | "nop" => {}
            _ => return false,
        }
    }
    false
}

// ---------------------------------------------------------------- swappable

fn swappable(an: &Analysis, gi: usize, items: &[LItem], k: usize) -> i32 {
    let LItem::Instr(op) = &items[k] else { return -1; };
    if !matches!(op.mnemonic.as_str(), "adc" | "and" | "ora" | "eor") || !op.m16 {
        return -1;
    }
    let mop = match op.op() {
        Some(LOperand::Mem(m)) => m,
        _ => return -1,
    };
    if mop.index != crate::lir::Index::None || mop.indirect {
        return -1;
    }
    // operand must be word 0 of this group
    let Some((og, word)) = place_at(an, op) else { return -1; };
    if crate::backend::place_colouring::rep(&an.groups, og) != gi || word != 0 {
        return -1;
    }
    for j in (0..k).rev() {
        let LItem::Instr(i) = &items[j] else { continue; };
        if i.mnemonic == "clc" || i.mnemonic == "sec" || is_copy(&items[j]) { continue; }
        if i.mnemonic == "lda" && i.m16 {
            if let Some(iop) = i.op() {
                if !touches(an, gi, &items[j]) {
                    if let LOperand::Mem(q) = &iop {
                        if q.indirect { return -1; }
                    }
                    if !a_holds(an, gi, items, j, true) {
                        return j as i32;
                    }
                }
            }
        }
        return -1;
    }
    -1
}

// ---------------------------------------------------------------- new instructions

/// `mnemonic` (16 bits) with the operand of `old`, and its owner: later rounds and the colouring
/// find the place by the owner.
fn with_op_of(mnemonic: &str, old: &LInstr, comment: Option<String>) -> LInstr {
    LInstr::new_full(mnemonic, old.operand.clone(), comment, true, true, false).with_owner(old.owner.clone())
}

/// `mnemonic` (16 bits) on a frame place, with the place's owner.
fn on_place(mnemonic: &str, place: &Mem) -> LInstr {
    LInstr::new_full(mnemonic, Some(place.text()), None, true, true, false).with_owner(place.owner.clone())
}

// ---------------------------------------------------------------- replacement / keep_flags

fn replacement(an: &Analysis, gi: usize, r: Reg, it: &LItem, _shape: ReturnShape) -> Option<Replacement> {
    if let LItem::Mark(_) = it {
        // a copy without code inside the group (both sides are g: marks merge their places)
        return Some(Replacement { items: vec![], before: 0, flags_changed: false, writes_reg: false });
    }
    let LItem::Instr(i) = it else { return None; };
    let m = match i.op() {
        Some(LOperand::Mem(m)) => m,
        _ => return None,
    };
    if m.index != crate::lir::Index::None || m.indirect || !i.x16 {
        return None;
    }
    // Must be word 0 of the group (Java checks `owner.word() == 0`).
    let Some((og, word)) = place_at(an, i) else { return None; };
    if crate::backend::place_colouring::rep(&an.groups, og) != gi || word != 0 {
        return None;
    }
    let before = cycles_of(i);
    let mn = i.mnemonic.as_str();
    if mn == r.load() {
        return Some(Replacement { items: vec![], before, flags_changed: true, writes_reg: false });
    }
    if mn == r.other().load() {
        return Some(one(r.to_other(), i, before, false, false));
    }
    if mn == r.store() {
        return Some(Replacement { items: vec![], before, flags_changed: false, writes_reg: false });
    }
    if mn == r.other().store() {
        return Some(one(r.other().to_other(), i, before, true, true));
    }
    if !i.m16 {
        return None;
    }
    match mn {
        "lda" => Some(one(r.to_a(), i, before, false, false)),
        "sta" => Some(one(r.from_a(), i, before, true, true)),
        "stz" => {
            let ld = LInstr::new_full(r.load(), Some("#$0000".to_string()), None, true, true, false);
            Some(Replacement { items: vec![LItem::Instr(ld)], before, flags_changed: true, writes_reg: true })
        }
        "inc" => Some(one(r.inc(), i, before, false, true)),
        "dec" => Some(one(r.dec(), i, before, false, true)),
        _ => None,
    }
}

fn one(mn: &str, old: &LInstr, before: u32, flags_changed: bool, writes_reg: bool) -> Replacement {
    let new = LInstr::new_full(mn, None, old.comment.clone(), old.m16, old.x16, false);
    Replacement { items: vec![LItem::Instr(new)], before, flags_changed, writes_reg }
}

fn keep_flags(rp: Replacement, r: Reg, items: &[LItem], k: usize, flags_after: u32) -> Option<Replacement> {
    let LItem::Instr(i) = &items[k] else { return None; };
    let carry = (flags_after & CARRY) != 0;
    if i.mnemonic == "sta" && nz_from_a(items, k) {
        return Some(Replacement { items: rp.items, before: rp.before, flags_changed: false, writes_reg: rp.writes_reg });
    }
    if i.mnemonic == "stz" && nz_from_a(items, k) && !carry {
        let mut out = rp.items;
        out.push(LItem::Instr(LInstr::new_full("cmp", Some("#$0000".to_string()), None, true, true, false)));
        return Some(Replacement { items: out, before: rp.before, flags_changed: false, writes_reg: rp.writes_reg });
    }
    if i.mnemonic == r.load() && rp.items.is_empty() && !carry {
        let cp = if r == Reg::X { "cpx" } else { "cpy" };
        return Some(Replacement {
            items: vec![LItem::Instr(LInstr::new_full(cp, Some("#$0000".to_string()), None, true, true, false))],
            before: rp.before, flags_changed: false, writes_reg: false,
        });
    }
    None
}

fn nz_from_a(items: &[LItem], k: usize) -> bool {
    for j in (0..k).rev() {
        if is_copy(&items[j]) || matches!(items[j], LItem::Mark(_)) { return false; }
        let LItem::Instr(p) = &items[j] else { continue; };
        if (flag_writes(p) & (N | Z)) == 0 {
            continue;
        }
        if !p.m16 {
            return false;
        }
        return match p.mnemonic.as_str() {
            "lda" | "and" | "ora" | "eor" | "adc" | "sbc" | "txa" | "tya" | "pla" => true,
            "asl" | "lsr" | "rol" | "ror" | "inc" | "dec" => match p.op() {
                None | Some(LOperand::Acc(_)) => true,
                _ => false,
            },
            "tax" | "tay" => p.x16,
            _ => false,
        };
    }
    false
}

// ---------------------------------------------------------------- fused / fused_replace

#[allow(clippy::too_many_arguments)]
fn fused(
    an: &Analysis, gi: usize, r: Reg, items: &[LItem], k: usize,
    a_live_after: &HashMap<usize, bool>, flags_after: u32, free: &HashSet<usize>, block_flat_start: usize,
) -> Option<f64> {
    let LItem::Instr(i) = &items[k] else { return None; };
    // step shape: LDA p / CLC / ADC #c / STA p
    if plain_of(an, gi, i, "sta") && !a_live_after.get(&k).copied().unwrap_or(true)
        && (flags_after & (CARRY | OVERFLOW)) == 0
    {
        if let Some(form) = step_form(an, gi, items, k) {
            let before: u32 = form.iter().filter_map(|&x| if let LItem::Instr(in_) = &items[x] { Some(cycles_of(in_)) } else { None }).sum();
            let n = match (&items[form[2]], &items[form[1]]) {
                (LItem::Instr(a), LItem::Instr(c)) => step(a, c),
                _ => 0,
            };
            return Some(before as f64 - (2 * n.abs()) as f64);
        }
    }
    // load_form: LDA q / STA p (A dead after)
    if plain_of(an, gi, i, "sta") && !a_live_after.get(&k).copied().unwrap_or(true) {
        if let Some(form) = load_form(an, gi, items, k) {
            let before: u32 = form.iter().filter_map(|&x| if let LItem::Instr(in_) = &items[x] { Some(cycles_of(in_)) } else { None }).sum();
            if let LItem::Instr(q) = &items[form[0]] {
                let newi = with_op_of(r.load(), q, None);
                return Some(before as f64 - cycles_of(&newi) as f64);
            }
        }
    }
    // compare: LDA p ; CMP q (A dead after)
    if plain_of(an, gi, i, "lda") {
        let n = next_instr(items, k);
        if n >= 0 {
            if let LItem::Instr(cmp) = &items[n as usize] {
                if cmp.mnemonic == "cmp" && cmp.m16 {
                    let cop = cmp.op();
                    if comparable(cop.as_ref()) && !touches(an, gi, &items[n as usize])
                        && !a_live_after.get(&(n as usize)).copied().unwrap_or(true)
                    {
                        let cp = if r == Reg::X { "cpx" } else { "cpy" };
                        let cpx = with_op_of(cp, cmp, None);
                        let before = (if free.contains(&(block_flat_start + k)) { 0 } else { cycles_of(i) }) + cycles_of(cmp);
                        return Some((before as i32 - cycles_of(&cpx) as i32) as f64);
                    }
                }
            }
        }
    }
    None
}

/// Puts the replacement of the form `fused()` found at `k` into `replace` and `done`; returns the
/// item indexes (within the block) it touched.
fn fused_replace(
    an: &Analysis, gi: usize, r: Reg, items: &[LItem], k: usize,
    replace: &mut HashMap<usize, Vec<LItem>>, done: &mut HashSet<usize>, block_flat_start: usize,
) -> Vec<usize> {
    let LItem::Instr(i) = &items[k] else { return vec![]; };
    let load = if i.mnemonic == "sta" { load_form(an, gi, items, k) } else { None };
    if load.is_some() && step_form(an, gi, items, k).is_none() {
        let load = load.unwrap();
        let q = match &items[load[0]] {
            LItem::Instr(q) => q.clone(),
            _ => return vec![],
        };
        let mut touched = Vec::new();
        for (idx, &x) in load.iter().enumerate() {
            let rep: Vec<LItem> = if idx == 0 {
                vec![LItem::Instr(with_op_of(r.load(), &q, q.comment.clone()))]
            } else {
                vec![]
            };
            replace.insert(block_flat_start + x, rep);
            done.insert(x);
            touched.push(x);
        }
        return touched;
    }
    if i.mnemonic == "sta" {
        let form = step_form(an, gi, items, k).unwrap();
        let n = match (&items[form[2]], &items[form[1]]) {
            (LItem::Instr(a), LItem::Instr(c)) => step(a, c),
            _ => 0,
        };
        let mut steps: Vec<LItem> = Vec::new();
        for _ in 0..n.abs() {
            let mn = if n > 0 { r.inc() } else { r.dec() };
            steps.push(LItem::Instr(LInstr::new_full(mn, None, None, true, true, false)));
        }
        let mut touched = Vec::new();
        for (idx, &x) in form.iter().enumerate() {
            let rep: Vec<LItem> = if idx == 2 { steps.clone() } else { vec![] };
            replace.insert(block_flat_start + x, rep);
            done.insert(x);
            touched.push(x);
        }
        return touched;
    }
    // compare form
    let n = next_instr(items, k) as usize;
    let cmp = match &items[n] { LItem::Instr(c) => c.clone(), _ => return vec![] };
    replace.insert(block_flat_start + k, vec![]);
    let cp = if r == Reg::X { "cpx" } else { "cpy" };
    replace.insert(block_flat_start + n, vec![LItem::Instr(with_op_of(cp, &cmp, cmp.comment.clone()))]);
    done.insert(n);
    vec![k, n]
}

// ---------------------------------------------------------------- y_indexed / convertible

const ABS_Y: &[&str] = &["lda", "sta", "adc", "sbc", "and", "ora", "eor", "cmp"];

fn convertible(items: &[LItem], k: usize, live_out: bool) -> Option<Vec<usize>> {
    let mut uses: Vec<usize> = Vec::new();
    let mut flags_set = false;
    for j in (k + 1)..items.len() {
        let LItem::Instr(in_) = &items[j] else { continue; };
        if is_copy(&items[j]) { continue; }
        if !flags_set && (flag_reads(in_, false) & (N | Z)) != 0 {
            return None;
        }
        flags_set |= (flag_writes(in_) & (N | Z)) == (N | Z);
        if reads_x(in_) {
            let Some(LOperand::Mem(m)) = in_.op() else { return None; };
            if m.index != crate::lir::Index::X || m.indirect
                || m.width == crate::lir::Width::Dp || m.width == crate::lir::Width::Long
                || !ABS_Y.contains(&in_.mnemonic.as_str())
            {
                return None;
            }
            uses.push(j);
        }
        if writes_y(in_) {
            return None;
        }
        if writes_x(in_) {
            if uses.is_empty() || !flags_set { return None; }
            return Some(uses);
        }
    }
    if live_out || uses.is_empty() || !flags_set { None } else { Some(uses) }
}

fn y_indexed(
    an: &Analysis, units: &BitSet, replace: &HashMap<usize, Vec<LItem>>,
    items: &[LItem], k: usize, x_live_out: bool, block_flat_start: usize,
) -> Option<Vec<usize>> {
    let uses = convertible(items, k, x_live_out)?;
    for j in (k + 1)..=*uses.last().unwrap() {
        if replace.contains_key(&(block_flat_start + j)) {
            return None;
        }
        if let Some(a) = an.access.get(&(block_flat_start + j)) {
            if a.writes.iter().any(|&u| units.get(u)) {
                return None;
            }
        }
    }
    let _ = an;
    Some(uses)
}

// ---------------------------------------------------------------- loop_edges / part_edges / at_end

#[allow(clippy::too_many_arguments)]
fn loop_edges(
    lf: &LFunction, an: &Analysis, round: &Round, gi: usize, r: Reg,
    weights: &HashMap<usize, f64>, loop_set: &HashSet<usize>, units: &BitSet,
    replace: &mut HashMap<usize, Vec<LItem>>, region: &mut BitSet, shape: ReturnShape,
) -> Option<f64> {
    let any_place = place_of(lf, an, gi)?;
    let preds = redundant_loads::predecessors(lf);
    // Find the (unique) loop head: a block in `loop_set` that has at least one predecessor
    // outside `loop_set`.
    let mut head: Option<usize> = None;
    for &b in loop_set {
        for p in preds.get(&b).cloned().unwrap_or_default() {
            if !loop_set.contains(&p) {
                if head.is_some() && head != Some(b) {
                    return None;
                }
                head = Some(b);
            }
        }
    }
    let head = head?;

    let mut writes_g = false;
    let flat_start = block_flat_starts(lf);
    for &bi in loop_set {
        for k in 0..lf.blocks[bi].items.len() {
            let flat = flat_start[bi] + k;
            if let Some(a) = an.access.get(&flat) {
                if a.writes.iter().any(|&u| units.get(u)) {
                    writes_g = true;
                }
            }
        }
    }

    let mut cost = 0.0;
    let successors_all = lf.successors();
    let live_in_head = an.live_in.get(&head).cloned().unwrap_or_default();
    if live_in_head.intersects(units) {
        let place = live_owner(an, &live_in_head, units, &any_place)?;
        if live_at_start(&lf.blocks[head], round.r_live_out.get(&head).copied().unwrap_or(false), r, shape)
            || (flags_at_start(&lf.blocks[head], round.flags_out.get(&head).copied().unwrap_or(0), shape) & (N | Z)) != 0
        {
            return None;
        }
        for p in preds.get(&head).cloned().unwrap_or_default() {
            if loop_set.contains(&p) { continue; }
            if successors_all[p].len() != 1 || lf.blocks[p].items.is_empty() {
                return None;
            }
            let anchor_k = lf.blocks[p].items.len() - 1;
            let anchor_flat = flat_start[p] + anchor_k;
            let last = lf.blocks[p].last();
            let jumps = last.map(|l| !l.falls_through()).unwrap_or(false)
                && matches!(&lf.blocks[p].items[anchor_k], LItem::Instr(_));
            if replace.contains_key(&anchor_flat) {
                return None;
            }
            let load_instr = on_place(r.load(), &place);
            let anchor_item = lf.blocks[p].items[anchor_k].clone();
            let seq = if jumps {
                vec![LItem::Instr(load_instr.clone()), anchor_item]
            } else {
                vec![anchor_item, LItem::Instr(load_instr.clone())]
            };
            replace.insert(anchor_flat, seq);
            region.set(round.position[anchor_flat]);
            cost += weights.get(&p).copied().unwrap_or(1.0) * cycles_of(&load_instr) as f64;
        }
    }
    if writes_g {
        let mut stored: HashSet<usize> = HashSet::new();
        for &bi in loop_set {
            for &t in &successors_all[bi] {
                if loop_set.contains(&t) { continue; }
                let live_in_t = an.live_in.get(&t).cloned().unwrap_or_default();
                if !live_in_t.intersects(units) { continue; }
                if !stored.insert(t) { continue; }
                for p in preds.get(&t).cloned().unwrap_or_default() {
                    if !loop_set.contains(&p) {
                        return None;
                    }
                }
                let anchor_k = if lf.blocks[t].items.iter().any(|it| matches!(it, LItem::Label(_))) {
                    lf.blocks[t].items.iter().position(|it| matches!(it, LItem::Label(_))).unwrap()
                } else if lf.blocks[t].items.is_empty() {
                    return None;
                } else {
                    0
                };
                let anchor_flat = flat_start[t] + anchor_k;
                let place = live_owner(an, &live_in_t, units, &any_place);
                let Some(place) = place else { return None; };
                if replace.contains_key(&anchor_flat) { return None; }
                let store_instr = on_place(r.store(), &place);
                let anchor_item = lf.blocks[t].items[anchor_k].clone();
                let seq = if matches!(anchor_item, LItem::Label(_)) {
                    vec![anchor_item, LItem::Instr(store_instr.clone())]
                } else {
                    vec![LItem::Instr(store_instr.clone()), anchor_item]
                };
                replace.insert(anchor_flat, seq);
                region.set(round.position[anchor_flat]);
                cost += weights.get(&t).copied().unwrap_or(1.0) * cycles_of(&store_instr) as f64;
            }
        }
    }
    Some(cost)
}

#[allow(clippy::too_many_arguments)]
fn part_edges(
    lf: &LFunction, an: &Analysis, round: &Round, gi: usize, r: Reg,
    weights: &HashMap<usize, f64>, part: &HashSet<usize>, units: &BitSet,
    replace: &mut HashMap<usize, Vec<LItem>>, region: &mut BitSet, shape: ReturnShape,
) -> Option<f64> {
    let any_place = place_of(lf, an, gi)?;
    let preds = redundant_loads::predecessors(lf);
    let successors_all = lf.successors();
    let flat_start = block_flat_starts(lf);

    let mut writes_g = false;
    for &bi in part {
        for k in 0..lf.blocks[bi].items.len() {
            let flat = flat_start[bi] + k;
            if let Some(a) = an.access.get(&flat) {
                if a.writes.iter().any(|&u| units.get(u)) {
                    writes_g = true;
                }
            }
        }
    }

    let mut cost = 0.0;
    let mut loaded: HashSet<usize> = HashSet::new();
    let mut stored: HashSet<usize> = HashSet::new();
    for bi in 0..lf.blocks.len() {
        if !part.contains(&bi) { continue; }
        let live_in_b = an.live_in.get(&bi).cloned().unwrap_or_default();
        if live_in_b.intersects(units) {
            for p in preds.get(&bi).cloned().unwrap_or_default() {
                if part.contains(&p) || !loaded.insert(p) { continue; }
                let place = match live_owner(an, &live_in_b, units, &any_place) {
                    Some(m) => m,
                    None => return None,
                };
                if p == 0 && lf.blocks[p].items.is_empty()
                    || live_at_start(&lf.blocks[bi], round.r_live_out.get(&bi).copied().unwrap_or(false), r, shape)
                    || (flags_at_start(&lf.blocks[bi], round.flags_out.get(&bi).copied().unwrap_or(0), shape) & (N | Z)) != 0
                {
                    return None;
                }
                let c = at_end(lf, &successors_all, p, on_place(r.load(), &place),
                    replace, region, round, weights, &flat_start)?;
                cost += c;
            }
        }
        if !writes_g { continue; }
        for &t in &successors_all[bi] {
            if part.contains(&t) { continue; }
            let live_in_t = an.live_in.get(&t).cloned().unwrap_or_default();
            if !live_in_t.intersects(units) || stored.contains(&t) { continue; }
            let place = live_owner(an, &live_in_t, units, &any_place)?;
            let store_instr = on_place(r.store(), &place);
            let all_in = preds.get(&t).cloned().unwrap_or_default().iter().all(|p| part.contains(p));
            if all_in {
                stored.insert(t);
                let anchor_k = if lf.blocks[t].items.iter().any(|it| matches!(it, LItem::Label(_))) {
                    lf.blocks[t].items.iter().position(|it| matches!(it, LItem::Label(_))).unwrap()
                } else if lf.blocks[t].items.is_empty() {
                    return None;
                } else {
                    0
                };
                let anchor_flat = flat_start[t] + anchor_k;
                if replace.contains_key(&anchor_flat) { return None; }
                let anchor_item = lf.blocks[t].items[anchor_k].clone();
                let seq = if matches!(anchor_item, LItem::Label(_)) {
                    vec![anchor_item, LItem::Instr(store_instr.clone())]
                } else {
                    vec![LItem::Instr(store_instr.clone()), anchor_item]
                };
                replace.insert(anchor_flat, seq);
                region.set(round.position[anchor_flat]);
                cost += weights.get(&t).copied().unwrap_or(1.0) * cycles_of(&store_instr) as f64;
            } else {
                let c = at_end(lf, &successors_all, bi, store_instr, replace, region, round, weights, &flat_start)?;
                cost += c;
            }
        }
    }
    Some(cost)
}

#[allow(clippy::too_many_arguments)]
fn at_end(
    lf: &LFunction, successors_all: &[Vec<usize>], p: usize, i_new: LInstr,
    replace: &mut HashMap<usize, Vec<LItem>>, region: &mut BitSet, round: &Round,
    weights: &HashMap<usize, f64>, flat_start: &[usize],
) -> Option<f64> {
    if successors_all[p].len() != 1 || lf.blocks[p].items.is_empty() {
        return None;
    }
    let anchor_k = lf.blocks[p].items.len() - 1;
    let anchor_flat = flat_start[p] + anchor_k;
    if replace.contains_key(&anchor_flat) {
        return None;
    }
    let last = lf.blocks[p].last();
    let jumps = last.map(|l| !l.falls_through()).unwrap_or(false)
        && matches!(&lf.blocks[p].items[anchor_k], LItem::Instr(_));
    let anchor_item = lf.blocks[p].items[anchor_k].clone();
    let seq = if jumps {
        vec![LItem::Instr(i_new.clone()), anchor_item]
    } else {
        vec![anchor_item, LItem::Instr(i_new.clone())]
    };
    replace.insert(anchor_flat, seq);
    region.set(round.position[anchor_flat]);
    Some(weights.get(&p).copied().unwrap_or(1.0) * cycles_of(&i_new) as f64)
}

/// Flat start index of each block (block_flat_starts[bi] is the sum of item counts of blocks 0..bi).
fn block_flat_starts(lf: &LFunction) -> Vec<usize> {
    let mut out = Vec::with_capacity(lf.blocks.len() + 1);
    let mut n = 0usize;
    for b in &lf.blocks {
        out.push(n);
        n += b.items.len();
    }
    out
}

// ---------------------------------------------------------------- place_of / live_owner

fn place_of(lf: &LFunction, an: &Analysis, gi: usize) -> Option<Mem> {
    for b in &lf.blocks {
        for it in &b.items {
            let LItem::Instr(i) = it else { continue; };
            if is_copy(it) { continue; }
            let Some((og, word)) = place_at(an, i) else { continue; };
            if crate::backend::place_colouring::rep(&an.groups, og) != gi || word != 0 { continue; }
            let Some(LOperand::Mem(m)) = i.op() else { continue; };
            if !m.frame() || m.indirect || m.index != crate::lir::Index::None { continue; }
            return Some(m);
        }
    }
    None
}

/// g's place named by the one owner whose bytes are live here (a load before the loop must read
/// the value that comes in, a store after it write the one read there); `None` if it is not one
/// plain place. The owner is that of the group as the code names it, not of the group it was
/// coalesced into.
fn live_owner(an: &Analysis, live: &BitSet, units: &BitSet, any_place: &Mem) -> Option<Mem> {
    let mut owner: Option<usize> = None;
    for u in live.iter() {
        if !units.get(u) { continue; }
        let g0 = an.by_unit[u];
        if owner.is_some_and(|o| o != g0) || an.groups[g0].members.len() != 1 {
            return None;
        }
        owner = Some(g0);
    }
    let p = an.groups[owner?].members[0];
    Some(match an.place_info.get(p.key.0) {
        Some((key, incoming)) => any_place.clone().owned(Owner { key: key.clone(), incoming: *incoming, word: 0 }),
        None => any_place.clone(), // a hand-built analysis: the text names the place
    })
}

// ---------------------------------------------------------------- X / Y read & write tables

fn writes(i: &LInstr, r: Reg, _shape: ReturnShape) -> bool {
    let m = i.mnemonic.as_str();
    if m == "jsl" || m == "jsr" || m == "mvn" || m == "mvp" {
        return true;
    }
    if m == "rep" || m == "sep" {
        if let Some(LOperand::Imm(k)) = i.op() {
            match k.value() {
                None => return true,
                Some(v) if (v & 0x10) != 0 => return true,
                _ => {}
            }
        }
    }
    match (r, m) {
        (Reg::X, "ldx" | "inx" | "dex" | "tax" | "tsx" | "plx" | "tyx") => true,
        (Reg::Y, "ldy" | "iny" | "dey" | "tay" | "ply" | "txy") => true,
        _ => false,
    }
}

fn reads(i: &LInstr, r: Reg, shape: ReturnShape) -> bool {
    let m = i.mnemonic.as_str();
    if m == "mvn" || m == "mvp" {
        return true;
    }
    if m == "jsl" || m == "jsr" {
        return false;
    }
    if m == "rtl" || m == "rts" {
        return r == Reg::X && shape.returns_x;
    }
    if let Some(op) = i.op() {
        if let LOperand::Mem(mem) = &op {
            if mem.index == (if r == Reg::X { crate::lir::Index::X } else { crate::lir::Index::Y }) {
                return true;
            }
        }
        if let LOperand::Raw(raw) = &op {
            let suffix = if r == Reg::X { ",x" } else { ",y" };
            if raw.text.to_lowercase().contains(suffix) {
                return true;
            }
        }
    }
    match (r, m) {
        (Reg::X, "stx" | "cpx" | "txa" | "txy" | "txs" | "phx" | "inx" | "dex") => true,
        (Reg::Y, "sty" | "cpy" | "tya" | "tyx" | "phy" | "iny" | "dey") => true,
        _ => false,
    }
}

fn writes_a(i: &LInstr) -> bool {
    matches!(i.mnemonic.as_str(), "lda" | "txa" | "tya" | "pla" | "tdc" | "tsc") && i.m16
}

fn reads_a(i: &LInstr, shape: ReturnShape) -> bool {
    let m = i.mnemonic.as_str();
    if m == "rtl" || m == "rts" { return shape.returns_a; }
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

const NO_A: &[&str] = &[
    "ldx", "ldy", "stx", "sty", "stz", "inx", "iny", "dex", "dey", "cpx", "cpy",
    "txy", "tyx", "tsx", "txs", "clc", "sec", "cli", "sei", "clv", "rep", "sep",
    "bra", "brl", "jmp", "jml", "beq", "bne", "bcc", "bcs", "bmi", "bpl", "bvc", "bvs",
    "nop", "phx", "phy", "plx", "ply", "txa", "tya", "pla", "tdc", "tsc",
];

fn reads_x(i: &LInstr) -> bool {
    if let Some(LOperand::Mem(m)) = i.op() {
        if m.index == crate::lir::Index::X { return true; }
    }
    if let Some(LOperand::Raw(r)) = i.op() {
        if r.text.ends_with(",x") || r.text.contains(",x)") { return true; }
    }
    matches!(i.mnemonic.as_str(),
        "txa" | "txy" | "txs" | "stx" | "cpx" | "inx" | "dex" | "phx" | "rtl" | "rts")
}

fn writes_x(i: &LInstr) -> bool {
    matches!(i.mnemonic.as_str(),
        "ldx" | "tax" | "tyx" | "tsx" | "plx" | "inx" | "dex" | "jsl" | "jsr")
}

fn writes_y(i: &LInstr) -> bool {
    matches!(i.mnemonic.as_str(),
        "ldy" | "tay" | "txy" | "ply" | "iny" | "dey" | "jsl" | "jsr")
}

// ---------------------------------------------------------------- cycles

fn cycles_of(i: &LInstr) -> u32 {
    i.opcode().map(|op| cycles65816::cycles(op, i.m16, i.x16, false)).unwrap_or(0)
}

fn cycles_of_list(items: &[LItem]) -> u32 {
    items.iter().filter_map(|it| if let LItem::Instr(i) = it { Some(cycles_of(i)) } else { None }).sum()
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests;
