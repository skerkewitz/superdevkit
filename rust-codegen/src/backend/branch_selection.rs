//! Rust port of `dampf.backend.BranchSelection` (341 LOC Java) — instruction selection for
//! comparisons, jumps and branches (in their long form; [`crate::lir::passes::branch_relax`]
//! later shortens where it can).
//!
//! The port is faithful to Java: [`cmp`] produces the truth value of a comparison, and
//! [`compare_and_branch`] translates a `Cmp`-feeding-`Branch` pair into flags + a jump pair.
//! Helpers (`difference`, `signed_value`, `eq_flags`, `ordered_flags`, `carry_flags`,
//! `signed_flags`, `jump_on`, `jump_to`, `inverse`) are public within the crate so the
//! driver (and, later, SwitchSelection) can call them.
//!
//! The `biased` field on [`Selection`] controls whether 16-bit signed comparisons go through
//! the biased (x ^ $8000) form or by subtraction; `MirCodeGen` picks the cheaper form per
//! function and sets the flag before calling the selector. Both paths are implemented here.

use rust_mir::mir::{BlockId, Function, InstrId, MType, Op, Pred, Value};

use crate::backend::selection::{self as sel_mod, imm, reg as reg_mem, Selection};
use crate::lir::{LOperand, Label};

// ---------------------------------------------------------------- static helpers

/// Whether a predicate is a signed one of ordered compares. Java: `BranchSelection.signed`.
pub fn is_signed_pred(p: Pred) -> bool {
    matches!(p, Pred::Slt | Pred::Sle | Pred::Sgt | Pred::Sge)
}

/// Whether `f` has any 16-bit signed comparison. Java: `BranchSelection.hasSignedCompare`.
pub fn has_signed_compare(f: &Function) -> bool {
    for b in &f.blocks {
        for &iid in &b.instrs {
            let node = &f.nodes[iid.0];
            if let Op::Cmp(p) = node.op {
                if is_signed_pred(p) && node.ops[0].ty(f) == MType::I16 {
                    return true;
                }
            }
        }
    }
    false
}

/// The swap pattern of a signed compare: for `>` and `<=` the x and y get swapped so the carry
/// trick is uniform. Java: `BranchSelection.swapped`.
fn swapped(p: Pred) -> bool {
    matches!(p, Pred::Sgt | Pred::Sle)
}

/// Inverse of a branch mnemonic. Java: `BranchSelection.inverse`.
pub fn inverse(branch: &str) -> &'static str {
    match branch {
        "bcc" => "bcs",
        "bcs" => "bcc",
        "beq" => "bne",
        "bne" => "beq",
        "bmi" => "bpl",
        "bpl" => "bmi",
        _ => panic!("inverse: unknown branch '{branch}'"),
    }
}

// ---------------------------------------------------------------- jump_to

/// Emit an unconditional jump to a MIR block, in its long (`jmp`) form; `BranchRelax` may
/// shorten to `bra`. Java: `jumpTo(Block)`.
pub fn jump_to(sel: &mut Selection, target: BlockId) {
    let name = sel.function.blocks[target.0].name.clone();
    sel.ins_relax("jmp", Some(LOperand::Label(Label::new(name))), true);
}

// ---------------------------------------------------------------- cmp (truth value)

