//! A loop whose code needs A in 8 bits only runs in 8 bits from its entry to its exits — Rust
//! port of `dampf.lir.ByteLoops`.
//!
//! In `SEP #$20 / STZ t,X / REP #$20 / INX / CPX #n / BCC` the SEP moves before the loop and the
//! REP to where the loop is left, saving 6 cycles a round. See the Java javadoc for the full set
//! of guards: only instructions that do not care for the width or whose low byte is the same in
//! 8 bits run in the loop in 8 bits; no call, no return, no inner REP/SEP; A's high byte is not
//! read while the loop runs or after it.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::lir::passes::redundant_loads::{self, RedundantLoads};
use crate::lir::{DirectiveKind, LBlock, LDirective, LFunction, LInstr, LItem, LOperand};

/// Instructions whose effect does not depend on A's width (index regs stay 16-bit).
const ANY_WIDTH: &[&str] = &[
    "bcc", "bcs", "beq", "bne", "bmi", "bpl", "bvc", "bvs", "bra", "brl", "jmp", "ldx", "ldy",
    "stx", "sty", "inx", "iny", "dex", "dey", "cpx", "cpy", "tax", "tay", "txy", "tyx", "clc",
    "sec", "nop", "xba", "phx", "phy", "plx", "ply",
];
/// Instructions whose low byte of A is the same in 8 bits (given the carry), as in ByteStretches.
const SAME_LOW_BYTE: &[&str] = &[
    "lda", "and", "ora", "eor", "adc", "sbc", "asl", "inc", "dec", "txa", "tya",
];
/// Instructions that read the high byte of A whatever the width.
const READ_HIGH_BYTE: &[&str] = &["tax", "tay", "xba", "tcd", "tcs"];

/// Runs the pass; `result_in_a`: the function returns a value in A. Returns how many loops now
/// run in 8 bits.
pub fn run(f: &mut LFunction, result_in_a: bool) -> usize {
    let a = RedundantLoads::new(result_in_a);
    let mut changed = 0usize;
    for _ in 0..64 {
        if !once(f, &a) {
            break;
        }
        changed += 1;
    }
    changed
}

fn once(f: &mut LFunction, a: &RedundantLoads) -> bool {
    if f.blocks.is_empty() {
        return false;
    }
    let preds = redundant_loads::predecessors(f);
    let mut loops = loops_of(f, &preds);
    loops.sort_by(|x, y| y.len().cmp(&x.len())); // outermost (largest) first
    let mut flags_out: Option<HashMap<usize, u32>> = None;
    let mut a_live: Option<HashMap<usize, bool>> = None;
    for loop_ in loops {
        if flags_out.is_none() {
            flags_out = Some(a.flags_live_out(f));
            a_live = Some(a.a_live_out(f));
        }
        if convert(
            f,
            &loop_,
            &preds,
            flags_out.as_ref().unwrap(),
            a_live.as_ref().unwrap(),
            a,
        ) {
            let flat = f.items();
            f.rebuild(flat);
            return true;
        }
    }
    false
}

/// The natural loops of f, one per header. Each is the set of block indices that reach a back
/// edge to the header without passing it. Iterative DFS, matching Java's algorithm.
fn loops_of(f: &LFunction, preds: &HashMap<usize, Vec<usize>>) -> Vec<HashSet<usize>> {
    let succ_all = f.successors();
    let mut by_header: HashMap<usize, HashSet<usize>> = HashMap::new();
    let mut done: HashSet<usize> = HashSet::new();
    let mut on_stack: HashSet<usize> = HashSet::new();
    let mut stack: Vec<(usize, usize)> = Vec::new(); // (block_idx, next successor index)
    stack.push((0, 0));
    on_stack.insert(0);
    while let Some(&(b, k)) = stack.last() {
        let succ = &succ_all[b];
        if k == succ.len() {
            stack.pop();
            on_stack.remove(&b);
            done.insert(b);
            continue;
        }
        if let Some(top) = stack.last_mut() {
            top.1 = k + 1;
        }
        let s = succ[k];
        if on_stack.contains(&s) {
            let body = by_header.entry(s).or_insert_with(|| {
                let mut n = HashSet::new();
                n.insert(s);
                n
            });
            let mut work: VecDeque<usize> = VecDeque::new();
            if body.insert(b) {
                work.push_back(b);
            }
            while let Some(x) = work.pop_front() {
                if let Some(ps) = preds.get(&x) {
                    for &p in ps {
                        if body.insert(p) {
                            work.push_back(p);
                        }
                    }
                }
            }
        } else if !done.contains(&s) {
            stack.push((s, 0));
            on_stack.insert(s);
        }
    }
    by_header.into_values().collect()
}

