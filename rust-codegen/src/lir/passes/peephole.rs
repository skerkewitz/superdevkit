//! Peephole rules — Rust port of `dampf.lir.Peephole`.
//!
//! Each rule looks only at neighbouring instructions in one block. The rules:
//! - `STA p / LDX p` → `STA p / TAX` (same N/Z, 2 cycles cheaper), likewise for LDY/TAY.
//! - `k × LSR A / m × ASL A, m > k` → `AND #mask / (m - k) × ASL A`.
//! - `REP #$20 / SEP #$20` with A already 8-bit: both go.
//! - `CMP #0`, `CPX #0`, `CPY #0` whose flags describe the register already and whose C is not
//!   read: dropped. X/Y loads between the setter of A's flags and such a CMP #0 move above it
//!   first.
//! - `LDA x / XBA / AND #$00FF` → `LDA x+1 / AND #$00FF` (the high byte of the word at x is at x+1).

use dampf_rs::collections::HashMap;
use std::collections::VecDeque;

use crate::lir::passes::redundant_loads::{self, RedundantLoads};
use crate::lir::{LFunction, LInstr, LItem, LOperand, Mem, Width};
use crate::snes;

const FRAME: &str = crate::lir::operand::FRAME;

/// Peephole pass. Runs with the main code's absolute-frame symbol (`dampf_frame`) by default.
pub struct Peephole {
    absolute_frame: String,
}

impl Default for Peephole {
    fn default() -> Self {
        Self { absolute_frame: FRAME.to_string() }
    }
}

impl Peephole {
    pub fn new() -> Self {
        Self::default()
    }

    /// Variant for an interrupt context, whose direct-page symbol is `dampf_frame_irq` etc.
    pub fn with_absolute_frame(absolute_frame: impl Into<String>) -> Self {
        Self { absolute_frame: absolute_frame.into() }
    }

    /// Applies the rules; returns how many places changed.
    pub fn run(&self, f: &mut LFunction) -> usize {
        let mut changed = 0usize;
        for bi in 0..f.blocks.len() {
            let mut k = 0usize;
            while k < f.blocks[bi].items.len() {
                if matches!(f.blocks[bi].items[k], LItem::Instr(_)) {
                    changed += self.apply(&mut f.blocks[bi].items, k);
                }
                k += 1;
            }
        }
        if changed > 0 {
            let flat = f.items();
            f.rebuild(flat);
        }
        changed + compare_with_zero(f)
    }