/// Produce the truth value (0 or 1) of a comparison into A, then into the instruction's place.
/// Java: `BranchSelection.cmp`.
pub fn cmp(sel: &mut Selection, iid: InstrId) {
    let instr = sel.function.nodes[iid.0].clone();
    let pred = match instr.op {
        Op::Cmp(p) => p,
        _ => panic!("branch_selection::cmp on non-cmp op"),
    };
    match pred {
        Pred::Eq | Pred::Ne => {
            let differ = sel.next_label();
            let done = sel.next_label();
            eq_flags(sel, iid, Some(&differ));
            sel.ins_relax("bne", Some(LOperand::Label(Label::new(differ.clone()))), false);
            sel.ins("lda", Some(LOperand::Imm(imm(if pred == Pred::Eq { 1 } else { 0 }))));
            sel.ins_relax("bra", Some(LOperand::Label(Label::new(done.clone()))), false);
            sel.place(&differ);
            sel.ins("lda", Some(LOperand::Imm(imm(if pred == Pred::Eq { 0 } else { 1 }))));
            sel.place(&done);
            sel.result(iid, 0);
        }
        _ => {
            let by_sub = by_subtraction(sel, iid);
            let x_const = matches!(instr.ops[0], Value::Const { .. });
            let y_const = matches!(instr.ops[1], Value::Const { .. });
            if by_sub && !x_const && !y_const {
                signed_value(sel, iid);
                sel.result(iid, 0);
                return;
            }
            // Carry path: C=1 iff x >= y. "bcc" means "less" is the true branch.
            let less = carry_flags(sel, iid) == "bcc";
            sel.ins("lda", Some(LOperand::Imm(imm(0))));
            sel.ins("rol", Some(LOperand::Acc(crate::lir::Acc)));
            if less {
                sel.ins("eor", Some(LOperand::Imm(imm(1))));
            }
            sel.result(iid, 0);
        }
    }
}

// ---------------------------------------------------------------- by_subtraction / no_overflow

/// Whether a 16-bit signed compare is selected by subtraction (as opposed to biased). Java:
/// `bySubtraction(Instr.Cmp)`.
pub fn by_subtraction(sel: &Selection, iid: InstrId) -> bool {
    let instr = &sel.function.nodes[iid.0];
    let pred = match instr.op { Op::Cmp(p) => p, _ => return false };
    if sel.branch_biased { return false; }
    if !is_signed_pred(pred) { return false; }
    if instr.ops[0].ty(&sel.function) != MType::I16 { return false; }
    if !matches!(instr.ops[1], Value::Const { .. }) { return true; }
    no_overflow(sel, iid)
}

/// Whether `x - y` cannot overflow 16 bits by the value ranges, so N alone is the sign of the
/// difference. Java: `noOverflow(Instr.Cmp)`.
fn no_overflow(sel: &Selection, iid: InstrId) -> bool {
    let instr = &sel.function.nodes[iid.0];
    let pred = match instr.op { Op::Cmp(p) => p, _ => return false };
    let swap = swapped(pred);
    let (x, y) = if swap { (&instr.ops[1], &instr.ops[0]) } else { (&instr.ops[0], &instr.ops[1]) };
    let b = match instr.block { Some(b) => b, None => return false };
    let rx = sel.ranges.at(&sel.function, x, b);
    let ry = sel.ranges.at(&sel.function, y, b);
    match (rx, ry) {
        (Some(rx), Some(ry)) => rx.lo - ry.hi >= -0x8000 && rx.hi - ry.lo <= 0x7FFF,
        _ => false,
    }
}

// ---------------------------------------------------------------- difference / subtract

/// Compute A = x - y of 16-bit values, with its N, V, Z and C as SBC sets them. Java:
/// `BranchSelection.difference`.
pub fn difference(sel: &mut Selection, x: &Value, y: &Value) {
    if subtract(sel, x, y) {
        sel.ins("sec", None);
        let yo = sel.operand_of(y, 0);
        sel.ins("sbc", Some(yo));
    }
}

/// Load x in A for `x - y`, or where A already holds y but not x, compute `~y + x + 1` with
/// ADC (same flags, cheaper). Returns `true` if a plain `lda` of x was emitted, `false` if
/// the ADC trick was used. Java: `BranchSelection.subtract`.
fn subtract(sel: &mut Selection, x: &Value, y: &Value) -> bool {
    let xo = sel.operand_of(x, 0);
    let yo = sel.operand_of(y, 0);
    if !sel.m8 && sel.a_holds.contains(&yo) && !sel.a_holds.contains(&xo) {
        sel.ins("eor", Some(LOperand::Imm(imm(0xFFFF))));
        sel.ins("sec", None);
        sel.ins("adc", Some(xo));
        return false;
    }
    sel.ins("lda", Some(xo));
    true
}

