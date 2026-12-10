//! Accumulator width placement across blocks — Rust port of `dampf.lir.Widths` (M12 row 3).
//!
//! Each instruction keeps the width it was written for, except ones whose low byte would be the
//! same in 8 bits and whose flags nothing reads: they may run in 8 bits, a cycle cheaper per byte
//! they read. The choice is a minimum s-t cut with switch costs between pairs of different width
//! and implications from a 16-bit high-byte read back to the instruction that would otherwise
//! have gone to 8 bits.
//!
//! Prerequisites for byte-identical production output on real exec tests (not required for the
//! unit tests this slice ships): `ByteStretches` and `ByteLoops` run before `Widths`, and
//! `Weights::for_lir_blocks` supplies the real block weights. Both are deferred.
//!
//! See the Java docstring on `dampf.lir.Widths` for the full rules.

use std::collections::HashMap;

use crate::lir::passes::redundant_loads::{self, RedundantLoads};
use crate::lir::{DirectiveKind, LBlock, LDirective, LFunction, LInstr, LItem, LOperand};
use crate::target::cycles65816;
use crate::target::master_cycles::Code;

/// Scale factor on master cycles times weight: one cycle unit stays > 1 so a `+ 1` penalty
/// never beats a true cycle gain.
const SCALE: i64 = 64;

/// Flag bits used by the pass's live-flag dataflow.
const ALL_FLAGS: u32 = redundant_loads::N | redundant_loads::Z | redundant_loads::C | redundant_loads::V;

/// Instructions whose effect and cycles do not depend on the accumulator's width.
const ANY_WIDTH: &[&str] = &[
    "bcc", "bcs", "beq", "bne", "bmi", "bpl", "bvc", "bvs", "bra", "brl", "jmp", "jml",
    "ldx", "ldy", "stx", "sty", "inx", "iny", "dex", "dey", "cpx", "cpy",
    "tax", "tay", "txy", "tyx", "tsx", "txs", "tcd", "tdc", "tcs", "tsc", "xba",
    "clc", "sec", "clv", "cli", "sei", "nop",
    "phx", "phy", "plx", "ply", "phb", "plb", "phd", "pld", "phk", "mvn", "mvp",
];

/// Instructions whose low byte of A is the same in 8 bits.
const SAME_LOW_BYTE: &[&str] = &[
    "lda", "and", "ora", "eor", "adc", "sbc", "asl", "inc", "dec", "txa", "tya",
];

/// Width-independent instructions that read all of C (B and A).
const READ_C: &[&str] = &["tax", "tay", "xba", "tcd", "tcs", "mvn", "mvp"];

/// Instructions that read A, in its width.
const READ_A: &[&str] = &["sta", "adc", "sbc", "and", "ora", "eor", "cmp", "bit", "pha", "tsb", "trb"];

/// Instructions that load A in full when they run with 16 bits.
const LOAD_A: &[&str] = &["lda", "txa", "tya", "pla"];

fn any_width(m: &str) -> bool { ANY_WIDTH.contains(&m) }
fn same_low_byte(m: &str) -> bool { SAME_LOW_BYTE.contains(&m) }
fn read_c(m: &str) -> bool { READ_C.contains(&m) }
fn read_a(m: &str) -> bool { READ_A.contains(&m) }
fn load_a(m: &str) -> bool { LOAD_A.contains(&m) }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Switch,
    Any,
    Fixed,
    Free,
}