    /// The rules at the instruction at `k`; returns 1 if one applied, 0 otherwise.
    fn apply(&self, items: &mut Vec<LItem>, k: usize) -> usize {
        let in_ = match &items[k] {
            LItem::Instr(ins) => ins.clone(),
            _ => return 0,
        };
        let next = next_instrs(items, k, 3);
        let n1 = next.first().map(|&j| match &items[j] {
            LItem::Instr(i) => i.clone(),
            _ => unreachable!(),
        });

        // STA p / LDX p → STA p / TAX ; LDY p → TAY
        if let Some(n1) = &n1 {
            if in_.mnemonic == "sta"
                && in_.m16
                && n1.x16
                && n1.m16
                && (n1.mnemonic == "ldx" || n1.mnemonic == "ldy")
                && n1.op().is_some()
                && n1.op() == in_.op()
                && plain(&in_.op().unwrap())
            {
                let t = if n1.mnemonic == "ldx" { "tax" } else { "tay" };
                items[next[0]] = LItem::Instr(LInstr::new_full(
                    t,
                    None,
                    n1.comment.clone(),
                    true,
                    true,
                    false,
                ));
                return 1;
            }
            // REP #$20 / SEP #$20 with 8-bit A before
            if is_width_rep_sep(&in_, "rep") && !in_.m16 && is_width_rep_sep(n1, "sep") {
                items.remove(next[0]);
                items.remove(k);
                return 1;
            }
        }
        // LDA x / XBA / AND #$00FF → LDA x+1 / AND #$00FF
        if next.len() >= 2 {
            if let (Some(n1), Some(LItem::Instr(n2))) = (n1.as_ref(), items.get(next[1])) {
                let n2 = n2.clone();
                if in_.mnemonic == "lda"
                    && in_.m16
                    && n1.mnemonic == "xba"
                    && n2.mnemonic == "and"
                    && n2.m16
                    && matches!(n2.op(), Some(LOperand::Imm(ref k)) if k.expr == "$00FF")
                {
                    if let Some(op) = in_.op() {
                        if let Some(high) = self.plus_one(&op) {
                            items.remove(next[0]);
                            items[k] = LItem::Instr(in_.with_operand(high));
                            return 1;
                        }
                    }
                }
            }
        }
        // k × LSR A / m × ASL A, m > k
        if is_shift(&in_, "lsr") {
            let mut run: Vec<usize> = Vec::new();
            let mut j: isize = k as isize;
            while j >= 0 {
                let Some(LItem::Instr(s)) = items.get(j as usize) else { break };
                if !is_shift(s, "lsr") {
                    break;
                }
                run.push(j as usize);
                j = next_instr(items, j as usize).map_or(-1, |n| n as isize);
            }
            let lsr = run.len();
            let mut asl = 0usize;
            while j >= 0 {
                let Some(LItem::Instr(s)) = items.get(j as usize) else { break };
                if !is_shift(s, "asl") {
                    break;
                }
                run.push(j as usize);
                asl += 1;
                j = next_instr(items, j as usize).map_or(-1, |n| n as isize);
            }
            if asl > lsr {
                let mask: u64 = 0xFFFF & !((1u64 << lsr) - 1);
                let and = LInstr::new_full(
                    "and",
                    Some(format!("#${:04X}", mask)),
                    in_.comment.clone(),
                    true,
                    in_.x16,
                    false,
                );
                let drop_count = 2 * lsr - 1;
                let drops: Vec<usize> = run[1..=drop_count].to_vec();
                items[k] = LItem::Instr(and);
                let mut drops_sorted = drops;
                drops_sorted.sort_unstable_by(|a, b| b.cmp(a));
                for d in drops_sorted {
                    items.remove(d);
                }
                return 1;
            }
        }
        0
    }

    /// The operand of the byte after x, or `None` if it cannot be written.
    fn plus_one(&self, x: &LOperand) -> Option<String> {
        let LOperand::Mem(m) = x else { return None };
        if m.indirect || m.base.starts_with('$') {
            return None;
        }
        let mut width = m.width;
        let offset = m.offset + 1;
        if width == Width::Dp {
            if !m.frame() || m.index != crate::lir::Index::None {
                return None; // only direct-page frame places are known to have room
            }
            width = if snes::in_direct_page(offset, 2) {
                Width::Dp
            } else {
                Width::Abs
            };
            if width == Width::Abs {
                return Some(
                    Mem::new(width, self.absolute_frame.clone(), offset, m.index, false).text(),
                );
            }
        }
        Some(Mem::new(width, m.base.clone(), offset, m.index, false).text())
    }
}

// --- compare-with-zero rule ----------------------------------------------------------------

/// What N and Z describe: a register in a width (several when they hold the same value).
const A8: u32 = 1;
const A16: u32 = 2;
const X8: u32 = 4;
const X16: u32 = 8;
const Y8: u32 = 16;
const Y16: u32 = 32;

fn a_mask(m16: bool) -> u32 {
    if m16 { A16 } else { A8 }
}
fn x_mask(x16: bool) -> u32 {
    if x16 { X16 } else { X8 }
}
fn y_mask(x16: bool) -> u32 {
    if x16 { Y16 } else { Y8 }
}

