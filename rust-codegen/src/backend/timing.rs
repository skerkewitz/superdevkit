//! Rust port of `dampf.backend.Timing.of()`: whole-function cycle bounds (ADR-6FVMDV79).
//!
//! The best and worst case of a function in master cycles, from the LIR the code generator
//! wrote. Every instruction costs what its accesses cost where they go (`LInstr::master`), with
//! the code in FastROM or SlowROM.
//!
//! Within a block the code is straight, except for forward branches over a few instructions
//! and the small loops the generator marks with their bound (shifts, copies). A block move (MVN)
//! costs its cycles once per byte it moves ([`block_moves`]); where that number is not known there
//! is no worst case. Every way out of a block (to another block, or the return) gets a cost interval; a jump table of a switch is
//! a way out to each of its entries.
//!
//! Across blocks: the loops of the function, innermost first, each collapsed into one node.
//! A loop needs a bound on how often its head runs; without one the worst case is unbounded.
//! The rest is then acyclic, and the bounds are the shortest and longest paths to the return.

use crate::lir::{block_moves, LFunction, LInstr, LItem, LLabel};
use crate::target::master_cycles::{self, Code};
use dampf_rs::ast::Interrupt;
use rust_mir::analysis::counted_loops::FnOracle;
use rust_mir::analysis::{CountedLoops, Ranges};
use rust_mir::mir::{BlockId, Function, Value};
use dampf_rs::collections::HashMap;

/// No bound (worst case: unbounded). Matches Java's `Timing.UNBOUNDED`.
pub const UNBOUNDED: i64 = i64::MAX / 4;

pub fn add(a: i64, b: i64) -> i64 {
    if a >= UNBOUNDED || b >= UNBOUNDED { UNBOUNDED } else { a + b }
}