// ---------------------------------------------------------------- signed_flags / signed_value

/// Flags of x - y for the by-subtraction path: N is set when x < y. Returns the branch taken
/// when the comparison is true (`"bmi"` or `"bpl"`). Java: `signedFlags`.
pub fn signed_flags(sel: &mut Selection, iid: InstrId) -> &'static str {
    let instr = sel.function.nodes[iid.0].clone();
    let pred = match instr.op { Op::Cmp(p) => p, _ => panic!("signed_flags on non-cmp") };
    let swap = swapped(pred);
    let (x, y) = if swap { (instr.ops[1].clone(), instr.ops[0].clone()) }
                 else    { (instr.ops[0].clone(), instr.ops[1].clone()) };
    let loaded = subtract(sel, &x, &y);
    let no_ovf = no_overflow(sel, iid);
    if loaded && no_ovf {
        let yo = sel.operand_of(&y, 0);
        sel.ins("cmp", Some(yo));
    } else if loaded {
        sel.ins("sec", None);
        let yo = sel.operand_of(&y, 0);
        sel.ins("sbc", Some(yo));
    }
    if !no_ovf {
        let sign = sel.next_label();
        sel.ins_relax("bvc", Some(LOperand::Label(Label::new(sign.clone()))), false);
        sel.ins("eor", Some(LOperand::Imm(imm(0x8000))));
        sel.place(&sign);
    }
    let less = matches!(pred, Pred::Slt | Pred::Sgt);
    if less { "bmi" } else { "bpl" }
}

/// Truth value of a by-subtraction compare: bit 15 of x - y becomes the answer in A's bit 0.
/// Java: `signedValue`.
pub fn signed_value(sel: &mut Selection, iid: InstrId) {
    let instr = sel.function.nodes[iid.0].clone();
    let pred = match instr.op { Op::Cmp(p) => p, _ => panic!("signed_value on non-cmp") };
    let swap = swapped(pred);
    let (x, y) = if swap { (instr.ops[1].clone(), instr.ops[0].clone()) }
                 else    { (instr.ops[0].clone(), instr.ops[1].clone()) };
    let less = matches!(pred, Pred::Slt | Pred::Sgt);
    difference(sel, &x, &y);
    let no_ovf = no_overflow(sel, iid);
    if no_ovf {
        if !less {
            sel.ins("eor", Some(LOperand::Imm(imm(0x8000))));
        }
    } else {
        let done = sel.next_label();
        sel.ins_relax(if less { "bvc" } else { "bvs" },
            Some(LOperand::Label(Label::new(done.clone()))), false);
        sel.ins("eor", Some(LOperand::Imm(imm(0x8000))));
        sel.place(&done);
    }
    sel.ins("asl", Some(LOperand::Acc(crate::lir::Acc)));
    sel.ins("lda", Some(LOperand::Imm(imm(0))));
    sel.ins("rol", Some(LOperand::Acc(crate::lir::Acc)));
}

// ---------------------------------------------------------------- eq_flags

/// Set flags for an eq/ne compare word-by-word. Java: `eqFlags(Instr.Cmp, String differ)`.
pub fn eq_flags(sel: &mut Selection, iid: InstrId, differ: Option<&str>) {
    let instr = sel.function.nodes[iid.0].clone();
    let x_ty = instr.ops[0].ty(&sel.function);
    let n = sel_mod::words(x_ty) as i32;
    for w in 0..n {
        let y_const_zero_word = match &instr.ops[1] {
            Value::Const { bits, .. } => {
                let shift = (16 * w).min(63);
                let word = (*bits as i64) >> shift & 0xFFFF;
                word == 0
            }
            _ => false,
        };
        if !y_const_zero_word {
            let xo = sel.operand_of(&instr.ops[0], w);
            sel.ins("lda", Some(xo));
            let yo = sel.operand_of(&instr.ops[1], w);
            sel.ins("cmp", Some(yo));
        } else {
            let xo = sel.operand_of(&instr.ops[0], w);
            sel.flags_of(&xo);
        }
        if w < n - 1 {
            if let Some(d) = differ {
                sel.ins_relax("bne", Some(LOperand::Label(Label::new(d.to_string()))), false);
            }
        }
    }
}