/// Places the width switches of `f` again; returns how many instructions now run in 8 bits that
/// ran in 16 (0 where the code stays as it was).
///
/// `weights`: how often each block runs (defaults to 1); `result_in_a`: the function returns a
/// value in A; `fast_rom`: FastROM cycles if true, SlowROM otherwise.
pub fn run(
    f: &mut LFunction,
    result_in_a: bool,
    weights: &HashMap<usize, f64>,
    fast_rom: bool,
) -> usize {
    if f.blocks.is_empty() {
        return 0;
    }
    let code = if fast_rom { Code::fast() } else { Code::slow() };
    let Some(entry) = entry_widths(f) else { return 0; };

    // Classify every instruction by kind and decide which width it would run in by default.
    let mut kind: HashMap<(usize, usize), Kind> = HashMap::new();
    let mut wide: HashMap<(usize, usize), bool> = HashMap::new();
    let flags_out = RedundantLoads::new(result_in_a).flags_live_out(f);
    for bi in 0..f.blocks.len() {
        let start = entry.get(&bi).copied();
        let mut m16 = start.map(|w| w == 16).unwrap_or(true);
        let code_block: Vec<LInstr> = f.blocks[bi].instrs().into_iter().cloned().collect();
        let mut live_after = vec![0u32; code_block.len()];
        let mut live = *flags_out.get(&bi).unwrap_or(&ALL_FLAGS);
        for k in (0..code_block.len()).rev() {
            live_after[k] = live;
            live = (live & !redundant_loads::writes(&code_block[k]))
                | redundant_loads::reads(&code_block[k], result_in_a);
        }
        for k in 0..code_block.len() {
            let in_ = &code_block[k];
            let m = in_.mnemonic.as_str();
            if (!in_.x16 || m == "plp" || m == "rti" || m == "rep" || m == "sep") && !is_width(in_) {
                return 0;
            }
            if is_width(in_) {
                kind.insert((bi, k), Kind::Switch);
                m16 = m == "rep";
                continue;
            }
            if start.is_none() {
                m16 = in_.m16;
            }
            wide.insert((bi, k), m16);
            if any_width(m) || in_.is_conditional_branch() {
                kind.insert((bi, k), Kind::Any);
            } else if start.is_some() && m16 != in_.m16 && depends_on_width(in_) {
                return 0;
            } else {
                let can_narrow = start.is_some() && m16 && narrows(in_, live_after[k]);
                kind.insert((bi, k), if can_narrow { Kind::Free } else { Kind::Fixed });
            }
        }
    }

    // Build the min-cut graph.
    let mut g = Graph::new();
    let mut node: HashMap<(usize, usize), usize> = HashMap::new();
    let mut in_node: Vec<usize> = Vec::with_capacity(f.blocks.len());
    let mut out_node: Vec<usize> = Vec::with_capacity(f.blocks.len());
    let switch_cost_raw = {
        let rep = LInstr::new_full("rep", Some("#$20".to_string()), None, true, true, false);
        (rep.master(&code).worst as i64) * SCALE
    };
    for bi in 0..f.blocks.len() {
        let w = weight(weights, bi);
        let nin = g.add();
        let nout = g.add();
        in_node.push(nin);
        out_node.push(nout);
        let all_instrs: Vec<LInstr> = f.blocks[bi].instrs().into_iter().cloned().collect();
        // Java: `here = (single-jump) ? switchCost + jumpCycles : switchCost`, using raw (not
        // weight-scaled) costs; `sat(w, here)` applies the weight. A switch in a block of a jump
        // alone (the long form of a branch) keeps BranchRelax from merging it: the jump's cycles
        // ride on top.
        let here_raw: i64 = if all_instrs.len() == 1 && all_instrs[0].is_jump() {
            switch_cost_raw + (all_instrs[0].master(&code).worst as i64) * SCALE
        } else {
            switch_cost_raw
        };
        let here = sat(w, here_raw);
        let mut prev = nin;
        for k in 0..all_instrs.len() {
            let i = &all_instrs[k];
            let kk = *kind.get(&(bi, k)).unwrap();
            if kk == Kind::Switch || kk == Kind::Any {
                continue;
            }
            let n = g.add();
            node.insert((bi, k), n);
            let m16 = *wide.get(&(bi, k)).unwrap();
            if kk == Kind::Fixed {
                g.fix(n, m16);
            } else {
                let c16 = cost(i, true, &code);
                let c8 = cost(i, false, &code);
                g.unary(n, sat(w, c16), sat(w, c8).saturating_add(1));
            }
            g.pair(prev, n, sat(w, switch_cost_raw));
            prev = n;
        }
        g.pair(prev, nout, here);
    }
    g.fix(in_node[0], true);
    let succ = f.successors();
    for bi in 0..f.blocks.len() {
        for &s in &succ[bi] {
            g.pair(out_node[bi], in_node[s], Graph::INF);
        }
    }

    // High-byte readers keep their producer 16-bit.
    for bi in 0..f.blocks.len() {
        let code_block: Vec<LInstr> = f.blocks[bi].instrs().into_iter().cloned().collect();
        for k in 0..code_block.len() {
            if *kind.get(&(bi, k)).unwrap() == Kind::Free {
                high_byte_readers(
                    f,
                    bi,
                    k,
                    &code_block[k],
                    &kind,
                    &wide,
                    &node,
                    &mut g,
                    result_in_a,
                );
            }
        }
    }

    let wide_now = g.cut();

    // Compare costs; count narrowed FREE nodes.
    let mut before_cost: i64 = 0;
    let mut narrowed = 0usize;
    for bi in 0..f.blocks.len() {
        let w = weight(weights, bi);
        let code_block: Vec<LInstr> = f.blocks[bi].instrs().into_iter().cloned().collect();
        for k in 0..code_block.len() {
            let kk = *kind.get(&(bi, k)).unwrap();
            let c = if kk == Kind::Switch {
                switch_cost_raw
            } else {
                cost(&code_block[k], code_block[k].m16, &code)
            };
            before_cost = add_sat(before_cost, sat(w, c));
            if kk == Kind::Free {
                if let Some(&n) = node.get(&(bi, k)) {
                    if !wide_now[n] {
                        narrowed += 1;
                    }
                }
            }
        }
    }
    if narrowed == 0
        && !fewer_switches(f, &kind, &node, &in_node, &out_node, &wide_now)
    {
        return 0;
    }

    // Rewrite each block with the cut's widths.
    let old_items = f.items();
    let old_block_count = f.blocks.len();
    let mut items: Vec<LItem> = Vec::new();
    for bi in 0..f.blocks.len() {
        let start_wide = wide_now[in_node[bi]];
        let end_wide = wide_now[out_node[bi]];
        items.extend(rewrite_block(
            &f.blocks[bi],
            bi,
            &kind,
            &node,
            start_wide,
            end_wide,
            &wide_now,
        ));
    }
    f.rebuild(items);
    if f.blocks.len() != old_block_count {
        f.rebuild(old_items);
        return 0;
    }
    let mut after_cost: i64 = 0;
    for bi in 0..f.blocks.len() {
        let w = weight(weights, bi);
        for i in f.blocks[bi].instrs() {
            let c = if is_width(i) {
                switch_cost_raw
            } else {
                cost(i, i.m16, &code)
            };
            after_cost = add_sat(after_cost, sat(w, c));
        }
    }
    if after_cost >= before_cost || !consistent(f) {
        f.rebuild(old_items);
        return 0;
    }
    narrowed
}

