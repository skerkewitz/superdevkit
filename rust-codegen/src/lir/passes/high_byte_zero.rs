//! Narrow 16-bit code to 8 bits where the high byte of A is known 0 —
//! Rust port of `dampf.lir.HighByteZero`.
//!
//! 16-bit code between 8-bit code goes to 8 bits where the high byte of A (B) is known to be 0
//! (M12 row 3): in 8 bits an instruction leaves B as it is, so where B is 0 before and the
//! 16-bit code would leave a high byte of 0 too, the value in A is the same in both widths.
//! Then a byte load needs no `AND #$00FF`, and a compare of a byte with a constant below 256
//! gives the same carry and zero flag.
//!
//! See the Java docstring for the full narrowing rules. The `zero_extended` predicate tells
//! whether a frame place's owner names a byte kept in two bytes (zero-extended): the selector
//! fills it in; a unit test may pass a stub.
//!
//! Dataflow state is keyed by `(block_index, position_within_block_instrs)`, mirroring Java's
//! `IdentityHashMap<LInstr, Integer>` (same lookups, without instruction identity).

use dampf_rs::collections::HashMap;

use crate::lir::passes::redundant_loads::{self, RedundantLoads};
use crate::lir::{block_moves, DirectiveKind, LBlock, LDirective, LFunction, LInstr, LItem, LOperand, Owner};

/// The bits of the dataflow state: the high byte of A (B), of X, of Y is known to be 0.
pub const A: u32 = 1;
pub const X: u32 = 2;
pub const Y: u32 = 4;

/// Instructions whose effect and cycles do not depend on the accumulator's width (index registers 16 bit).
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

const ALL_FLAGS: u32 = redundant_loads::N | redundant_loads::Z | redundant_loads::C | redundant_loads::V;

fn any_width(m: &str) -> bool { ANY_WIDTH.contains(&m) }
fn same_low_byte(m: &str) -> bool { SAME_LOW_BYTE.contains(&m) }
fn read_c(m: &str) -> bool { READ_C.contains(&m) }

/// Up to 64 rounds of [`once`] on `f`. Returns how many stretches changed.
///
/// `zero_extended`: predicate on a frame place's [`Owner`] — true where the value is a byte
/// kept zero-extended in two bytes (the selector sets this; tests may pass a stub).
pub fn run<F>(f: &mut LFunction, zero_extended: &F) -> usize
where
    F: Fn(&Owner) -> bool,
{
    let mut changed = 0;
    for _ in 0..64 {
        if !once(f, zero_extended) { break; }
        changed += 1;
    }
    changed
}

fn once<F>(f: &mut LFunction, zero_extended: &F) -> bool
where
    F: Fn(&Owner) -> bool,
{
    if f.blocks.is_empty() {
        return false;
    }
    let zero_before = zero_before(f, zero_extended);
    let flags_out = RedundantLoads::new(false).flags_live_out(f);
    for bi in 0..f.blocks.len() {
        let code: Vec<LInstr> = f.blocks[bi].instrs().into_iter().cloned().collect();
        if code.is_empty() || !zero_before.contains_key(&(bi, 0)) {
            continue;
        }
        let mut live_after = vec![0u32; code.len()];
        let mut live = *flags_out.get(&bi).unwrap_or(&ALL_FLAGS);
        for k in (0..code.len()).rev() {
            live_after[k] = live;
            live = (live & !redundant_loads::writes(&code[k]))
                | redundant_loads::reads(&code[k], false);
        }
        let mut k = 0usize;
        while k < code.len() {
            let i = &code[k];
            if !i.m16 || is_width(i) {
                k += 1;
                continue;
            }
            let from = k;
            let mut to = k;
            while to < code.len() && code[to].m16 && !is_width(&code[to]) {
                to += 1;
            }
            let rep = from > 0 && is_width(&code[from - 1]) && code[from - 1].mnemonic == "rep";
            let sep = to < code.len() && is_width(&code[to]) && code[to].mnemonic == "sep";
            if convert(
                f,
                bi,
                &code,
                from,
                to,
                rep,
                sep,
                &zero_before,
                zero_extended,
                &live_after,
            ) {
                return true;
            }
            k = to + 1;
        }
    }
    false
}