// ---------------------------------------------------------------- ordered_flags / carry_flags

/// Set flags for an ordered compare: carry (C = x >= y) or signed (N = x < y), returning the
/// branch mnemonic for "true". Java: `orderedFlags`.
pub fn ordered_flags(sel: &mut Selection, iid: InstrId) -> &'static str {
    if by_subtraction(sel, iid) {
        signed_flags(sel, iid)
    } else {
        carry_flags(sel, iid)
    }
}

/// Set C = x >= y for an ordered compare (x and y swapped for `>`/`<=`; signed by flipping
/// the sign bits so an unsigned compare works). Returns the branch mnemonic for true.
/// Java: `carryFlags`.
pub fn carry_flags(sel: &mut Selection, iid: InstrId) -> &'static str {
    let instr = sel.function.nodes[iid.0].clone();
    let pred = match instr.op { Op::Cmp(p) => p, _ => panic!("carry_flags on non-cmp") };
    let t = instr.ops[0].ty(&sel.function);
    let n = sel_mod::words(t) as i32;
    let a = &instr.ops[0];
    let b = &instr.ops[1];
    let swap = matches!(pred, Pred::Ugt | Pred::Ule | Pred::Sgt | Pred::Sle);
    let want_less = matches!(pred, Pred::Ult | Pred::Ugt | Pred::Slt | Pred::Sgt);
    let signed = matches!(pred, Pred::Slt | Pred::Sle | Pred::Sgt | Pred::Sge);
    let (x, y) = if swap { (b.clone(), a.clone()) } else { (a.clone(), b.clone()) };
    let top = n - 1;
    let bias = if !signed { 0 }
               else if t == MType::I8  { 0x80 }
               else if t == MType::I1  { 1 }
               else { 0x8000 };
    let mut y_top: LOperand = sel.operand_of(&y, top);
    if bias != 0 {
        if let Value::Const { bits, .. } = &y {
            let shift = (16 * top).min(63);
            let word = ((*bits as i64) >> shift & 0xFFFF) ^ bias as i64;
            y_top = LOperand::Imm(imm(word));
        } else {
            let yt = sel.operand_of(&y, top);
            sel.ins("lda", Some(yt));
            sel.ins("eor", Some(LOperand::Imm(imm(bias))));
            let r0 = LOperand::Mem(reg_mem("R0"));
            sel.ins("sta", Some(r0.clone()));
            y_top = r0;
        }
    }
    if n == 2 {
        let xo = sel.operand_of(&x, 0);
        sel.ins("lda", Some(xo));
        let yo = sel.operand_of(&y, 0);
        sel.ins("cmp", Some(yo));
    }
    let xo_top = sel.operand_of(&x, top);
    sel.ins("lda", Some(xo_top));
    if bias != 0 {
        sel.ins("eor", Some(LOperand::Imm(imm(bias))));
    }
    sel.ins(if n == 2 { "sbc" } else { "cmp" }, Some(y_top));
    if want_less { "bcc" } else { "bcs" }
}

// ---------------------------------------------------------------- compare_and_branch / jump_on