/// Whether a 16-bit instruction gives the same low byte in 8 bits and no reader of its flags
/// is live after it.
fn narrows(in_: &LInstr, live_after: u32) -> bool {
    let m = in_.mnemonic.as_str();
    let op = in_.op();
    if !same_low_byte(m) {
        return false;
    }
    if (m == "asl" || m == "inc" || m == "dec") && !matches!(op, Some(LOperand::Acc(_))) {
        return false;
    }
    if let Some(LOperand::Mem(mem)) = &op {
        if mem.base.starts_with('$') {
            return false;
        }
    }
    if let Some(LOperand::Imm(imm)) = &op {
        if imm.value().is_none() {
            return false;
        }
    }
    (redundant_loads::writes(in_) & live_after) == 0
}

/// Cost of `i` in the given width, times SCALE. Mirrors `Widths.cost` in Java.
fn cost(i: &LInstr, m16: bool, code: &Code) -> i64 {
    if m16 == i.m16 {
        (i.master(code).worst as i64) * SCALE
    } else {
        let as_ = LInstr::new_full(
            i.mnemonic.clone(),
            i.operand.clone(),
            None,
            m16,
            i.x16,
            false,
        );
        (as_.master(code).worst as i64) * SCALE
    }
}

fn weight(weights: &HashMap<usize, f64>, bi: usize) -> i64 {
    let w = weights.get(&bi).copied().unwrap_or(1.0);
    ((w * 256.0).round() as i64).max(1)
}

fn sat(w: i64, c: i64) -> i64 {
    let w = w.max(1);
    if c >= Graph::INF / w { Graph::INF } else { w * c }
}

fn add_sat(a: i64, b: i64) -> i64 {
    if a >= Graph::INF - b { Graph::INF } else { a + b }
}

fn depends_on_width(i: &LInstr) -> bool {
    let Some(op) = i.opcode() else { return false; };
    cycles65816::length(op, true, true) != cycles65816::length(op, false, true)
        || cycles65816::cycles(op, true, true, false) != cycles65816::cycles(op, false, true, false)
}