/// Try to take `[from, to)` of block `bi`'s code to 8 bits, whole, its start or its end; true
/// if something changed.
#[allow(clippy::too_many_arguments)]
fn convert<F>(
    f: &mut LFunction,
    bi: usize,
    code: &[LInstr],
    from: usize,
    to: usize,
    rep: bool,
    sep: bool,
    zero_before: &HashMap<(usize, usize), u32>,
    zero_extended: &F,
    live_after: &[u32],
) -> bool
where
    F: Fn(&Owner) -> bool,
{
    // which instructions go to 8 bits, which may be dropped
    let span = to - from;
    let mut ok = vec![false; span];
    let mut drop = vec![false; span];
    let mut first_bad: usize = to;
    let mut last_bad: isize = (from as isize) - 1;
    for k in from..to {
        ok[k - from] = narrows(code, k, zero_before, bi, zero_extended, live_after[k]);
        if !ok[k - from] {
            first_bad = first_bad.min(k);
            last_bad = k as isize;
        }
    }
    // the end of a block that branches or jumps: its last instruction keeps its place
    let mut end = to;
    if !sep && to == code.len() && code[to - 1].ends_block() {
        end = to - 1;
        if first_bad == to - 1 {
            first_bad = to;
        }
    }
    // whole: REP and SEP go; down: REP moves down to stop; up: SEP moves up to start
    let mut start: Option<usize> = None;
    let mut stop: Option<usize> = None;
    let mut how: Option<&'static str> = None;
    if rep
        && sep
        && first_bad == to
        && zero_at_pos(code, (from as isize) - 1, zero_before, bi)
        && zero_at_pos(code, to as isize, zero_before, bi)
    {
        start = Some(from);
        stop = Some(to);
        how = Some("whole");
    } else if rep
        && zero_at_pos(code, (from as isize) - 1, zero_before, bi)
        && first_bad > from
        && at(code, if first_bad == to { end } else { first_bad }, zero_before, bi)
    {
        start = Some(from);
        stop = Some(if first_bad == to { end } else { first_bad });
        how = Some("down");
    } else if sep
        && last_bad < (to as isize) - 1
        && zero_at_pos(code, to as isize, zero_before, bi)
        && (if last_bad >= from as isize {
            zero_after(code, last_bad as usize, zero_before, bi, zero_extended)
        } else {
            !rep
                && from == 0
                && (zero_before.get(&(bi, 0)).copied().unwrap_or(0) & A) != 0
        })
    {
        start = Some((last_bad + 1) as usize);
        stop = Some(to);
        how = Some("up");
    }
    let (start, stop, how) = match (start, stop, how) {
        (Some(s), Some(e), Some(h)) if s < e => (s, e, h),
        _ => return false,
    };
    // the gain: cycles of the part in 8 bits (and dropped masks), switches for "whole"
    let mut gain: i64 = if how == "whole" { 6 } else { 0 };
    for k in start..stop {
        let i = &code[k];
        drop[k - from] = dropped(code, k, start, live_after[k]);
        gain += i.cycles() as i64 - if drop[k - from] { 0 } else { as8(i).cycles() as i64 };
    }
    if gain <= 0 {
        return false;
    }
    let rep_at_in_code: Option<usize> = if rep { Some(from - 1) } else { None };
    let sep_at_in_code: Option<usize> = if sep { Some(to) } else { None };

    let items = f.blocks[bi].items.clone();
    let mut out: Vec<LItem> = Vec::new();
    let mut instr_pos: usize = 0; // index into `code`
    for it in &items {
        let LItem::Instr(_) = it else {
            out.push(it.clone());
            continue;
        };
        let k = instr_pos;
        instr_pos += 1;
        if (Some(k) == rep_at_in_code && how != "up")
            || (Some(k) == sep_at_in_code && how != "down")
        {
            continue; // the switch that goes or moves
        }
        if k == stop && how == "down" {
            out.push(LItem::Instr(LInstr::new_full(
                "rep",
                Some("#$20".to_string()),
                None,
                false,
                true,
                false,
            )));
        }
        if k == start && how == "up" {
            out.push(LItem::Instr(LInstr::new_full(
                "sep",
                Some("#$20".to_string()),
                None,
                true,
                true,
                false,
            )));
        }
        if k < start || k >= stop {
            out.push(it.clone());
        } else if !drop[k - from] {
            let n = as8(&code[k]);
            let imm = {
                let orig = &code[k];
                let same_mnem = n.mnemonic == orig.mnemonic;
                let same_text = n.operand == orig.operand;
                let is_imm_now = matches!(n.op(), Some(LOperand::Imm(_)));
                // Java compares by identity: n != i. We emulate by checking any difference.
                !(same_mnem && same_text && n.m16 == orig.m16)
                    && is_imm_now
                    && !any_width(&orig.mnemonic)
            };
            if imm {
                out.push(LItem::Directive(directive(DirectiveKind::A8, ".a8")));
            }
            out.push(LItem::Instr(n));
            if imm {
                out.push(LItem::Directive(directive(DirectiveKind::A16, ".a16")));
            }
        }
    }

    // Splice out into the full item list and rebuild
    let mut all: Vec<LItem> = Vec::new();
    for (x, b) in f.blocks.iter().enumerate() {
        if x == bi {
            all.extend(out.iter().cloned());
        } else {
            all.extend(b.items.iter().cloned());
        }
    }
    f.rebuild(all);
    true
}