/// Compile a comparison feeding a branch without computing its truth value.
/// Java: `compareAndBranch(Cmp, ifTrue, ifFalse, next)`.
pub fn compare_and_branch(
    sel: &mut Selection,
    iid: InstrId,
    if_true: BlockId,
    if_false: BlockId,
    next: BlockId,
) {
    let instr = sel.function.nodes[iid.0].clone();
    let pred = match instr.op { Op::Cmp(p) => p, _ => panic!("compare_and_branch on non-cmp") };
    let x = &instr.ops[0];
    let x_through = sel_mod::through_copies(x, &sel.function).clone();

    if let Value::Instr(x_id) = &x_through {
        if sel.x_resident.contains_key(x_id) || sel.x_steps.contains_key(x_id) {
            let yo = sel.operand_of(&instr.ops[1], 0);
            sel.x_op("cpx", Some(yo));
            let taken: &'static str = match pred {
                Pred::Eq  => "beq",
                Pred::Ne  => "bne",
                Pred::Ult => "bcc",
                Pred::Slt => "bmi",   // against 0: N is the sign of X
                Pred::Sge => "bpl",
                _         => "bcs",   // UGE (find_x_counters admits no other)
            };
            jump_on(sel, taken, None, false, if_true, if_false, next);
            return;
        }
    }

    // Special case: 16-bit signed compare against 0 for SLT/SGE — N is the sign.
    if (matches!(pred, Pred::Slt | Pred::Sge))
        && instr.ops[0].ty(&sel.function) == MType::I16
    {
        if let Value::Const { bits: 0, .. } = &instr.ops[1] {
            let xo = sel.operand_of(&instr.ops[0], 0);
            sel.flags_of(&xo);
            let taken = if matches!(pred, Pred::Slt) { "bmi" } else { "bpl" };
            jump_on(sel, taken, None, false, if_true, if_false, next);
            return;
        }
    }

    if matches!(pred, Pred::Eq | Pred::Ne) {
        let words = sel_mod::words(instr.ops[0].ty(&sel.function));
        let differ = if words > 1 { Some(sel.next_label()) } else { None };
        eq_flags(sel, iid, differ.as_deref());
        let taken = if pred == Pred::Eq { "beq" } else { "bne" };
        jump_on(sel, taken, differ.as_deref(), pred == Pred::Ne, if_true, if_false, next);
    } else {
        let taken = ordered_flags(sel, iid);
        jump_on(sel, taken, None, false, if_true, if_false, next);
    }
}

/// Branch on flags: go to `if_true` if the given branch would be taken, else `if_false`.
/// The conditional only skips a JMP (blocks may be far); `differ`, if present, is a label
/// earlier code branches to; it means true if `differ_means_true`, else false.
/// Java: `jumpOn(String taken, String differ, boolean differMeansTrue, ...)`.
pub fn jump_on(
    sel: &mut Selection,
    taken: &str,
    differ: Option<&str>,
    differ_means_true: bool,
    if_true: BlockId,
    if_false: BlockId,
    next: BlockId,
) {
    let relax = differ.is_none();
    let skip = sel.next_label();
    if if_false == next {
        let inv = inverse(taken);
        sel.ins_relax(inv, Some(LOperand::Label(Label::new(skip.clone()))), relax);
        if let Some(d) = differ {
            if differ_means_true { sel.place(d); }
        }
        jump_to(sel, if_true);
        sel.place(&skip);
        if let Some(d) = differ {
            if !differ_means_true { sel.place(d); }
        }
        return;
    }
    sel.ins_relax(taken, Some(LOperand::Label(Label::new(skip.clone()))), relax);
    if let Some(d) = differ {
        if !differ_means_true { sel.place(d); }
    }
    jump_to(sel, if_false);
    sel.place(&skip);
    if let Some(d) = differ {
        if differ_means_true { sel.place(d); }
    }
    if if_true != next {
        jump_to(sel, if_true);
    }
}

// ---------------------------------------------------------------- Selection::branch_difference wiring
//
// `Selection::branch_difference` was a `panic!` stub in slice-3g. Wire the real path now so
// `ArithSelection::abds` can be exercised end-to-end.
//
// This small hook mirrors the Java approach where `Selection.branchDifference` delegates to
// `BranchSelection.difference`.