fn convert(
    f: &mut LFunction,
    loop_: &HashSet<usize>,
    preds: &HashMap<usize, Vec<usize>>,
    flags_out: &HashMap<usize, u32>,
    a_live: &HashMap<usize, bool>,
    a: &RedundantLoads,
) -> bool {
    // Header: the single loop block entered from outside.
    let mut header: Option<usize> = None;
    let mut entries: Vec<usize> = Vec::new();
    for &b in loop_ {
        let empty: Vec<usize> = Vec::new();
        for &p in preds.get(&b).unwrap_or(&empty) {
            if !loop_.contains(&p) {
                if let Some(h) = header {
                    if h != b {
                        return false;
                    }
                }
                header = Some(b);
                entries.push(p);
            }
        }
    }
    if header.is_none() {
        return false;
    }

    // Walk every loop block; count switches, mark narrow instructions, check guards.
    let mut switches = 0usize;
    let mut reads_high = false;
    // store narrow instructions by (block_idx, local_instr_idx), since after a rebuild the
    // LInstr identity changes but position stays stable within our scan.
    let mut narrow: HashSet<(usize, usize)> = HashSet::new();
    for &bi in loop_ {
        let mut m16 = true;
        let instrs = f.blocks[bi].instrs();
        for (k, in_) in instrs.iter().enumerate() {
            if in_.m16 != m16 {
                return false; // the block does not start with 16 bits
            }
            let m = in_.mnemonic.as_str();
            if READ_HIGH_BYTE.contains(&m) {
                reads_high = true;
            }
            if m == "rep" || m == "sep" {
                if !is_width(in_) {
                    return false;
                }
                m16 = m == "rep";
                switches += 1;
            } else if m16 && !ANY_WIDTH.contains(&m) {
                if !narrows(&instrs, k) {
                    return false;
                }
                narrow.insert((bi, k));
            }
        }
        if !m16 {
            return false; // nor end with 8 bits
        }
    }
    if switches == 0 {
        return false;
    }
    // Entries: single successor (the header), falls-through or jump, end in 16-bit code.
    let succ_all = f.successors();
    for &p in &entries {
        let last = f.blocks[p].last().cloned();
        let one_succ = succ_all[p].len() == 1;
        let Some(l) = last.as_ref() else {
            return false;
        };
        if !one_succ || (!l.falls_through() && !l.is_jump()) || !ends_in_16(&f.blocks[p]) {
            return false;
        }
    }
    // Exits: reached from outside only by loop blocks; first instr is 16-bit (or empty).
    let mut exits: Vec<usize> = Vec::new();
    for &bi in loop_ {
        for &t in &succ_all[bi] {
            if !loop_.contains(&t) && !exits.contains(&t) {
                let empty: Vec<usize> = Vec::new();
                for &p in preds.get(&t).unwrap_or(&empty) {
                    if !loop_.contains(&p) {
                        return false;
                    }
                }
                let t_instrs = f.blocks[t].instrs();
                if !t_instrs.is_empty() && !t_instrs[0].m16 {
                    return false;
                }
                exits.push(t);
            }
        }
    }
    if !narrow.is_empty() {
        if reads_high {
            return false;
        }
        for &t in &exits {
            if a.a_live_at_start_bi(&f.blocks[t], a_live, t) {
                return false;
            }
        }
        for &bi in loop_ {
            let live_out = *flags_out.get(&bi).unwrap_or(
                &(redundant_loads::N | redundant_loads::Z | redundant_loads::C | redundant_loads::V),
            );
            let mut live = live_out;
            let code = f.blocks[bi].instrs();
            for k in (0..code.len()).rev() {
                let in_ = code[k];
                if narrow.contains(&(bi, k))
                    && (redundant_loads::writes(in_) & live) != 0
                {
                    return false;
                }
                live = (live & !redundant_loads::writes(in_))
                    | redundant_loads::reads(in_, a.result_in_a);
            }
        }
    }
    if !reads_back(f, loop_, &entries, &exits) {
        return false;
    }

    // Sorted loop block list for stable rewriting order.
    let mut loop_sorted: Vec<usize> = loop_.iter().copied().collect();
    loop_sorted.sort();

    // Rewrite loop bodies: drop switches, narrow marked instructions, otherwise flip to 8-bit.
    for &bi in &loop_sorted {
        let items = f.blocks[bi].items.clone();
        let mut new_items: Vec<LItem> = Vec::new();
        let mut instr_k = 0usize; // index among block instrs
        for it in items {
            match it {
                LItem::Instr(in_) => {
                    if is_width(&in_) {
                        instr_k += 1;
                        continue; // drop width switches
                    }
                    if narrow.contains(&(bi, instr_k)) {
                        if let Some(LOperand::Imm(imm)) = in_.op() {
                            let lo = imm.value().unwrap_or(0) & 0xFF;
                            let narrowed = LInstr::new_full(
                                in_.mnemonic.clone(),
                                Some(format!("#${:02X}", lo)),
                                in_.comment.clone(),
                                false,
                                in_.x16,
                                in_.relaxable,
                            );
                            new_items.push(LItem::Directive(directive(DirectiveKind::A8, ".a8")));
                            new_items.push(LItem::Instr(narrowed));
                            new_items.push(LItem::Directive(directive(DirectiveKind::A16, ".a16")));
                        } else {
                            // non-Imm narrow instruction: just flip m16
                            new_items.push(LItem::Instr(LInstr::new_full(
                                in_.mnemonic.clone(),
                                in_.operand.clone(),
                                in_.comment.clone(),
                                false,
                                in_.x16,
                                in_.relaxable,
                            )));
                        }
                    } else if in_.m16 {
                        new_items.push(LItem::Instr(LInstr::new_full(
                            in_.mnemonic.clone(),
                            in_.operand.clone(),
                            in_.comment.clone(),
                            false,
                            in_.x16,
                            in_.relaxable,
                        )));
                    } else {
                        new_items.push(LItem::Instr(in_));
                    }
                    instr_k += 1;
                }
                other => new_items.push(other),
            }
        }
        f.blocks[bi].items = new_items;
    }

    // Insert SEP #$20 before the fall-through/jump to the header in each entry.
    let mut entry_set: HashSet<usize> = HashSet::new();
    for p in &entries {
        if !entry_set.insert(*p) {
            continue;
        }
        let block = &mut f.blocks[*p];
        let last_x16 = block.last().map(|l| l.x16).unwrap_or(true);
        let falls_through = block.last().map(|l| l.falls_through()).unwrap_or(true);
        let at = if falls_through {
            block.items.len()
        } else {
            block
                .items
                .iter()
                .rposition(|i| matches!(i, LItem::Instr(_)))
                .unwrap_or(block.items.len())
        };
        block.items.insert(
            at,
            LItem::Instr(LInstr::new_full(
                "sep",
                Some("#$20".to_string()),
                None,
                true,
                last_x16,
                false,
            )),
        );
        drop_pairs(block);
    }

    // Insert REP #$20 at the start of each exit block (before any instruction).
    let mut exit_set: HashSet<usize> = HashSet::new();
    for t in &exits {
        if !exit_set.insert(*t) {
            continue;
        }
        let block = &mut f.blocks[*t];
        let first_x16 = block.instrs().first().map(|i| i.x16).unwrap_or(true);
        if block.instrs().is_empty() {
            block.items.push(LItem::Instr(LInstr::new_full(
                "rep",
                Some("#$20".to_string()),
                None,
                false,
                true,
                false,
            )));
        } else {
            let first_pos = block
                .items
                .iter()
                .position(|i| matches!(i, LItem::Instr(_)))
                .unwrap();
            block.items.insert(
                first_pos,
                LItem::Instr(LInstr::new_full(
                    "rep",
                    Some("#$20".to_string()),
                    None,
                    false,
                    first_x16,
                    false,
                )),
            );
        }
        drop_pairs(block);
    }
    true
}