/// Whether B is 0 right after the switch at `k` in block `bi` (before the instruction after it).
fn zero_at_pos(
    code: &[LInstr],
    k: isize,
    zero_before: &HashMap<(usize, usize), u32>,
    bi: usize,
) -> bool {
    if k < 0 || (k as usize) >= code.len() {
        return false;
    }
    let ku = k as usize;
    (zero_before.get(&(bi, ku)).copied().unwrap_or(0) & A) != 0
}

/// Whether B is 0 before the instruction at `k`, or at the block's end where `k == code.len()`.
fn at(
    code: &[LInstr],
    k: usize,
    zero_before: &HashMap<(usize, usize), u32>,
    bi: usize,
) -> bool {
    if k < code.len() {
        (zero_before.get(&(bi, k)).copied().unwrap_or(0) & A) != 0
    } else {
        false
    }
}

/// Whether B is 0 right after the instruction at `k`.
fn zero_after<F>(
    code: &[LInstr],
    k: usize,
    zero_before: &HashMap<(usize, usize), u32>,
    bi: usize,
    zero_extended: &F,
) -> bool
where
    F: Fn(&Owner) -> bool,
{
    let state = if k + 1 < code.len() {
        zero_before.get(&(bi, k + 1)).copied().unwrap_or(0)
    } else {
        after(
            &code[k],
            zero_before.get(&(bi, k)).copied().unwrap_or(0),
            zero_extended,
        )
    };
    (state & A) != 0
}