pub fn branch_difference(sel: &mut Selection, x: &Value, y: &Value) {
    difference(sel, x, y);
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::frame_layout::FrameLayout;
    use dampf_rs::source::SourcePos;
    use rust_mir::analysis::ranges::Ranges;
    use rust_mir::mir::{BlockId, Instr};

    fn pos() -> SourcePos {
        SourcePos::new(std::rc::Rc::new("t.c".to_string()), 1, 1)
    }

    fn fresh_fn(name: &str) -> Function {
        let mut f = Function::new(name.to_string(), MType::Void, Some(pos()));
        f.new_block(Some("entry"));
        f
    }

    fn mk(function: Function) -> Selection {
        let ranges = Ranges::analyze(&function);
        let layout = FrameLayout::new(&function, &ranges);
        let mut s = Selection::new(function, ranges, layout);
        for (k, v) in s.layout.offset.clone() {
            s.place.insert(k, v);
        }
        s
    }

    fn mnemonics(s: &Selection) -> Vec<String> {
        s.out.unit.items.iter().filter_map(|i| match i {
            crate::lir::LItem::Instr(ii) => Some(ii.mnemonic.clone()),
            _ => None,
        }).collect()
    }

    // ---- signed_pred / inverse ----

    #[test]
    fn signed_pred_detects_signed() {
        assert!(is_signed_pred(Pred::Slt));
        assert!(is_signed_pred(Pred::Sge));
        assert!(!is_signed_pred(Pred::Ult));
        assert!(!is_signed_pred(Pred::Eq));
    }

    #[test]
    fn inverse_swaps_branches() {
        assert_eq!(inverse("bcc"), "bcs");
        assert_eq!(inverse("bne"), "beq");
        assert_eq!(inverse("bmi"), "bpl");
    }

    // ---- has_signed_compare ----

    #[test]
    fn has_signed_compare_finds_slt_i16() {
        let mut f = fresh_fn("t");
        f.add(BlockId(0), Instr {
            op: Op::Cmp(Pred::Slt), ty: MType::I1,
            ops: vec![
                Value::Const { ty: MType::I16, bits: 1 },
                Value::Const { ty: MType::I16, bits: 2 },
            ],
            pos: pos(), block: Some(BlockId(0)),
        });
        assert!(has_signed_compare(&f));
    }

    #[test]
    fn has_signed_compare_rejects_i8() {
        let mut f = fresh_fn("t");
        f.add(BlockId(0), Instr {
            op: Op::Cmp(Pred::Slt), ty: MType::I1,
            ops: vec![
                Value::Const { ty: MType::I8, bits: 1 },
                Value::Const { ty: MType::I8, bits: 2 },
            ],
            pos: pos(), block: Some(BlockId(0)),
        });
        assert!(!has_signed_compare(&f));
    }

    // ---- jump_to ----

    #[test]
    fn jump_to_emits_jmp_with_block_label() {
        let mut f = fresh_fn("t");
        let b2 = f.new_block(Some("tgt"));
        let mut s = mk(f);
        jump_to(&mut s, b2);
        assert_eq!(mnemonics(&s), vec!["jmp"]);
    }

    // ---- cmp (truth value) ----

    #[test]
    fn cmp_eq_emits_differ_done_pattern() {
        // %0 = cmp eq i16, k, k2 — eq branch: eqFlags then bne differ; lda #1; bra done;
        // differ: lda #0; done: result -> sta
        let mut f = fresh_fn("t");
        let iid = f.add(BlockId(0), Instr {
            op: Op::Cmp(Pred::Eq), ty: MType::I1,
            ops: vec![
                Value::Const { ty: MType::I16, bits: 5 },
                Value::Const { ty: MType::I16, bits: 6 },
            ],
            pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        cmp(&mut s, iid);
        let m = mnemonics(&s);
        // lda(k), cmp(k2), bne(differ), lda(#$0001), bra(done), lda(#$0000), sta
        assert!(m.contains(&"bne".into()), "{:?}", m);
        assert!(m.contains(&"bra".into()), "{:?}", m);
        assert!(m.contains(&"sta".into()), "{:?}", m);
    }

    #[test]
    fn cmp_ult_sets_carry_and_rotates() {
        // %0 = cmp ult i16, x, y — no bias, rol a, result = C (x < y → C=0 → eor 1)
        let mut f = fresh_fn("t");
        let iid = f.add(BlockId(0), Instr {
            op: Op::Cmp(Pred::Ult), ty: MType::I1,
            ops: vec![
                Value::Const { ty: MType::I16, bits: 5 },
                Value::Const { ty: MType::I16, bits: 6 },
            ],
            pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        cmp(&mut s, iid);
        let m = mnemonics(&s);
        assert!(m.contains(&"rol".into()), "{:?}", m);
        // ULT is a "wantLess" compare, so eor #1 is emitted.
        assert!(m.contains(&"eor".into()), "{:?}", m);
    }

    #[test]
    fn cmp_uge_sets_carry_no_eor() {
        // %0 = cmp uge i16, x, y — wantLess == false → no eor
        let mut f = fresh_fn("t");
        let iid = f.add(BlockId(0), Instr {
            op: Op::Cmp(Pred::Uge), ty: MType::I1,
            ops: vec![
                Value::Const { ty: MType::I16, bits: 5 },
                Value::Const { ty: MType::I16, bits: 6 },
            ],
            pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        cmp(&mut s, iid);
        let m = mnemonics(&s);
        assert!(m.contains(&"rol".into()), "{:?}", m);
        assert!(!m.iter().any(|x| x == "eor"), "{:?}", m);
    }

    // ---- eq_flags ----

    #[test]
    fn eq_flags_const_zero_uses_flags_of() {
        // cmp eq i16, x, 0 — y's low word is 0 → flagsOf path, not lda+cmp.
        let mut f = fresh_fn("t");
        let iid = f.add(BlockId(0), Instr {
            op: Op::Cmp(Pred::Eq), ty: MType::I1,
            ops: vec![
                Value::Const { ty: MType::I16, bits: 5 },
                Value::Const { ty: MType::I16, bits: 0 },
            ],
            pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        eq_flags(&mut s, iid, None);
        let m = mnemonics(&s);
        // flags_of on a constant goes through load_always (since a_holds doesn't match a const).
        assert!(m.contains(&"lda".into()), "{:?}", m);
        assert!(!m.iter().any(|x| x == "cmp"), "unexpected cmp with 0-const: {:?}", m);
    }

    // ---- carry_flags ----

    #[test]
    fn carry_flags_ult_i16_emits_lda_cmp() {
        let mut f = fresh_fn("t");
        let iid = f.add(BlockId(0), Instr {
            op: Op::Cmp(Pred::Ult), ty: MType::I16,
            ops: vec![
                Value::Const { ty: MType::I16, bits: 5 },
                Value::Const { ty: MType::I16, bits: 6 },
            ],
            pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        let taken = carry_flags(&mut s, iid);
        assert_eq!(taken, "bcc");
        let m = mnemonics(&s);
        assert!(m.contains(&"lda".into()));
        assert!(m.contains(&"cmp".into()));
    }

    #[test]
    fn carry_flags_i32_emits_lda_cmp_lda_sbc() {
        // i32 compare: n=2 → lda x[0]; cmp y[0]; lda x[1]; sbc y[1]
        let mut f = fresh_fn("t");
        let iid = f.add(BlockId(0), Instr {
            op: Op::Cmp(Pred::Uge), ty: MType::I32,
            ops: vec![
                Value::Const { ty: MType::I32, bits: 0x10000 },
                Value::Const { ty: MType::I32, bits: 1 },
            ],
            pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        let taken = carry_flags(&mut s, iid);
        assert_eq!(taken, "bcs");
        let m = mnemonics(&s);
        assert_eq!(m, vec!["lda", "cmp", "lda", "sbc"]);
    }

    #[test]
    fn carry_flags_slt_i8_biases_const_y() {
        // signed i8 — bias = 0x80. x < y → bcc.
        let mut f = fresh_fn("t");
        let iid = f.add(BlockId(0), Instr {
            op: Op::Cmp(Pred::Slt), ty: MType::I1,
            ops: vec![
                Value::Const { ty: MType::I8, bits: 5 },
                Value::Const { ty: MType::I8, bits: 6 },
            ],
            pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        let taken = carry_flags(&mut s, iid);
        assert_eq!(taken, "bcc");
        let m = mnemonics(&s);
        assert!(m.contains(&"lda".into()));
        assert!(m.contains(&"eor".into()), "expected biased eor for signed i8 compare: {:?}", m);
        assert!(m.contains(&"cmp".into()));
    }

    // ---- compare_and_branch ----

    #[test]
    fn compare_and_branch_slt_vs_zero_i16_uses_bmi() {
        // SLT against 0 on i16 — the special shortcut uses flags_of (load a) + bmi.
        let mut f = fresh_fn("t");
        let b1 = BlockId(0);
        let t = f.new_block(Some("t"));
        let e = f.new_block(Some("e"));
        let next = f.new_block(Some("n"));
        let iid = f.add(b1, Instr {
            op: Op::Cmp(Pred::Slt), ty: MType::I1,
            ops: vec![
                Value::Const { ty: MType::I16, bits: 5 },
                Value::Const { ty: MType::I16, bits: 0 },
            ],
            pos: pos(), block: Some(b1),
        });
        let mut s = mk(f);
        compare_and_branch(&mut s, iid, t, e, next);
        let m = mnemonics(&s);
        // bmi (over a jmp-to-e) + jmp e + jmp t when t != next
        assert!(m.iter().any(|x| x == "bmi"), "{:?}", m);
        assert!(m.iter().any(|x| x == "jmp"), "{:?}", m);
    }

    #[test]
    fn compare_and_branch_eq_i16_const_falls_through_true() {
        // branch next == if_true: emit beq over jmp(if_false), one jmp (to if_false), the
        // if_true path falls through.
        let mut f = fresh_fn("t");
        let b1 = BlockId(0);
        let t = f.new_block(Some("t"));
        let e = f.new_block(Some("e"));
        let iid = f.add(b1, Instr {
            op: Op::Cmp(Pred::Eq), ty: MType::I1,
            ops: vec![
                Value::Const { ty: MType::I16, bits: 5 },
                Value::Const { ty: MType::I16, bits: 6 },
            ],
            pos: pos(), block: Some(b1),
        });
        let mut s = mk(f);
        compare_and_branch(&mut s, iid, t, e, t);
        let m = mnemonics(&s);
        assert!(m.iter().any(|x| x == "beq"), "{:?}", m);
        assert_eq!(m.iter().filter(|x| *x == "jmp").count(), 1,
            "expected exactly one jmp when if_true is next: {:?}", m);
    }

    // ---- signed_value / by_subtraction ----

    #[test]
    fn signed_value_emits_asl_lda_rol_pattern() {
        // 16-bit SLT of variables: by_subtraction fires if ranges say no overflow; without
        // ranges info we fall back to V handling: bvc(done); eor $8000; done:; asl a; lda #0; rol a
        let mut f = fresh_fn("t");
        let pid_x = f.add_param("x".into(), MType::I16);
        let pid_y = f.add_param("y".into(), MType::I16);
        let iid = f.add(BlockId(0), Instr {
            op: Op::Cmp(Pred::Slt), ty: MType::I1,
            ops: vec![Value::Param(pid_x), Value::Param(pid_y)],
            pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        signed_value(&mut s, iid);
        let m = mnemonics(&s);
        // Must contain asl, lda #0, rol at the tail.
        let last3: Vec<&str> = m.iter().rev().take(3).map(|s| s.as_str()).collect();
        assert_eq!(last3, vec!["rol", "lda", "asl"], "{:?}", m);
    }

    // ---- selection ctx wiring ----

    #[test]
    fn branch_difference_delegates() {
        // Just checks the public wiring through the free function is callable.
        let mut f = fresh_fn("t");
        let pid_x = f.add_param("x".into(), MType::I16);
        let pid_y = f.add_param("y".into(), MType::I16);
        let mut s = mk(f);
        // Give the params places so operand_of succeeds.
        s.place.insert(crate::backend::frame_layout::FrameKey::Param(pid_x), 0);
        s.place.insert(crate::backend::frame_layout::FrameKey::Param(pid_y), 2);
        branch_difference(&mut s, &Value::Param(pid_x), &Value::Param(pid_y));
        let m = mnemonics(&s);
        // lda x; sec; sbc y
        assert_eq!(m, vec!["lda", "sec", "sbc"]);
    }
}