/// Remove a width switch and the opposite one after it where only width-indifferent instructions
/// lie between (the REP/LDX/SEP a switch moved before a loop meets).
fn drop_pairs(b: &mut LBlock) {
    let mut k = 0usize;
    while k < b.items.len() {
        let w_info = match &b.items[k] {
            LItem::Instr(w) if is_width(w) => Some((w.mnemonic.clone(), w.m16)),
            _ => None,
        };
        let Some((w_mn, w_m16_before)) = w_info else {
            k += 1;
            continue;
        };
        let mut broke = false;
        let mut j = k + 1;
        while j < b.items.len() {
            match &b.items[j] {
                LItem::Instr(in_) if is_width(in_) => {
                    if in_.mnemonic != w_mn {
                        // run the instructions between in the width before the pair
                        for i_idx in (k + 1)..j {
                            if let LItem::Instr(x) = &b.items[i_idx] {
                                b.items[i_idx] = LItem::Instr(LInstr::new_full(
                                    x.mnemonic.clone(),
                                    x.operand.clone(),
                                    x.comment.clone(),
                                    w_m16_before,
                                    x.x16,
                                    x.relaxable,
                                ));
                            }
                        }
                        b.items.remove(j);
                        b.items.remove(k);
                        if k > 0 {
                            k -= 1;
                        }
                        broke = true;
                    }
                    break;
                }
                LItem::Instr(in_) if !ANY_WIDTH.contains(&in_.mnemonic.as_str()) => break,
                _ => j += 1,
            }
        }
        if !broke {
            k += 1;
        }
    }
}