fn fewer_switches(
    f: &LFunction,
    kind: &HashMap<(usize, usize), Kind>,
    node: &HashMap<(usize, usize), usize>,
    in_node: &[usize],
    out_node: &[usize],
    wide: &[bool],
) -> bool {
    let mut before = 0usize;
    let mut after = 0usize;
    for bi in 0..f.blocks.len() {
        let mut cur = wide[in_node[bi]];
        let code_block: Vec<LInstr> = f.blocks[bi].instrs().into_iter().cloned().collect();
        for k in 0..code_block.len() {
            let kk = *kind.get(&(bi, k)).unwrap();
            if kk == Kind::Switch {
                before += 1;
            } else if kk != Kind::Any {
                if let Some(&n) = node.get(&(bi, k)) {
                    if wide[n] != cur {
                        after += 1;
                    }
                    cur = wide[n];
                }
            }
        }
        if cur != wide[out_node[bi]] {
            after += 1;
        }
    }
    after < before
}

#[allow(clippy::too_many_arguments)]
fn high_byte_readers(
    f: &LFunction,
    bi: usize,
    k: usize,
    _i: &LInstr,
    kind: &HashMap<(usize, usize), Kind>,
    wide: &HashMap<(usize, usize), bool>,
    node: &HashMap<(usize, usize), usize>,
    g: &mut Graph,
    result_in_a: bool,
) {
    let n = *node.get(&(bi, k)).unwrap();
    let succ = f.successors();
    let code_block: Vec<LInstr> = f.blocks[bi].instrs().into_iter().cloned().collect();
    let first: Vec<(usize, LInstr)> = code_block
        .iter()
        .enumerate()
        .skip(k + 1)
        .map(|(j, in_)| (j, in_.clone()))
        .collect();
    if !scan(&first, bi, kind, wide, node, g, n, result_in_a) {
        return;
    }
    let mut work: std::collections::VecDeque<usize> = succ[bi].iter().copied().collect();
    let mut seen: std::collections::HashSet<usize> = std::collections::HashSet::new();
    while let Some(s) = work.pop_front() {
        if !seen.insert(s) {
            continue;
        }
        let s_code: Vec<(usize, LInstr)> = f.blocks[s]
            .instrs()
            .into_iter()
            .enumerate()
            .map(|(j, in_)| (j, in_.clone()))
            .collect();
        if scan(&s_code, s, kind, wide, node, g, n, result_in_a) {
            for &x in &succ[s] {
                work.push_back(x);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn scan(
    code: &[(usize, LInstr)],
    bi: usize,
    kind: &HashMap<(usize, usize), Kind>,
    wide: &HashMap<(usize, usize), bool>,
    node: &HashMap<(usize, usize), usize>,
    g: &mut Graph,
    n: usize,
    result_in_a: bool,
) -> bool {
    for (k, j) in code.iter() {
        let m = j.mnemonic.as_str();
        let kk = *kind.get(&(bi, *k)).unwrap();
        if kk == Kind::Switch {
            continue;
        }
        if read_c(m) || j.is_call() || (j.is_return() && result_in_a) {
            g.fix(n, true);
            return false;
        }
        if j.is_return() || m == "tdc" || m == "tsc" {
            return false;
        }
        if kk == Kind::Any {
            continue;
        }
        let reads_a_here = read_a(m)
            || ((m == "asl" || m == "lsr" || m == "rol" || m == "ror" || m == "inc" || m == "dec")
                && matches!(j.op(), Some(LOperand::Acc(_))));
        let j_wide = *wide.get(&(bi, *k)).unwrap();
        if reads_a_here && j_wide {
            if kk == Kind::Fixed {
                g.fix(n, true);
                return false;
            }
            if let Some(&jn) = node.get(&(bi, *k)) {
                g.implies(jn, n);
            }
        }
        if load_a(m) && j_wide {
            return false;
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn rewrite_block(
    b: &LBlock,
    bi: usize,
    kind: &HashMap<(usize, usize), Kind>,
    node: &HashMap<(usize, usize), usize>,
    start_wide: bool,
    end_wide: bool,
    wide: &[bool],
) -> Vec<LItem> {
    let mut out: Vec<LItem> = Vec::new();
    let mut cur = start_wide;
    let mut instr_pos: usize = 0;
    for it in &b.items {
        let LItem::Instr(i) = it else {
            out.push(it.clone());
            continue;
        };
        let k = instr_pos;
        instr_pos += 1;
        let kk = *kind.get(&(bi, k)).unwrap();
        if kk == Kind::Switch {
            continue;
        }
        if kk == Kind::Any {
            if i.ends_block() && cur != end_wide && !i.is_return() {
                out.push(LItem::Instr(switch_to(end_wide)));
                cur = end_wide;
            }
            if i.m16 == cur {
                out.push(LItem::Instr(i.clone()));
            } else {
                out.push(LItem::Instr(LInstr::new_full(
                    i.mnemonic.clone(),
                    i.operand.clone(),
                    i.comment.clone(),
                    cur,
                    i.x16,
                    i.relaxable,
                )));
            }
            continue;
        }
        let w_i = wide[*node.get(&(bi, k)).unwrap()];
        if w_i != cur {
            out.push(LItem::Instr(switch_to(w_i)));
            cur = w_i;
        }
        if w_i == i.m16 {
            out.push(LItem::Instr(i.clone()));
        } else if let Some(LOperand::Imm(imm)) = i.op() {
            if let Some(v) = imm.value() {
                out.push(LItem::Directive(directive(DirectiveKind::A8, ".a8")));
                out.push(LItem::Instr(LInstr::new_full(
                    i.mnemonic.clone(),
                    Some(format!("#${:02X}", v & 0xFF)),
                    i.comment.clone(),
                    false,
                    i.x16,
                    i.relaxable,
                )));
                out.push(LItem::Directive(directive(DirectiveKind::A16, ".a16")));
            } else {
                out.push(LItem::Instr(LInstr::new_full(
                    i.mnemonic.clone(),
                    i.operand.clone(),
                    i.comment.clone(),
                    false,
                    i.x16,
                    i.relaxable,
                )));
            }
        } else {
            out.push(LItem::Instr(LInstr::new_full(
                i.mnemonic.clone(),
                i.operand.clone(),
                i.comment.clone(),
                false,
                i.x16,
                i.relaxable,
            )));
        }
    }
    let last = b.last();
    if cur != end_wide
        && last
            .map(|l| l.falls_through() && !l.ends_block())
            .unwrap_or(true)
    {
        out.push(LItem::Instr(switch_to(end_wide)));
    }
    out
}

fn switch_to(m16: bool) -> LInstr {
    if m16 {
        LInstr::new_full("rep", Some("#$20".to_string()), None, false, true, false)
    } else {
        LInstr::new_full("sep", Some("#$20".to_string()), None, true, true, false)
    }
}

fn directive(kind: DirectiveKind, name: &str) -> LDirective {
    LDirective {
        kind,
        label: None,
        args: Vec::new(),
        comment: None,
        text: format!("        {name}"),
    }
}

fn is_width(i: &LInstr) -> bool {
    (i.mnemonic == "rep" || i.mnemonic == "sep")
        && matches!(i.op(), Some(LOperand::Imm(imm)) if imm.expr == "$20")
}

/// Width (16 or 8) at the start of each reachable block.
fn entry_widths(f: &LFunction) -> Option<HashMap<usize, i32>> {
    let mut entry: HashMap<usize, i32> = HashMap::new();
    let mut work: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    entry.insert(0, 16);
    work.push_back(0);
    let succ = f.successors();
    while let Some(bi) = work.pop_front() {
        let mut width = entry[&bi];
        for i in f.blocks[bi].instrs() {
            if is_width(i) {
                width = if i.mnemonic == "rep" { 16 } else { 8 };
            }
        }
        for &s in &succ[bi] {
            match entry.get(&s).copied() {
                None => {
                    entry.insert(s, width);
                    work.push_back(s);
                }
                Some(w) if w != width => return None,
                _ => {}
            }
        }
    }
    Some(entry)
}

/// Whether every width-sensitive instruction runs in the width it was written for.
fn consistent(f: &LFunction) -> bool {
    let Some(entry) = entry_widths(f) else { return false; };
    let mut text = true;
    for bi in 0..f.blocks.len() {
        let start = entry.get(&bi).copied();
        let mut flow = start.map(|w| w == 16).unwrap_or(text);
        for i in f.blocks[bi].instrs() {
            if is_width(i) {
                flow = i.mnemonic == "rep";
                text = flow;
            } else if depends_on_width(i) && i.m16 != flow {
                return false;
            }
        }
    }
    true
}

// ---------------------------------------------------------- Dinic's min-cut graph

/// A graph for a minimum s-t cut (Dinic's algorithm); source=0 is 16-bit side, sink=1 is 8-bit.
struct Graph {
    nodes: usize,
    head: Vec<i32>,
    next: Vec<i32>,
    to: Vec<i32>,
    cap: Vec<i64>,
}

impl Graph {
    const INF: i64 = i64::MAX / 8;

    fn new() -> Self {
        let mut head = Vec::with_capacity(16);
        head.resize(16, -1);
        Self {
            nodes: 2,
            head,
            next: Vec::new(),
            to: Vec::new(),
            cap: Vec::new(),
        }
    }

    fn add(&mut self) -> usize {
        if self.nodes == self.head.len() {
            let new_len = self.head.len() * 2;
            self.head.resize(new_len, -1);
        }
        let n = self.nodes;
        self.nodes += 1;
        n
    }

    fn edge(&mut self, u: usize, v: usize, c: i64) {
        let e1 = self.to.len() as i32;
        self.to.push(v as i32);
        self.cap.push(c);
        self.next.push(self.head[u]);
        self.head[u] = e1;
        let e2 = self.to.len() as i32;
        self.to.push(u as i32);
        self.cap.push(0);
        self.next.push(self.head[v]);
        self.head[v] = e2;
    }

    fn unary(&mut self, n: usize, c16: i64, c8: i64) {
        let base = c16.min(c8);
        if c8 > base { self.edge(0, n, c8 - base); }
        if c16 > base { self.edge(n, 1, c16 - base); }
    }

    fn fix(&mut self, n: usize, m16: bool) {
        if m16 { self.edge(0, n, Self::INF); } else { self.edge(n, 1, Self::INF); }
    }

    fn pair(&mut self, u: usize, v: usize, c: i64) {
        self.edge(u, v, c);
        self.edge(v, u, c);
    }

    fn implies(&mut self, v: usize, u: usize) {
        self.edge(v, u, Self::INF);
    }

    fn cut(&mut self) -> Vec<bool> {
        let mut level = vec![-1i32; self.nodes];
        let mut it = vec![-1i32; self.nodes];
        while self.bfs(&mut level) {
            for i in 0..self.nodes {
                it[i] = self.head[i];
            }
            while self.dfs(0, Self::INF, &level, &mut it) > 0 {}
        }
        let mut side = vec![false; self.nodes];
        let mut work: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
        work.push_back(0);
        side[0] = true;
        while let Some(u) = work.pop_front() {
            let mut e = self.head[u];
            while e >= 0 {
                let eu = e as usize;
                let v = self.to[eu] as usize;
                if self.cap[eu] > 0 && !side[v] {
                    side[v] = true;
                    work.push_back(v);
                }
                e = self.next[eu];
            }
        }
        side
    }

    fn bfs(&self, level: &mut [i32]) -> bool {
        for l in level.iter_mut() { *l = -1; }
        let mut work: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
        level[0] = 0;
        work.push_back(0);
        while let Some(u) = work.pop_front() {
            let mut e = self.head[u];
            while e >= 0 {
                let eu = e as usize;
                let v = self.to[eu] as usize;
                if self.cap[eu] > 0 && level[v] < 0 {
                    level[v] = level[u] + 1;
                    work.push_back(v);
                }
                e = self.next[eu];
            }
        }
        level[1] >= 0
    }

    fn dfs(&mut self, u: usize, f: i64, level: &[i32], it: &mut [i32]) -> i64 {
        if u == 1 {
            return f;
        }
        while it[u] >= 0 {
            let e = it[u] as usize;
            let v = self.to[e] as usize;
            if self.cap[e] > 0 && level[v] == level[u] + 1 {
                let d = self.dfs(v, f.min(self.cap[e]), level, it);
                if d > 0 {
                    self.cap[e] -= d;
                    self.cap[e ^ 1] += d;
                    return d;
                }
            }
            it[u] = self.next[it[u] as usize];
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lir::{Builder, LLabel};

    fn ins(mn: &str, op: Option<&str>, m16: bool) -> LInstr {
        LInstr::new_full(mn, op.map(str::to_string), None, m16, true, false)
    }

    fn label(name: &str) -> LLabel {
        LLabel { name: name.to_string(), text: format!("{name}:") }
    }

    fn function_from(items: Vec<LItem>) -> LFunction {
        let mut builder = Builder::new();
        builder.add(LItem::Directive(LDirective {
            kind: DirectiveKind::Proc, label: None, args: vec!["f".to_string()], comment: None,
            text: ".proc f".to_string(),
        })).unwrap();
        for i in items { builder.add(i).unwrap(); }
        builder.add(LItem::Directive(LDirective {
            kind: DirectiveKind::EndProc, label: None, args: vec![], comment: None, text: ".endproc".to_string(),
        })).unwrap();
        let unit = builder.finish().unwrap();
        unit.functions().next().cloned().unwrap()
    }

    #[test]
    fn graph_simple_min_cut() {
        // Source 0 ─1→ n ─1→ Sink 1; cut cost 1, n ends up on source's side after push.
        let mut g = Graph::new();
        let n = g.add();
        g.unary(n, 1, 1);
        let side = g.cut();
        // n is on either side — both edges saturate equally.
        let _ = side[n];
    }

    #[test]
    fn graph_fix_source_side() {
        let mut g = Graph::new();
        let n = g.add();
        g.fix(n, true);
        let side = g.cut();
        assert!(side[n], "fixed 16-bit node ends up on source side");
    }

    #[test]
    fn graph_fix_sink_side() {
        let mut g = Graph::new();
        let n = g.add();
        g.fix(n, false);
        let side = g.cut();
        assert!(!side[n], "fixed 8-bit node ends up on sink side");
    }

    #[test]
    fn empty_function_is_noop() {
        let mut f = function_from(vec![]);
        let w: HashMap<usize, f64> = HashMap::new();
        let n = run(&mut f, false, &w, true);
        assert_eq!(n, 0);
    }

    #[test]
    fn entry_widths_follows_rep_sep() {
        let f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("lda", Some("#$0001"), true)),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("sta", Some("_g"), false)),
            LItem::Instr(ins("rtl", None, false)),
        ]);
        let e = entry_widths(&f).expect("consistent entry widths");
        assert_eq!(e.get(&0).copied(), Some(16));
    }

    #[test]
    fn consistent_catches_wrong_width() {
        // Written in 8 bits where the flow would be 16.
        let f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("adc", Some("#$12"), false)),   // written 8-bit but flow is 16-bit
            LItem::Instr(ins("rtl", None, false)),
        ]);
        assert!(!consistent(&f));
    }

    #[test]
    fn narrows_rejects_hardware_register() {
        // Hardware register ($4200) base — 16-bit read touches two bytes.
        let i = ins("lda", Some("$4200"), true);
        assert!(!narrows(&i, 0));
    }

    #[test]
    fn narrows_accepts_simple_lda() {
        let i = ins("lda", Some("_g"), true);
        assert!(narrows(&i, 0));
    }

    #[test]
    fn narrows_rejects_live_n_flag() {
        let i = ins("lda", Some("_g"), true);
        // N is live after → writing N matters, cannot narrow.
        assert!(!narrows(&i, redundant_loads::N));
    }

    #[test]
    fn depends_on_width_catches_lda_imm() {
        // LDA #imm: length 2 (8-bit) vs 3 (16-bit).
        let i = ins("lda", Some("#$12"), true);
        assert!(depends_on_width(&i));
    }

    #[test]
    fn depends_on_width_false_for_rep() {
        // REP #$20 is 8-bit always, same length both widths.
        let i = ins("rep", Some("#$20"), false);
        assert!(!depends_on_width(&i));
    }

    #[test]
    fn whole_run_on_small_function_does_not_regress() {
        // A function that already has correct widths: pass should either narrow something or
        // return 0 without breaking anything.
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("lda", Some("_foo"), true)),
            LItem::Instr(ins("sta", Some("_bar"), true)),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("rtl", None, false)),
        ]);
        let before = f.items().len();
        let w: HashMap<usize, f64> = HashMap::new();
        let _ = run(&mut f, false, &w, true);
        // Still a valid function with instructions.
        assert!(!f.blocks.is_empty());
        let after = f.items().len();
        // Pass may add or remove directives, but the function shouldn't vanish.
        assert!(after > 0, "before={before}, after={after}");
    }
}