fn compare_with_zero(f: &mut LFunction) -> usize {
    let moved = index_ops_above(f);
    if moved > 0 {
        let flat = f.items();
        f.rebuild(flat);
    }
    let in_ = described_at_entry(f);
    let out = RedundantLoads::default().flags_live_out(f);
    let mut removed = 0usize;
    for bi in 0..f.blocks.len() {
        // Flag live-after per instruction, keyed by (block_idx, item_index_within_block).
        // Walk backwards.
        let items = f.blocks[bi].items.clone();
        let mut live_after: Vec<u32> = vec![0; items.len()];
        let mut live = *out.get(&bi).unwrap_or(
            &(redundant_loads::N | redundant_loads::Z | redundant_loads::C | redundant_loads::V),
        );
        for k in (0..items.len()).rev() {
            if let LItem::Instr(ins) = &items[k] {
                live_after[k] = live;
                live = (live & !redundant_loads::writes(ins)) | redundant_loads::reads(ins, true);
            }
        }
        let mut s = *in_.get(&bi).unwrap_or(&0);
        let mut out_items = items.clone();
        let mut k = 0usize;
        while k < out_items.len() {
            let LItem::Instr(ins) = &out_items[k] else {
                k += 1;
                continue;
            };
            let need = with_zero(ins);
            if need != 0 && (s & need) != 0 && (live_after[k] & redundant_loads::C) == 0 {
                out_items.remove(k);
                live_after.remove(k);
                removed += 1;
                continue;
            }
            s = describes(ins, s);
            k += 1;
        }
        if out_items != items {
            f.blocks[bi].items = out_items;
        }
    }
    if removed > 0 {
        let flat = f.items();
        f.rebuild(flat);
    }
    moved + removed
}

/// For CMP #0 / CPX #0 / CPY #0: the register and width it tests; else 0.
fn with_zero(i: &LInstr) -> u32 {
    let Some(LOperand::Imm(k)) = i.op() else {
        return 0;
    };
    if k.value() != Some(0) {
        return 0;
    }
    match i.mnemonic.as_str() {
        "cmp" => a_mask(i.m16),
        "cpx" => x_mask(i.x16),
        "cpy" => y_mask(i.x16),
        _ => 0,
    }
}

/// What N and Z describe after `i`, from what they described before (`s`).
fn describes(i: &LInstr, s: u32) -> u32 {
    let m = i.m16;
    let w = i.x16;
    let same = m == w;
    match i.mnemonic.as_str() {
        "lda" | "and" | "ora" | "eor" | "adc" | "sbc" | "pla" => a_mask(m),
        "asl" | "lsr" | "rol" | "ror" | "inc" | "dec" => {
            if matches!(i.op(), Some(LOperand::Acc(_))) {
                a_mask(m)
            } else {
                0
            }
        }
        "xba" => A8, // the new low byte, in any width
        "tdc" | "tcd" => A16,
        "cmp" | "cpx" | "cpy" => with_zero(i),
        "txa" => a_mask(m) | if same { x_mask(w) } else { 0 },
        "tya" => a_mask(m) | if same { y_mask(w) } else { 0 },
        "tax" => x_mask(w) | if same { a_mask(m) } else { 0 },
        "tay" => y_mask(w) | if same { a_mask(m) } else { 0 },
        "ldx" | "inx" | "dex" | "plx" | "tsx" => x_mask(w),
        "ldy" | "iny" | "dey" | "ply" => y_mask(w),
        "tyx" | "txy" => x_mask(w) | y_mask(w),
        "sta" | "stx" | "sty" | "stz" | "pha" | "phx" | "phy" | "phb" | "phd" | "phk" | "php"
        | "clc" | "sec" | "clv" | "nop" | "txs" | "tcs" | "bra" | "brl" | "jmp" | "jml" | "beq"
        | "bne" | "bmi" | "bpl" | "bcc" | "bcs" | "bvc" | "bvs" => s,
        "rep" | "sep" => {
            if let Some(LOperand::Imm(k)) = i.op() {
                if k.value().map_or(false, |v| (v & 0x82) == 0) {
                    s
                } else {
                    0
                }
            } else {
                0
            }
        }
        _ => 0,
    }
}

/// What N and Z describe at the start of each block, on every way there (nothing at the entry).
fn described_at_entry(f: &LFunction) -> HashMap<usize, u32> {
    let mut map: HashMap<usize, u32> = HashMap::default();
    if f.blocks.is_empty() {
        return map;
    }
    map.insert(0, 0);
    let mut work: VecDeque<usize> = VecDeque::new();
    work.push_back(0);
    let succ = f.successors();
    while let Some(bi) = work.pop_front() {
        let mut s = *map.get(&bi).unwrap_or(&0);
        for i in f.blocks[bi].instrs() {
            s = describes(i, s);
        }
        for &t in &succ[bi] {
            let was = map.get(&t).copied();
            let now = if t == 0 { 0 } else { was.map_or(s, |w| w & s) };
            if was.is_none() || Some(now) != was {
                map.insert(t, now);
                if !work.contains(&t) {
                    work.push_back(t);
                }
            }
        }
    }
    map
}