/// Whether the 16-bit instruction at k gives the same low byte in 8 bits.
fn narrows(code: &[&LInstr], k: usize) -> bool {
    let in_ = code[k];
    let m = in_.mnemonic.as_str();
    let op = in_.op();
    if !SAME_LOW_BYTE.contains(&m) {
        return false;
    }
    if (m == "asl" || m == "inc" || m == "dec") && !matches!(op, Some(LOperand::Acc(_))) {
        return false;
    }
    if let Some(LOperand::Mem(mem)) = op.as_ref() {
        if mem.base.starts_with('$') {
            return false;
        }
    }
    if let Some(LOperand::Imm(imm)) = op.as_ref() {
        if imm.value().is_none() {
            return false;
        }
    }
    if m == "adc" || m == "sbc" {
        // Need a CLC/SEC in the block before k; any earlier C-write disqualifies.
        for j in (0..k).rev() {
            let p = code[j].mnemonic.as_str();
            if p == "clc" || p == "sec" {
                return true;
            }
            if (redundant_loads::writes(code[j]) & redundant_loads::C) != 0 {
                return false;
            }
        }
        return false;
    }
    true
}

/// Whether the text says the width of every instruction that depends on it after the change.
/// LParser (and ca65) follow REP/SEP in text order, not along block edges, so the loop's blocks
/// must come after its entry or one another in the text, and what follows them in the text must
/// start with a width switch (an exit) or not care.
fn reads_back(
    f: &LFunction,
    loop_: &HashSet<usize>,
    entries: &[usize],
    exits: &[usize],
) -> bool {
    let mut m16 = true;
    for (bi, b) in f.blocks.iter().enumerate() {
        let in_loop = loop_.contains(&bi);
        if exits.contains(&bi) {
            m16 = true; // the REP at its start
        }
        for i in b.instrs() {
            let m = i.mnemonic.as_str();
            if m == "rep" || m == "sep" {
                if !in_loop {
                    m16 = m == "rep";
                }
            } else if !ANY_WIDTH.contains(&m) {
                let i_m16 = if in_loop { false } else { i.m16 };
                if i_m16 != m16 {
                    return false;
                }
            }
        }
        if entries.contains(&bi) {
            m16 = false; // the SEP at its end
        }
    }
    true
}

/// Whether the block's code ends with 16 bits (its last width switch is a REP, or it has none
/// and starts so).
fn ends_in_16(b: &LBlock) -> bool {
    let code = b.instrs();
    if code.is_empty() {
        return false;
    }
    let mut m16 = code[0].m16;
    for in_ in &code {
        let m = in_.mnemonic.as_str();
        if m == "rep" || m == "sep" {
            if !is_width(in_) {
                return false;
            }
            m16 = m == "rep";
        }
    }
    m16
}

fn is_width(i: &LInstr) -> bool {
    if i.mnemonic != "rep" && i.mnemonic != "sep" {
        return false;
    }
    matches!(i.op(), Some(LOperand::Imm(k)) if k.expr == "$20")
}

fn directive(kind: DirectiveKind, name: &str) -> LDirective {
    LDirective {
        kind,
        label: None,
        args: Vec::new(),
        comment: None,
        text: format!("        {}", name),
    }
}