pub fn times(n: i64, a: i64) -> i64 {
    if n == 0 || a == 0 { return 0; }
    if n >= UNBOUNDED || a >= UNBOUNDED || a > UNBOUNDED / n { UNBOUNDED } else { n * a }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bound {
    pub best: i64,
    pub worst: i64,
}

impl Bound {
    pub fn new(best: i64, worst: i64) -> Self { Bound { best, worst } }
    pub fn zero() -> Self { Bound { best: 0, worst: 0 } }
    pub fn unbounded() -> Self { Bound { best: UNBOUNDED, worst: UNBOUNDED } }
    pub fn plus(self, o: Bound) -> Bound {
        Bound { best: add(self.best, o.best), worst: add(self.worst, o.worst) }
    }
    pub fn bounded(&self) -> bool { self.worst < UNBOUNDED }
}

// --------------------------------------------------- runtime routines

/// Runtime routine bounds (fast ROM). Mirrors `dampf.backend.Timing.RUNTIME_FAST`.
pub fn runtime_fast() -> HashMap<String, Bound> {
    [
        ("dampf_mul16",  Bound::new(678, 678)),
        ("dampf_mul32",  Bound::new(2530, 2542)),
        ("dampf_udiv16", Bound::new(3786, 5226)),
        ("dampf_udiv32", Bound::new(12894, 16670)),
        ("dampf_sdiv32", Bound::new(13238, 17750)),
    ].into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

pub fn runtime_slow() -> HashMap<String, Bound> {
    [
        ("dampf_mul16",  Bound::new(814, 814)),
        ("dampf_mul32",  Bound::new(3000, 3016)),
        ("dampf_udiv16", Bound::new(4318, 5950)),
        ("dampf_udiv32", Bound::new(14526, 18814)),
        ("dampf_sdiv32", Bound::new(14928, 20096)),
    ].into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

pub fn runtime(fast_rom: bool) -> HashMap<String, Bound> {
    if fast_rom { runtime_fast() } else { runtime_slow() }
}

/// The multiplications of interrupt code, in software (ADR-6FM9TXV4): one round per bit of the second
/// factor up to its highest, and 32 rounds. Only a program with an interrupt handler has them. Mirrors
/// `Timing.RUNTIME_SOFT_FAST` and `RUNTIME_SOFT_SLOW`.
pub fn runtime_soft(fast_rom: bool) -> HashMap<String, Bound> {
    let bounds = if fast_rom {
        [("dampf_mul16_soft", Bound::new(146, 3526)), ("dampf_mul32_soft", Bound::new(8046, 13614))]
    } else {
        [("dampf_mul16_soft", Bound::new(168, 4060)), ("dampf_mul32_soft", Bound::new(8894, 15294))]
    };
    bounds.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

/// Whether `label` is one of the runtime's routines.
pub fn is_runtime(label: &str) -> bool {
    runtime(true).contains_key(label) || runtime_soft(true).contains_key(label)
}

/// The master cycles of the runtime's entry stub of an interrupt handler (runtime.s): from the
/// interrupt being taken to the handler's first instruction, and from its RTL's target to the end of
/// the RTI. The instruction the CPU was running, which it finishes first, is not counted. Mirrors
/// `Timing.interruptEntry` and `interruptExit`, which say how they were counted.
pub fn interrupt_stub(interrupt: Interrupt, fast_rom: bool) -> i64 {
    let entry = match (interrupt, fast_rom) {
        (Interrupt::NMI, true) => 478,
        (Interrupt::NMI, false) => 536,
        (Interrupt::IRQ, true) => 448,
        (Interrupt::IRQ, false) => 498,
    };
    entry + if fast_rom { 212 } else { 224 }
}

// --------------------------------------------------- Timing.of

/// The bounds of one function.
///
/// * `f` — the MIR function.
/// * `code` — the selected LIR.
/// * `loop_bounds` — label → rounds for the small loops the generator marks (shifts, copies).
/// * `order` — block order in which the code was written (fall-through goes to the next).
/// * `ranges` — value ranges on `f`.
/// * `fast_rom` — FastROM cost model (vs SlowROM).
/// * `callees` — bounds of called functions, by their label; `Bound::zero()` to ignore calls.
pub fn of(
    f: &Function,
    code: &LFunction,
    loop_bounds: &HashMap<String, i64>,
    order: &[BlockId],
    ranges: &Ranges,
    fast_rom: &Code,
    callees: &dyn Fn(&str) -> Bound,
) -> Bound {
    let mut by_name: HashMap<String, BlockId> = HashMap::default();
    for (i, b) in f.blocks.iter().enumerate() {
        by_name.insert(b.name.clone(), BlockId(i));
    }

    let mut items: Vec<LItemRef> = Vec::new();
    let moves = block_moves::bytes(code);
    for (bi, b) in code.blocks.iter().enumerate() {
        for (ii, it) in b.items.iter().enumerate() {
            match it {
                LItem::Instr(ins) => items.push(LItemRef::Instr(ins, moves.get(&(bi, ii)).copied())),
                LItem::Label(l) => items.push(LItemRef::Label(l)),
                _ => {}
            }
        }
    }
    let mut label_at: HashMap<String, usize> = HashMap::default();
    for (i, it) in items.iter().enumerate() {
        if let LItemRef::Label(l) = it {
            label_at.insert(l.name.clone(), i);
        }
    }

    // every block's ways out
    let mut exits: HashMap<BlockId, Vec<(Target, Bound)>> = HashMap::default();
    for (k, bid) in order.iter().enumerate() {
        let b = &f.blocks[bid.0];
        let Some(&from) = label_at.get(&b.name) else {
            exits.insert(*bid, Vec::new());
            continue;
        };
        let to = if k + 1 < order.len() {
            label_at.get(&f.blocks[order[k + 1].0].name).copied().unwrap_or(items.len())
        } else {
            items.len()
        };
        let next = if k + 1 < order.len() { Some(order[k + 1]) } else { None };
        exits.insert(*bid, block(&items, from + 1, to, &label_at, loop_bounds, &by_name, next, fast_rom, callees, code));
    }

    // loops, innermost first, become single nodes (block → node index, with in-place collapse)
    let mut nodes: Vec<Node> = Vec::new();
    let mut node_of: HashMap<BlockId, usize> = HashMap::default();
    for (bi, _) in f.blocks.iter().enumerate() {
        let bid = BlockId(bi);
        let out = exits.remove(&bid).unwrap_or_default();
        node_of.insert(bid, nodes.len());
        nodes.push(Node { entry: bid, out });
    }

    let loops = CountedLoops::find(f);
    for loop_ in &loops {
        let head = loop_.head();
        let inside: dampf_rs::collections::HashSet<usize> =
            loop_.blocks().iter().map(|b| node_of[b]).collect();
        let head_idx = node_of[&head];
        let paths_from_head = paths(head_idx, Some(&inside), &nodes, &node_of, true);
        let rounds = head_runs(loop_, ranges, f);
        let round_bound: Option<Bound> = paths_from_head.iter()
            .find(|(t, _)| matches!(t, Target::Block(b) if *b == head))
            .map(|(_, b)| *b);
        let mut collapsed = Node { entry: head, out: Vec::new() };
        for (target, out_bound) in &paths_from_head {
            if let Target::Block(b) = target {
                if *b == head { continue; }
            }
            let worst = match round_bound {
                None => out_bound.worst,
                Some(r) => {
                    let ri = if rounds >= UNBOUNDED { UNBOUNDED } else { rounds - 1 };
                    add(times(ri, r.worst), out_bound.worst)
                }
            };
            collapsed.out.push((target.clone(), Bound { best: out_bound.best, worst }));
        }
        let collapsed_idx = nodes.len();
        nodes.push(collapsed);
        for b in loop_.blocks() {
            node_of.insert(*b, collapsed_idx);
        }
    }

    let start = node_of[&f.entry()];
    let all = paths(start, None, &nodes, &node_of, false);
    let mut ret: Option<Bound> = None;
    for (t, b) in &all {
        if matches!(t, Target::Ret) {
            ret = Some(union_opt(ret, *b));
        }
    }
    ret.unwrap_or_else(Bound::unbounded)
}

// --------------------------------------------------- nodes and paths

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Target {
    Block(BlockId),
    Ret,
}

#[derive(Clone)]
struct Node {
    entry: BlockId,
    out: Vec<(Target, Bound)>,
}

enum LItemRef<'a> {
    /// An instruction, and the bytes it copies if it is a block move of known length.
    Instr(&'a LInstr, Option<i64>),
    Label(&'a LLabel),
}

fn union(a: Bound, b: Bound) -> Bound {
    Bound { best: a.best.min(b.best), worst: a.worst.max(b.worst) }
}

fn union_opt(a: Option<Bound>, b: Bound) -> Bound {
    match a { Some(x) => union(x, b), None => b }
}

fn join_vec(m: &mut Vec<(Target, Bound)>, k: Target, b: Bound) {
    for entry in m.iter_mut() {
        if entry.0 == k {
            entry.1 = union(entry.1, b);
            return;
        }
    }
    m.push((k, b));
}

fn join_map(m: &mut HashMap<Target, Bound>, k: Target, b: Bound) {
    m.entry(k).and_modify(|x| *x = union(*x, b)).or_insert(b);
}

/// Shortest and longest ways from `start` to everything outside `inside` (or everything, if
/// `None`), and — in loop mode — back to its head.
fn paths(
    start: usize,
    inside: Option<&dampf_rs::collections::HashSet<usize>>,
    nodes: &[Node],
    node_of: &HashMap<BlockId, usize>,
    loop_mode: bool,
) -> Vec<(Target, Bound)> {
    let mut seen: dampf_rs::collections::HashSet<usize> = dampf_rs::collections::HashSet::default();
    let mut topo: Vec<usize> = Vec::new();
    visit(start, start, inside, nodes, node_of, &mut seen, &mut topo);
    topo.reverse();

    let mut arrive: HashMap<usize, Bound> = HashMap::default();
    arrive.insert(start, Bound::zero());
    let mut result: Vec<(Target, Bound)> = Vec::new();

    for &u in &topo {
        let Some(a) = arrive.get(&u).copied() else { continue; };
        for (target, cost_) in &nodes[u].out {
            let c = a.plus(*cost_);
            let v_idx = match target {
                Target::Block(bid) => node_of.get(bid).copied(),
                Target::Ret => None,
            };
            if v_idx == Some(start) && loop_mode {
                join_vec(&mut result, Target::Block(nodes[start].entry), c);
            } else if let Some(vi) = v_idx {
                if vi != u && inside.map_or(true, |s| s.contains(&vi)) {
                    arrive.entry(vi).and_modify(|x| *x = union(*x, c)).or_insert(c);
                } else if vi == u {
                    continue;
                } else {
                    join_vec(&mut result, Target::Block(nodes[vi].entry), c);
                }
            } else {
                join_vec(&mut result, Target::Ret, c);
            }
        }
    }
    result
}

fn visit(
    u: usize,
    start: usize,
    inside: Option<&dampf_rs::collections::HashSet<usize>>,
    nodes: &[Node],
    node_of: &HashMap<BlockId, usize>,
    seen: &mut dampf_rs::collections::HashSet<usize>,
    post: &mut Vec<usize>,
) {
    if !seen.insert(u) { return; }
    for (target, _) in &nodes[u].out {
        if let Target::Block(bid) = target {
            let v = node_of[bid];
            if v != start && v != u && inside.map_or(true, |s| s.contains(&v)) {
                visit(v, start, inside, nodes, node_of, seen, post);
            }
        }
    }
    post.push(u);
}

// --------------------------------------------------- head_runs and block()

/// How often the loop's head runs at most, from the tests that end it and from its counters'
/// ranges; [`UNBOUNDED`] without a bound.
pub fn head_runs(loop_: &rust_mir::analysis::counted_loops::Loop, ranges: &Ranges, f: &Function) -> i64 {
    let oracle = FnOracle(|v: &Value, b: BlockId, unsigned: bool| {
        if unsigned { ranges.at_unsigned(f, v, b) } else { ranges.at(f, v, b) }
    });
    let r = loop_.head_runs(&oracle, f);
    if r == rust_mir::analysis::counted_loops::UNKNOWN { UNBOUNDED } else { r }
}

fn cost(r: master_cycles::Range) -> Bound {
    Bound { best: r.best as i64, worst: r.worst as i64 }
}

/// The cost of an instruction, a conditional branch not taken. A block move costs its cycles once
/// per byte; without their number (`moved`), at least one byte and no worst case.
pub(crate) fn cost_of(i: &LInstr, fast_rom: &Code, moved: Option<i64>) -> Bound {
    let one = cost(i.master(fast_rom));
    if !block_moves::is_move(i) {
        return one;
    }
    match moved {
        None => Bound { best: one.best, worst: UNBOUNDED },
        Some(n) => Bound { best: times(n, one.best), worst: times(n, one.worst) },
    }
}

fn relax(min: &mut [i64], max: &mut [i64], k: usize, b: Bound) {
    if min[k] < 0 {
        min[k] = b.best;
        max[k] = b.worst;
    } else {
        min[k] = min[k].min(b.best);
        max[k] = max[k].max(b.worst);
    }
}

fn back_branch(items: &[LItemRef], label: usize, to: usize, name: &str) -> Result<usize, String> {
    let mut j = label + 1;
    while j < to {
        if let LItemRef::Instr(it, _) = &items[j] {
            if it.is_conditional_branch() && it.operand.as_deref() == Some(name) {
                return Ok(j);
            }
            if it.is_conditional_branch() || it.mnemonic.starts_with('j') || it.mnemonic == "bra" {
                return Err(format!("a marked loop with a branch inside: {name}"));
            }
        }
        j += 1;
    }
    Err(format!("a marked loop without its branch back: {name}"))
}

fn block(
    items: &[LItemRef],
    from: usize,
    to: usize,
    label_at: &HashMap<String, usize>,
    loop_bounds: &HashMap<String, i64>,
    by_name: &HashMap<String, BlockId>,
    next: Option<BlockId>,
    fast_rom: &Code,
    callees: &dyn Fn(&str) -> Bound,
    code: &LFunction,
) -> Vec<(Target, Bound)> {
    let n = to - from;
    let mut min: Vec<i64> = vec![-1; n + 1];
    let mut max: Vec<i64> = vec![0; n + 1];
    min[0] = 0;
    max[0] = 0;
    let mut out: HashMap<Target, Bound> = HashMap::default();

    let mut i = 0;
    while i < n {
        if min[i] < 0 { i += 1; continue; }
        let a = Bound { best: min[i], worst: max[i] };
        match &items[from + i] {
            LItemRef::Label(label) => {
                if let Some(&rounds) = loop_bounds.get(&label.name) {
                    let back = back_branch(items, from + i, to, &label.name)
                        .unwrap_or_else(|e| panic!("{e}"));
                    let mut body = Bound::zero();
                    for j in (from + i + 1)..back {
                        if let LItemRef::Instr(it, moved) = &items[j] {
                            body = body.plus(cost_of(it, fast_rom, *moved));
                        }
                    }
                    let LItemRef::Instr(br, _) = &items[back] else { unreachable!() };
                    let last = body.plus(cost(br.master(fast_rom)));
                    let again = body.plus(cost(br.master_taken(fast_rom)));
                    let loop_bound = Bound {
                        best: last.best,
                        worst: add(times(rounds - 1, again.worst), last.worst),
                    };
                    relax(&mut min, &mut max, back - from + 1, a.plus(loop_bound));
                } else {
                    relax(&mut min, &mut max, i + 1, a);
                }
                i += 1;
            }
            LItemRef::Instr(it, moved) => {
                let op = it.operand.as_deref();
                let own = cost_of(it, fast_rom, *moved);
                if it.is_conditional_branch() {
                    let taken = a.plus(cost(it.master_taken(fast_rom)));
                    let op_s = op.unwrap_or("");
                    if let Some(tb) = by_name.get(op_s).copied() {
                        join_map(&mut out, Target::Block(tb), taken);
                    } else {
                        match label_at.get(op_s).copied() {
                            None => {
                                return single_unbounded();
                            }
                            Some(t) if t <= from + i => {
                                return single_unbounded();
                            }
                            Some(t) => {
                                relax(&mut min, &mut max, t - from, taken);
                            }
                        }
                    }
                    relax(&mut min, &mut max, i + 1, a.plus(own));
                } else if it.is_table_jump() {
                    let go = a.plus(own);
                    let entries = code.table_targets(&it.table_label().unwrap_or_default());
                    if entries.is_empty() {
                        panic!("a jump through a table that is not in the function: {it:?}");
                    }
                    for entry in &entries {
                        if let Some(tb) = by_name.get(entry).copied() {
                            join_map(&mut out, Target::Block(tb), go);
                            continue;
                        }
                        match label_at.get(entry).copied() {
                            None => panic!("a table entry neither a block nor behind its jump: {entry}"),
                            Some(t) if t <= from + i || t >= to => {
                                panic!("a table entry neither a block nor behind its jump: {entry}")
                            }
                            Some(t) => relax(&mut min, &mut max, t - from, go),
                        }
                    }
                } else {
                    match it.mnemonic.as_str() {
                        "jmp" | "bra" | "brl" | "jml" => {
                            let go = a.plus(own);
                            let op_s = op.unwrap_or("");
                            if let Some(tb) = by_name.get(op_s).copied() {
                                join_map(&mut out, Target::Block(tb), go);
                            } else {
                                match label_at.get(op_s).copied() {
                                    None => return single_unbounded(),
                                    Some(t) if t <= from + i => return single_unbounded(),
                                    Some(t) => relax(&mut min, &mut max, t - from, go),
                                }
                            }
                        }
                        "rtl" | "rts" | "rti" => {
                            join_map(&mut out, Target::Ret, a.plus(own));
                        }
                        "jsl" | "jsr" => {
                            let cb = callees(op.unwrap_or(""));
                            relax(&mut min, &mut max, i + 1, a.plus(own).plus(cb));
                        }
                        _ => {
                            relax(&mut min, &mut max, i + 1, a.plus(own));
                        }
                    }
                }
                i += 1;
            }
        }
    }
    if min[n] >= 0 {
        let next = next.expect("the code of the last block falls through");
        join_map(&mut out, Target::Block(next), Bound { best: min[n], worst: max[n] });
    }
    out.into_iter().collect()
}

fn single_unbounded() -> Vec<(Target, Bound)> {
    vec![(Target::Ret, Bound { best: 0, worst: UNBOUNDED })]
}

// --------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use dampf_rs::source::SourcePos;
    use rust_mir::mir::{Instr, MType, Op};
    use std::rc::Rc;

    fn pos() -> SourcePos { SourcePos { file: Rc::new("t.c".to_string()), line: 1, col: 1 } }

    #[test]
    fn empty_body_bound_is_finite() {
        let mut f = Function::new("f".to_string(), MType::Void, None);
        let b0 = f.new_block(Some("entry"));
        f.add(b0, Instr { op: Op::Ret, ty: MType::Void, ops: vec![], pos: pos(), block: None });
        let ranges = Ranges::analyze(&f);
        let bname = f.blocks[0].name.clone();
        let lf = LFunction {
            proc: crate::lir::LDirective {
                kind: crate::lir::DirectiveKind::Proc,
                label: None, args: vec!["f".to_string()], comment: None, text: ".proc f".to_string(),
            },
            endproc: None,
            blocks: vec![crate::lir::LBlock {
                items: vec![
                    LItem::Label(LLabel { name: bname.clone(), text: format!("{bname}:") }),
                    LItem::Instr(LInstr { mnemonic: "rts".into(), operand: None, comment: None, m16: true, x16: true, relaxable: false, owner: None, from_copy: false }),
                ],
            }],
        };
        let order = vec![BlockId(0)];
        let bound = of(&f, &lf, &HashMap::default(), &order, &ranges, &Code::fast(), &|_| Bound::zero());
        assert!(bound.bounded());
        assert!(bound.best > 0);
        assert_eq!(bound.best, bound.worst);
    }

    #[test]
    fn unbounded_loop_without_count() {
        let mut f = Function::new("f".to_string(), MType::Void, None);
        let b0 = f.new_block(Some("entry"));
        f.add(b0, Instr { op: Op::Jump { target: b0 }, ty: MType::Void, ops: vec![], pos: pos(), block: None });
        let ranges = Ranges::analyze(&f);
        let bname = f.blocks[0].name.clone();
        let lf = LFunction {
            proc: crate::lir::LDirective {
                kind: crate::lir::DirectiveKind::Proc, label: None,
                args: vec!["f".to_string()], comment: None, text: ".proc f".to_string(),
            },
            endproc: None,
            blocks: vec![crate::lir::LBlock {
                items: vec![
                    LItem::Label(LLabel { name: bname.clone(), text: format!("{bname}:") }),
                    LItem::Instr(LInstr { mnemonic: "jmp".into(), operand: Some(bname.clone()), comment: None, m16: true, x16: true, relaxable: false, owner: None, from_copy: false }),
                ],
            }],
        };
        let order = vec![BlockId(0)];
        let bound = of(&f, &lf, &HashMap::default(), &order, &ranges, &Code::fast(), &|_| Bound::zero());
        assert_eq!(bound.worst, UNBOUNDED);
    }

    #[test]
    fn plus_saturates_on_unbounded() {
        let a = Bound::new(10, UNBOUNDED);
        let b = Bound::new(5, 100);
        assert_eq!(a.plus(b), Bound { best: 15, worst: UNBOUNDED });
    }

    #[test]
    fn times_saturates_on_overflow() {
        assert_eq!(times(1000, UNBOUNDED), UNBOUNDED);
        assert_eq!(times(0, UNBOUNDED), 0);
        assert_eq!(times(UNBOUNDED, 1), UNBOUNDED);
        assert_eq!(times(2, 3), 6);
    }

    #[test]
    fn runtime_fast_known_entries() {
        let rt = runtime_fast();
        assert_eq!(rt.get("dampf_mul16"), Some(&Bound::new(678, 678)));
        assert_eq!(rt.get("dampf_udiv32"), Some(&Bound::new(12894, 16670)));
        assert_eq!(runtime_soft(false).get("dampf_mul16_soft"), Some(&Bound::new(168, 4060)));
        assert!(is_runtime("dampf_mul32_soft") && is_runtime("dampf_mul32") && !is_runtime("_mul32"));
    }
}