// --- indexOpsAbove -------------------------------------------------------------------------

/// LDA x / LDX #k / CMP #0: move the index loads above the LDA so that CMP #0 can go.
fn index_ops_above(f: &mut LFunction) -> usize {
    let mut moved = 0usize;
    for bi in 0..f.blocks.len() {
        let mut k = 0usize;
        while k < f.blocks[bi].items.len() {
            let cmp = match &f.blocks[bi].items[k] {
                LItem::Instr(i) if i.mnemonic == "cmp" && with_zero(i) != 0 => i.clone(),
                _ => {
                    k += 1;
                    continue;
                }
            };
            let items = &f.blocks[bi].items;
            let mut between: Vec<usize> = Vec::new();
            let mut stores: Vec<LInstr> = Vec::new();
            let mut writes: u32 = 0;
            let mut j: isize = k as isize - 1;
            let mut setter_idx: isize = -1;
            let mut hit_label = false;
            while j >= 0 {
                match &items[j as usize] {
                    LItem::Label(_) => {
                        hit_label = true;
                        break;
                    }
                    LItem::Instr(p) => {
                        let wr = index_only(p);
                        if wr != 0 {
                            between.push(j as usize);
                            writes |= wr;
                        } else if is_store(p) {
                            stores.push(p.clone());
                        } else {
                            setter_idx = j;
                            break;
                        }
                    }
                    _ => {}
                }
                j -= 1;
            }
            if hit_label {
                k += 1;
                continue;
            }
            if setter_idx < 0 {
                k += 1;
                continue;
            }
            let setter = if let LItem::Instr(i) = &items[setter_idx as usize] {
                i.clone()
            } else {
                k += 1;
                continue;
            };
            if between.is_empty()
                || setter.m16 != cmp.m16
                || describes(&setter, 0) != a_mask(cmp.m16)
                || !only_a(&setter)
                || (index_reads(&setter) & writes) != 0
                || !crosses(&between, items, &stores, writes)
            {
                k += 1;
                continue;
            }
            // Move: from the last up (the indexes before stay in order).
            let mut group: Vec<LItem> = Vec::new();
            let mut sorted = between.clone();
            sorted.sort_unstable();
            // Collect in increasing index order, then remove from highest to lowest.
            for &at in &sorted {
                group.push(items[at].clone());
            }
            let items = &mut f.blocks[bi].items;
            for &at in sorted.iter().rev() {
                items.remove(at);
            }
            let insert_at = setter_idx as usize;
            // Reinsert in original relative order at setter_idx.
            for (off, it) in group.into_iter().enumerate() {
                items.insert(insert_at + off, it);
            }
            moved += 1;
            k += 1;
        }
    }
    moved
}

fn is_store(i: &LInstr) -> bool {
    matches!(i.mnemonic.as_str(), "sta" | "stz" | "stx" | "sty")
}

/// Whether the index loads at `moved` can go above the stores.
fn crosses(moved: &[usize], items: &[LItem], stores: &[LInstr], writes: u32) -> bool {
    for st in stores {
        let reads = index_reads(st)
            | if st.mnemonic == "stx" { 1 } else { 0 }
            | if st.mnemonic == "sty" { 2 } else { 0 };
        if (reads & writes) != 0 {
            return false;
        }
        for &at in moved {
            let LItem::Instr(ind) = &items[at] else { continue };
            let Some(LOperand::Mem(load)) = ind.op() else { continue };
            let bad = match st.op() {
                Some(LOperand::Mem(to)) => {
                    to.index != crate::lir::Index::None
                        || to.indirect
                        || to.base != load.base
                        || (to.offset - load.offset).abs() < 2
                }
                _ => true,
            };
            if bad {
                return false;
            }
        }
    }
    true
}

