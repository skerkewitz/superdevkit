//! Rust port of `dampf.backend.BranchSelection` (341 LOC Java) — instruction selection for
//! comparisons, jumps and branches (in their long form; [`crate::lir::passes::branch_relax`]
//! later shortens where it can).
//!
//! The port is faithful to Java: [`cmp`] produces the truth value of a comparison, and
//! [`compare_and_branch`] translates a `Cmp`-feeding-`Branch` pair into flags + a jump pair.
//! Helpers (`difference`, `signed_value`, `eq_flags`, `ordered_flags`, `carry_flags`,
//! `signed_flags`, `jump_on`, `jump_to`, `inverse`) are public within the crate so the
//! driver and SwitchSelection can call them.
//!
//! The `biased` field on [`Selection`] controls whether 16-bit signed comparisons go through
//! the biased (x ^ $8000) form or by subtraction; `MirCodeGen` picks the cheaper form per
//! function and sets the flag before calling the selector. Both paths are implemented here.

use dampfr_mir::mir::{BlockId, Function, InstrId, MType, Op, Pred, Value};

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
                let word = *bits >> shift & 0xFFFF;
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
            let word = (*bits >> shift & 0xFFFF) ^ bias as i64;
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
    if let Value::Instr(s) = x {
        if let Some(&store) = sel.layout.steps.get(s) {
            if sel.nz_step != Some(*s) {
                // φ copies came after the step: the variable again, in the step's width
                let a = sel.address(&sel.function.nodes[store.0].ops[0].clone());
                if a.index.is_some() {
                    panic!("φ copies after the step of an element (FrameLayout::step_test)");
                }
                let bytes = sel.function.nodes[s.0].ty == MType::I8;
                if bytes {
                    sel.ins("sep", Some(LOperand::Imm(sel_mod::width_imm())));
                }
                let at = sel.fixed(&a.base, a.offset).expect("a step's variable is at a fixed address");
                sel.load_always(&LOperand::Mem(at));
                if bytes {
                    sel.ins("rep", Some(LOperand::Imm(sel_mod::width_imm())));
                }
            }
            let taken: &'static str = match pred {
                Pred::Eq => "beq",
                Pred::Ne => "bne",
                Pred::Slt => "bmi",
                _ => "bpl", // SGE (FrameLayout::step_test admits no other)
            };
            jump_on(sel, taken, None, false, if_true, if_false, next);
            return;
        }
    }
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
// For `ArithSelection::abds`. This small hook mirrors the Java approach where `Selection.branchDifference` delegates to
// `BranchSelection.difference`.

pub fn branch_difference(sel: &mut Selection, x: &Value, y: &Value) {
    difference(sel, x, y);
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests;