impl RedundantLoads {
    /// Whether A is read at the start of block `bi` (reads before writes in the block, then
    /// `a_live_out[bi]`).
    pub fn a_live_at_start_bi(
        &self,
        b: &LBlock,
        a_live_out: &HashMap<usize, bool>,
        bi: usize,
    ) -> bool {
        let mut live = *a_live_out.get(&bi).unwrap_or(&true);
        for i in b.instrs().into_iter().rev() {
            if writes_a(i) {
                live = false;
            }
            if self.reads_a_public(i) {
                live = true;
            }
        }
        live
    }

    /// Public variant of RedundantLoads' private `reads_a`.
    pub fn reads_a_public(&self, i: &LInstr) -> bool {
        let m = i.mnemonic.as_str();
        if m == "rtl" || m == "rts" {
            return self.result_in_a;
        }
        if m == "jsl" || m == "jsr" {
            return match i.op() {
                Some(LOperand::Label(l)) => l.name.starts_with("dampf_"),
                _ => true,
            };
        }
        if m == "lda" {
            return !i.m16;
        }
        if matches!(m, "inc" | "dec" | "asl" | "lsr" | "rol" | "ror") {
            return matches!(i.op(), None | Some(LOperand::Acc(_)));
        }
        !NO_A_FOR_LIVE.contains(&m)
    }
}

fn writes_a(i: &LInstr) -> bool {
    match i.mnemonic.as_str() {
        "lda" | "txa" | "tya" | "pla" | "tdc" | "tsc" => i.m16,
        _ => false,
    }
}