/// For a load or transfer that writes only X or Y (and N and Z) and reads no A: which (1 X, 2 Y); else 0.
fn index_only(i: &LInstr) -> u32 {
    let source = match i.op() {
        None | Some(LOperand::Imm(_)) => true,
        Some(LOperand::Mem(m)) => m.frame() && !m.indirect,
        _ => false,
    };
    match i.mnemonic.as_str() {
        "ldx" => {
            if source {
                1
            } else {
                0
            }
        }
        "ldy" => {
            if source {
                2
            } else {
                0
            }
        }
        "inx" | "dex" | "tyx" => 1,
        "iny" | "dey" | "txy" => 2,
        _ => 0,
    }
}

/// Whether i writes only A (and flags).
fn only_a(i: &LInstr) -> bool {
    match i.mnemonic.as_str() {
        "lda" | "and" | "ora" | "eor" | "adc" | "sbc" => true,
        "asl" | "lsr" | "rol" | "ror" | "inc" | "dec" => matches!(i.op(), Some(LOperand::Acc(_))),
        _ => false,
    }
}

/// The index registers an instruction's operand reads (1 X, 2 Y).
fn index_reads(i: &LInstr) -> u32 {
    let t = i.operand.as_deref().unwrap_or("").to_lowercase().replace(' ', "");
    (if t.contains(",x") { 1 } else { 0 }) | (if t.contains(",y") { 2 } else { 0 })
}

// --- shared helpers ------------------------------------------------------------------------

fn is_shift(i: &LInstr, m: &str) -> bool {
    i.mnemonic == m && matches!(i.op(), Some(LOperand::Acc(_))) && i.m16
}

fn is_width_rep_sep(i: &LInstr, m: &str) -> bool {
    i.mnemonic == m
        && matches!(i.op(), Some(LOperand::Imm(k)) if k.expr == "$20")
}

/// A plain memory operand (not indexed, not indirect, not an immediate).
fn plain(op: &LOperand) -> bool {
    match op {
        LOperand::Mem(m) => m.index == crate::lir::Index::None && !m.indirect,
        LOperand::Raw(r) => !r.text.starts_with('(') && !r.text.contains(','),
        LOperand::Acc(_) => true,
        _ => false,
    }
}

fn next_instr(items: &[LItem], k: usize) -> Option<usize> {
    for j in (k + 1)..items.len() {
        match &items[j] {
            LItem::Instr(_) => return Some(j),
            LItem::Label(_) => return None,
            _ => continue,
        }
    }
    None
}