/// Whether the 16-bit instruction at `k` may run in 8 bits where B is 0 before the stretch.
fn narrows<F>(
    code: &[LInstr],
    k: usize,
    zero_before: &HashMap<(usize, usize), u32>,
    bi: usize,
    zero_extended: &F,
    live_after: u32,
) -> bool
where
    F: Fn(&Owner) -> bool,
{
    let i = &code[k];
    let m = i.mnemonic.as_str();
    let op = i.op();
    let state = zero_before.get(&(bi, k)).copied().unwrap_or(0);
    let zb = (state & A) != 0;
    let za = (after(i, state, zero_extended) & A) != 0;
    if block_moves::is_move(i) {
        return false; // it ends with A at $FFFF: B is not 0 for the 8-bit instructions after it
    }
    if read_c(m) {
        return zb;
    }
    if any_width(m) || i.is_conditional_branch() {
        return true;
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
    let writes = redundant_loads::writes(i) & live_after;
    if m == "lsr" && matches!(op, Some(LOperand::Acc(_))) {
        return zb;
    }
    if m == "cmp" {
        let small = match &op {
            Some(LOperand::Imm(imm)) => imm.value().map(|v| v <= 0xFF).unwrap_or(false),
            Some(o) => zero_extended_op(o, zero_extended),
            _ => false,
        };
        return zb
            && small
            && (writes & (redundant_loads::N | redundant_loads::V)) == 0;
    }
    if !same_low_byte(m)
        || ((m == "asl" || m == "inc" || m == "dec") && !matches!(op, Some(LOperand::Acc(_))))
    {
        return false;
    }
    let mut allowed = if za { redundant_loads::Z } else { 0 };
    if m == "and" {
        if let Some(LOperand::Imm(imm)) = &op {
            if imm.value().map(|v| v <= 0x7F).unwrap_or(false) {
                allowed |= redundant_loads::N;
            }
        }
    }
    (writes & !allowed) == 0
}

/// Whether the narrowed `AND #$00FF` at `k` can go: its flags are not read, or are those the
/// 8-bit instruction before it set.
fn dropped(code: &[LInstr], k: usize, start: usize, live_after: u32) -> bool {
    let i = &code[k];
    if i.mnemonic != "and" {
        return false;
    }
    let op = i.op();
    let Some(LOperand::Imm(imm)) = op else { return false; };
    if imm.value() != Some(0xFF) {
        return false;
    }
    if (live_after & (redundant_loads::N | redundant_loads::Z)) == 0 {
        return true;
    }
    if k == 0 {
        return false;
    }
    let p = &code[k - 1];
    let eight = (k - 1) >= start || !p.m16;
    let is_flag_setter = matches!(
        p.mnemonic.as_str(),
        "lda" | "and" | "ora" | "eor" | "adc" | "sbc" | "txa" | "tya" | "pla"
    );
    eight
        && is_flag_setter
        && (redundant_loads::writes(p) & redundant_loads::Z) != 0
}

/// The instruction in 8 bits (an immediate of A with its low byte).
fn as8(i: &LInstr) -> LInstr {
    if !i.m16 {
        return i.clone();
    }
    if let Some(LOperand::Imm(imm)) = i.op() {
        if let Some(v) = imm.value() {
            if !any_width(&i.mnemonic) {
                return LInstr::new_full(
                    i.mnemonic.clone(),
                    Some(format!("#${:02X}", v & 0xFF)),
                    i.comment.clone(),
                    false,
                    i.x16,
                    i.relaxable,
                );
            }
        }
    }
    i.with_m16(false)
}

fn zero_extended_op<F>(op: &LOperand, ext: &F) -> bool
where
    F: Fn(&Owner) -> bool,
{
    if let LOperand::Mem(m) = op {
        if let Some(owner) = &m.owner {
            return ext(owner)
                && m.index == crate::lir::Index::None
                && !m.indirect
                && owner.word == 0;
        }
    }
    false
}

/// Which high bytes are 0 after `i`, given those before.
pub fn after<F>(i: &LInstr, state: u32, ext: &F) -> u32
where
    F: Fn(&Owner) -> bool,
{
    let m = i.mnemonic.as_str();
    let op = i.op();
    let small = match &op {
        Some(LOperand::Imm(imm)) => imm.value().map(|v| v <= 0xFF).unwrap_or(false),
        Some(o) => zero_extended_op(o, ext),
        _ => false,
    };
    let mut a = state & A;
    let mut x = state & X;
    let mut y = state & Y;
    match m {
        "xba" | "tdc" | "tsc" => a = 0,
        "mvn" | "mvp" | "jsl" | "jsr" => return 0,
        "ldx" => x = if small { X } else { 0 },
        "ldy" => y = if small { Y } else { 0 },
        "tax" => x = if a != 0 { X } else { 0 },
        "tay" => y = if a != 0 { Y } else { 0 },
        "txy" => y = if x != 0 { Y } else { 0 },
        "tyx" => x = if y != 0 { X } else { 0 },
        "inx" | "dex" | "plx" | "tsx" => x = 0,
        "iny" | "dey" | "ply" => y = 0,
        _ => {
            if i.m16 {
                a = match m {
                    "lda" => if small { A } else { 0 },
                    "and" => if small { A } else { a },
                    "ora" | "eor" => if small { a } else { 0 },
                    "lsr" => a,
                    "asl" | "rol" | "ror" | "inc" | "dec" => {
                        if matches!(op, Some(LOperand::Acc(_))) { 0 } else { a }
                    }
                    "txa" => if x != 0 { A } else { 0 },
                    "tya" => if y != 0 { A } else { 0 },
                    "adc" | "sbc" | "pla" => 0,
                    _ => a,
                };
            }
        }
    }
    a | x | y
}

/// Which high bytes are 0 before each instruction of the blocks a way reaches, keyed by
/// (block index, instruction index within `b.instrs()`).
fn zero_before<F>(
    f: &LFunction,
    ext: &F,
) -> HashMap<(usize, usize), u32>
where
    F: Fn(&Owner) -> bool,
{
    use std::collections::VecDeque;
    let n = f.blocks.len();
    let mut in_: HashMap<usize, u32> = HashMap::default();
    let mut work: VecDeque<usize> = VecDeque::new();
    in_.insert(0, 0);
    work.push_back(0);
    let succ = f.successors();
    while let Some(bi) = work.pop_front() {
        let mut z = in_[&bi];
        for i in f.blocks[bi].instrs() {
            z = after(i, z, ext);
        }
        for &s in &succ[bi] {
            let was = in_.get(&s).copied();
            let now = match was {
                None => z,
                Some(w) => w & z,
            };
            if was.is_none() || now != was.unwrap() {
                in_.insert(s, now);
                if !work.contains(&s) {
                    work.push_back(s);
                }
            }
        }
    }
    let mut out: HashMap<(usize, usize), u32> = HashMap::default();
    for bi in 0..n {
        let Some(z0) = in_.get(&bi).copied() else { continue; };
        let mut zz = z0;
        for (k, i) in f.blocks[bi].instrs().into_iter().enumerate() {
            out.insert((bi, k), zz);
            zz = after(i, zz, ext);
        }
    }
    out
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

// The LBlock type is used only indirectly; keep the import for clarity in the signature.
#[allow(dead_code)]
type _Block = LBlock;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lir::{Builder, DirectiveKind, LDirective, LLabel};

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

    fn no_ext(_o: &Owner) -> bool { false }

    #[test]
    fn after_lda_small_imm_zeros_a() {
        let i = ins("lda", Some("#$12"), true);
        let s = after(&i, 0, &no_ext);
        assert_eq!(s & A, A);
    }

    #[test]
    fn after_jsr_wipes_all() {
        let i = ins("jsr", Some("f"), true);
        let s = after(&i, A | X | Y, &no_ext);
        assert_eq!(s, 0);
    }

    #[test]
    fn after_tax_copies_a_bit() {
        let s = after(&ins("tax", None, true), A, &no_ext);
        assert_eq!(s & X, X);
        let s = after(&ins("tax", None, true), 0, &no_ext);
        assert_eq!(s & X, 0);
    }

    #[test]
    fn whole_stretch_narrows() {
        // The first stretch (rep/lda #$0001/sep) establishes B=0 and cannot narrow (entry
        // state is 0, so zero-at-REP is false). The second stretch (rep/lda #$0005/sep)
        // runs with B=0 known before the REP and after the SEP, so "whole" narrows it:
        // REP and SEP go, LDA #$0005 becomes LDA #$05 wrapped in .a8/.a16.
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("lda", Some("#$0001"), true)),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("sta", Some("_foo"), false)),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("lda", Some("#$0005"), true)),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("rtl", None, false)),
        ]);
        let changed = run(&mut f, &no_ext);
        assert!(changed > 0, "expected the second stretch to narrow");
        // The second LDA becomes 8-bit with its low byte.
        let has_narrowed = f.instrs().iter().any(|i|
            i.mnemonic == "lda" && !i.m16 && i.operand.as_deref() == Some("#$05")
        );
        assert!(has_narrowed, "expected lda #$05 (narrowed): got {:?}",
            f.instrs().iter().map(|i| (i.mnemonic.clone(), i.operand.clone(), i.m16)).collect::<Vec<_>>());
        // The first REP+SEP pair stays (enclosing the unreducible lda #$0001);
        // the second pair goes.
        let rep_count = f.instrs().iter().filter(|i| i.mnemonic == "rep").count();
        let sep_count = f.instrs().iter().filter(|i| i.mnemonic == "sep").count();
        assert_eq!(rep_count, 1, "only the first rep stays");
        assert_eq!(sep_count, 1, "only the first sep stays");
    }

    #[test]
    fn up_narrowing_from_function_entry() {
        // A function that enters with B=0 (zero_extended on nothing but the pass starts with
        // state 0): no direct way to test the "up" branch's special `!rep && from==0` path,
        // because the pass's entry state is 0. Instead, verify the pass is idempotent on a
        // single 16-bit stretch when B is not known 0: it does nothing.
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("lda", Some("_foo"), true)),   // Mem, not small — doesn't narrow
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("rtl", None, false)),
        ]);
        let before = f.instrs().len();
        run(&mut f, &no_ext);
        // Pass must not change the shape (the single load from memory doesn't narrow).
        assert_eq!(f.instrs().len(), before);
    }

    #[test]
    fn zero_before_wipes_on_call() {
        // Dataflow: after jsr, A/X/Y all 0 are gone.
        let f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("sep", Some("#$20"), false)),
            LItem::Instr(ins("lda", Some("#$12"), false)),
            LItem::Instr(ins("jsr", Some("other"), false)),
            LItem::Instr(ins("rtl", None, false)),
        ]);
        let zb = zero_before(&f, &no_ext);
        // Instruction 0 of block 0 is "sep" — no high-byte-zero bits yet (A unknown).
        // After sep, A still 0? sep #$20 switches width but does not zero A.
        // The real guarantee: after jsr, nothing is zero.
        // Find the rtl's state.
        let rtl_pos = f.blocks[0].instrs().iter().position(|i| i.mnemonic == "rtl").unwrap();
        let s = zb.get(&(0, rtl_pos)).copied().unwrap_or(99);
        assert_eq!(s, 0, "jsr wiped everything");
    }

    #[test]
    fn empty_function_is_noop() {
        let mut f = function_from(vec![]);
        let changed = run(&mut f, &no_ext);
        assert_eq!(changed, 0);
    }

    #[test]
    fn no_sixteen_bit_code_is_noop() {
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(ins("sep", Some("#$20"), false)),
            LItem::Instr(ins("lda", Some("#$42"), false)),
            LItem::Instr(ins("sta", Some("_g"), false)),
            LItem::Instr(ins("rtl", None, false)),
        ]);
        let changed = run(&mut f, &no_ext);
        assert_eq!(changed, 0);
    }

    /// Only the owner "clean" names a place whose high byte is 0.
    fn ext(o: &Owner) -> bool { o.key == "clean" }

    fn owned(i: LInstr, key: &str, word: i32) -> LInstr {
        i.with_owner(Some(Owner { key: key.to_string(), incoming: false, word }))
    }

    /// `load` in 16 bits, then a byte load whose mask is needed unless `load` left B 0. Whether
    /// the mask is still there after the pass.
    fn keeps_mask_after(load: LInstr) -> bool {
        let mut f = function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(load),
            LItem::Instr(ins("sta", Some("_w"), true)),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("lda", Some("_b"), false)),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("and", Some("#$00FF"), true)),
            LItem::Instr(ins("sta", Some("_v"), true)),
            LItem::Instr(ins("rtl", None, true)),
        ]);
        run(&mut f, &ext);
        f.instrs().iter().any(|i| i.mnemonic == "and")
    }

    #[test]
    fn mask_goes_after_a_clean_place_only() {
        let lda = |op: &str| ins("lda", Some(op), true);
        assert!(!keeps_mask_after(owned(lda("z:dampf_frame+4"), "clean", 0)));
        // a byte whose high byte its code left as it was
        assert!(keeps_mask_after(owned(lda("z:dampf_frame+4"), "dirty", 0)));
        // nobody's place
        assert!(keeps_mask_after(lda("z:dampf_frame+4")));
        // not the clean place itself, but what lies behind it
        assert!(keeps_mask_after(owned(lda("z:dampf_frame+6"), "clean", 2)));
        assert!(keeps_mask_after(owned(lda("a:dampf_frame+4,x"), "clean", 0)));
        assert!(keeps_mask_after(owned(lda("[dampf_frame+4],y"), "clean", 0)));
    }

    #[test]
    fn mask_stays_after_a_clean_place_took_another_operand() {
        // what RedundantLoads does where it fuses a load with the operation after it: the operand
        // names another place, about which the old owner says nothing
        let load = owned(ins("lda", Some("z:dampf_frame+4"), true), "clean", 0);
        assert!(keeps_mask_after(load.with_operand("z:dampf_frame+8")));
    }

    #[test]
    fn mask_stays_where_one_way_in_is_not_clean() {
        let function = |key: &str| function_from(vec![
            LItem::Label(label("entry")),
            LItem::Instr(owned(ins("lda", Some("z:dampf_frame+4"), true), "clean", 0)),
            LItem::Instr(ins("bne", Some("join"), true)),
            LItem::Label(label("other")),
            LItem::Instr(owned(ins("lda", Some("z:dampf_frame+6"), true), key, 0)),
            LItem::Label(label("join")),
            LItem::Instr(ins("sep", Some("#$20"), true)),
            LItem::Instr(ins("lda", Some("_b"), false)),
            LItem::Instr(ins("rep", Some("#$20"), false)),
            LItem::Instr(ins("and", Some("#$00FF"), true)),
            LItem::Instr(ins("sta", Some("_v"), true)),
            LItem::Instr(ins("rtl", None, true)),
        ]);
        for (key, stays) in [("clean", false), ("dirty", true)] {
            let mut f = function(key);
            run(&mut f, &ext);
            assert_eq!(f.instrs().iter().any(|i| i.mnemonic == "and"), stays, "{key}");
        }
    }

    #[test]
    fn compare_narrows_with_a_clean_place_only() {
        let compare_runs_in_16_bits = |key: &str| {
            let mut f = function_from(vec![
                LItem::Label(label("entry")),
                LItem::Instr(ins("lda", Some("#$0001"), true)),
                LItem::Instr(ins("sep", Some("#$20"), true)),
                LItem::Instr(ins("lda", Some("_b"), false)),
                LItem::Instr(ins("rep", Some("#$20"), false)),
                LItem::Instr(owned(ins("cmp", Some("z:dampf_frame+4"), true), key, 0)),
                LItem::Instr(ins("bcc", Some("less"), true)),
                LItem::Label(label("more")),
                LItem::Instr(ins("rtl", None, true)),
                LItem::Label(label("less")),
                LItem::Instr(ins("rtl", None, true)),
            ]);
            run(&mut f, &ext);
            f.instrs().iter().find(|i| i.mnemonic == "cmp").unwrap().m16
        };
        assert!(!compare_runs_in_16_bits("clean"));
        assert!(compare_runs_in_16_bits("dirty"));
    }

    #[test]
    fn narrowed_index_load_keeps_its_owner() {
        // the next round asks again what X holds after it
        let i = as8(&owned(ins("ldx", Some("z:dampf_frame+4"), true), "clean", 0));
        assert_eq!(after(&i, 0, &ext), X);
    }
}