/// Mirror of `redundant_loads::NO_A` for the public reads_a used here. Kept local because the
/// private module constant is not re-exported.
const NO_A_FOR_LIVE: &[&str] = &[
    "ldx", "ldy", "stx", "sty", "stz", "inx", "iny", "dex", "dey", "cpx", "cpy", "txy", "tyx",
    "tsx", "txs", "clc", "sec", "cli", "sei", "clv", "rep", "sep", "bra", "brl", "jmp", "jml",
    "beq", "bne", "bcc", "bcs", "bmi", "bpl", "bvc", "bvs", "nop", "phx", "phy", "plx", "ply",
    "txa", "tya", "pla", "tdc", "tsc",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lir::{Builder, LDirective, LLabel};

    fn ins(mn: &str, op: Option<&str>, m16: bool) -> LInstr {
        LInstr::new_full(mn, op.map(str::to_string), None, m16, true, false)
    }

    fn label(name: &str) -> LLabel {
        LLabel { name: name.to_string(), text: format!("{name}:") }
    }

    fn function_from(items: Vec<LItem>) -> LFunction {
        let mut builder = Builder::new();
        builder
            .add(LItem::Directive(LDirective {
                kind: DirectiveKind::Proc,
                label: None,
                args: vec!["f".to_string()],
                comment: None,
                text: ".proc f".to_string(),
            }))
            .unwrap();
        for i in items {
            builder.add(i).unwrap();
        }
        builder
            .add(LItem::Directive(LDirective {
                kind: DirectiveKind::EndProc,
                label: None,
                args: vec![],
                comment: None,
                text: ".endproc".to_string(),
            }))
            .unwrap();
        let unit = builder.finish().unwrap();
        unit.functions().next().cloned().unwrap()
    }

    /// loops_of: a tight self-loop at block 1, header found.
    #[test]
    fn natural_loop_detected() {
        // b0: ldx #n ; bra head
        // b1 (head): dex ; cpx #0 ; bne head
        // b2: rtl
        let mut f = function_from(vec![
            LItem::Instr(ins("ldx", Some("#$0005"), true)),
            LItem::Instr(ins("bra", Some("head"), true)),
            LItem::Label(label("head")),
            LItem::Instr(ins("dex", None, true)),
            LItem::Instr(ins("cpx", Some("#$0000"), true)),
            LItem::Instr(ins("bne", Some("head"), true)),
            LItem::Instr(ins("rtl", None, true)),
        ]);
        let preds = redundant_loads::predecessors(&f);
        let loops = loops_of(&f, &preds);
        assert_eq!(loops.len(), 1);
        assert!(loops[0].contains(&f.block_index("head").unwrap()));
        // run touches nothing in this shape: no REP/SEP inside the loop, switches == 0.
        let changed = run(&mut f, false);
        assert_eq!(changed, 0);
    }

    /// endsIn16: a block with a REP at the end ends in 16-bit.
    #[test]
    fn ends_in_16_tracks_width_switches() {
        let f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("rtl", None, true)),
        ]);
        assert!(ends_in_16(&f.blocks[0]));

        let f2 = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("rtl", None, false)),
        ]);
        assert!(!ends_in_16(&f2.blocks[0]));
    }

    /// narrows: ADC with a CLC before it narrows; without it, no.
    #[test]
    fn narrows_adc_needs_clc_before() {
        let f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("clc", None, true)),
            LItem::Instr(ins("adc", Some("#$0001"), true)),
            LItem::Instr(ins("rtl", None, true)),
        ]);
        let code = f.blocks[0].instrs();
        // adc is at index 1 within instrs (clc first)
        assert!(narrows(&code, 1));

        let f2 = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("adc", Some("#$0001"), true)),
            LItem::Instr(ins("rtl", None, true)),
        ]);
        let code2 = f2.blocks[0].instrs();
        assert!(!narrows(&code2, 0));
    }

    /// drop_pairs: SEP ; LDX ; REP collapses when the SEP/REP are the two to drop.
    #[test]
    fn drop_pairs_collapses_mismatched_switches() {
        // Before: REP ; NOP ; SEP (LDX between would be ANY_WIDTH too). The REP and SEP are
        // opposite, with a width-indifferent nop between: both go.
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("ldx", Some("#$0000"), true)),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("rtl", None, false)),
        ]);
        drop_pairs(&mut f.blocks[0]);
        let mnems: Vec<_> = f.blocks[0]
            .instrs()
            .iter()
            .map(|i| i.mnemonic.clone())
            .collect();
        assert_eq!(mnems, vec!["ldx", "rtl"]);
    }

    /// Loop with an inner SEP/STZ-indexed/REP pair should move the SEP before the loop and the
    /// REP to the exit. This matches the Java javadoc's clearing-loop example.
    #[test]
    fn simple_loop_converts() {
        // b0 (entry): ldx #0 ; bra head
        // b1 (head): sep #$20 ; stz t,x ; rep #$20 ; inx ; cpx #n ; bne head
        // b2 (exit): rtl
        let mut f = function_from(vec![
            LItem::Instr(ins("ldx", Some("#$0000"), true)),
            LItem::Instr(ins("bra", Some("head"), true)),
            LItem::Label(label("head")),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("stz", Some("a:_t,x"), false)),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("inx", None, true)),
            LItem::Instr(ins("cpx", Some("#$0005"), true)),
            LItem::Instr(ins("bne", Some("head"), true)),
            LItem::Instr(ins("rtl", None, true)),
        ]);
        let n = run(&mut f, false);
        assert_eq!(n, 1, "the loop should convert");
        // Entry block now ends with SEP ; BRA head
        let entry = &f.blocks[0];
        let entry_mnems: Vec<_> = entry.instrs().iter().map(|i| i.mnemonic.clone()).collect();
        assert_eq!(entry_mnems, vec!["ldx", "sep", "bra"]);
        // Loop head: no inner REP/SEP left (switches dropped)
        let head_idx = f.block_index("head").unwrap();
        let head_mnems: Vec<_> = f.blocks[head_idx]
            .instrs()
            .iter()
            .map(|i| i.mnemonic.clone())
            .collect();
        assert_eq!(head_mnems, vec!["stz", "inx", "cpx", "bne"]);
        // Exit (rtl's block) now starts with REP #$20
        let exit_block = f
            .blocks
            .iter()
            .find(|b| b.instrs().iter().any(|i| i.mnemonic == "rtl"))
            .unwrap();
        let exit_mnems: Vec<_> = exit_block.instrs().iter().map(|i| i.mnemonic.clone()).collect();
        assert_eq!(exit_mnems, vec!["rep", "rtl"]);
    }

    /// A simple loop that opens/closes in 8-bit around an unknown-immediate body should NOT be
    /// converted (no width switches inside the loop, switches==0).
    #[test]
    fn no_switches_no_conversion() {
        let mut f = function_from(vec![
            LItem::Instr(ins("ldx", Some("#$0005"), true)),
            LItem::Instr(ins("bra", Some("head"), true)),
            LItem::Label(label("head")),
            LItem::Instr(ins("dex", None, true)),
            LItem::Instr(ins("cpx", Some("#$0000"), true)),
            LItem::Instr(ins("bne", Some("head"), true)),
            LItem::Instr(ins("rtl", None, true)),
        ]);
        let n = run(&mut f, false);
        assert_eq!(n, 0);
    }
}