fn next_instrs(items: &[LItem], k: usize, n: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut j = k;
    while out.len() < n {
        match next_instr(items, j) {
            Some(idx) => {
                out.push(idx);
                j = idx;
            }
            None => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lir::{Builder, DirectiveKind, LDirective, LLabel};

    fn ins(mn: &str, op: Option<&str>) -> LInstr {
        LInstr::new_full(mn, op.map(str::to_string), None, true, true, false)
    }

    fn ins8(mn: &str, op: Option<&str>) -> LInstr {
        LInstr::new_full(mn, op.map(str::to_string), None, false, true, false)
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

    /// STA p / LDX p → STA p / TAX
    #[test]
    fn sta_ldx_becomes_sta_tax() {
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("lda", Some("_a"))),
            LItem::Instr(ins("sta", Some("_p"))),
            LItem::Instr(ins("ldx", Some("_p"))),
            LItem::Instr(ins("rtl", None)),
        ]);
        let n = Peephole::new().run(&mut f);
        assert!(n >= 1);
        let mnems: Vec<_> = f.instrs().iter().map(|i| i.mnemonic.clone()).collect();
        assert_eq!(mnems, vec!["lda", "sta", "tax", "rtl"]);
    }

    /// REP #$20 / SEP #$20 with 8-bit A before: both go.
    #[test]
    fn rep_sep_both_go_when_already_8bit() {
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins8("rep", Some("#$20"))), // m16=false (A is 8-bit before REP)
            LItem::Instr(ins("sep", Some("#$20"))),  // m16=true (A is 16-bit before SEP)
            LItem::Instr(ins8("sta", Some("_p"))),
            LItem::Instr(ins8("rtl", None)),
        ]);
        let n = Peephole::new().run(&mut f);
        assert!(n >= 1);
        let mnems: Vec<_> = f.instrs().iter().map(|i| i.mnemonic.clone()).collect();
        assert_eq!(mnems, vec!["sta", "rtl"]);
    }

    /// 2 × LSR A / 3 × ASL A → AND #$FFFC / ASL A
    #[test]
    fn lsr_asl_folds_to_and_mask() {
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("lsr", Some("a"))),
            LItem::Instr(ins("lsr", Some("a"))),
            LItem::Instr(ins("asl", Some("a"))),
            LItem::Instr(ins("asl", Some("a"))),
            LItem::Instr(ins("asl", Some("a"))),
            LItem::Instr(ins("rtl", None)),
        ]);
        let n = Peephole::new().run(&mut f);
        assert!(n >= 1);
        let items: Vec<_> = f.instrs().iter().map(|i| (i.mnemonic.clone(), i.operand.clone())).collect();
        // Expect: and #$FFFC ; asl a ; rtl
        assert!(items.iter().any(|(m, op)| m == "and" && op.as_deref() == Some("#$FFFC")));
        let asl_count = items.iter().filter(|(m, _)| m == "asl").count();
        assert_eq!(asl_count, 1);
    }

    /// LDA x / XBA / AND #$00FF → LDA x+1 / AND #$00FF for a plain memory operand.
    #[test]
    fn lda_xba_and_folds_to_lda_plus_one() {
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("lda", Some("_p"))),
            LItem::Instr(ins("xba", None)),
            LItem::Instr(ins("and", Some("#$00FF"))),
            LItem::Instr(ins("rtl", None)),
        ]);
        let n = Peephole::new().run(&mut f);
        assert!(n >= 1);
        let mnems: Vec<_> = f.instrs().iter().map(|i| (i.mnemonic.clone(), i.operand.clone())).collect();
        // xba gone; the LDA now reads +1.
        assert!(mnems.iter().any(|(m, _)| m == "and"));
        assert!(!mnems.iter().any(|(m, _)| m == "xba"));
        let lda = mnems.iter().find(|(m, _)| m == "lda").unwrap();
        assert_eq!(lda.1.as_deref(), Some("_p+1"));
    }

    /// CMP #0 after LDA with the same width is dropped when C is not read.
    #[test]
    fn cmp_zero_after_lda_dropped() {
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("lda", Some("_p"))),
            LItem::Instr(ins("cmp", Some("#$0000"))), // redundant: LDA sets N/Z for A already
            LItem::Instr(ins("bne", Some("L"))),
            LItem::Instr(ins("rtl", None)),
            LItem::Label(label("L")),
            LItem::Instr(ins("rtl", None)),
        ]);
        Peephole::new().run(&mut f);
        let mnems: Vec<_> = f.instrs().iter().map(|i| i.mnemonic.clone()).collect();
        assert!(!mnems.contains(&"cmp".to_string()));
    }

    /// indexOpsAbove: LDA x / LDX #k / CMP #0 → LDX #k / LDA x ; CMP #0 is then dropped.
    #[test]
    fn index_load_moves_above_lda_for_cmp_zero() {
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("lda", Some("_p"))),
            LItem::Instr(ins("ldx", Some("#$0005"))),
            LItem::Instr(ins("cmp", Some("#$0000"))),
            LItem::Instr(ins("bne", Some("L"))),
            LItem::Instr(ins("rtl", None)),
            LItem::Label(label("L")),
            LItem::Instr(ins("rtl", None)),
        ]);
        Peephole::new().run(&mut f);
        let mnems: Vec<_> = f.instrs().iter().map(|i| i.mnemonic.clone()).collect();
        // Expect LDX moved above LDA, then the CMP dropped by the second rule.
        let ldx_pos = mnems.iter().position(|m| m == "ldx").unwrap();
        let lda_pos = mnems.iter().position(|m| m == "lda").unwrap();
        assert!(ldx_pos < lda_pos, "ldx should come before lda: {mnems:?}");
        assert!(!mnems.contains(&"cmp".to_string()));
    }
}
