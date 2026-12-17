//! Instruction selection for arithmetic, shifts and casts — Rust port of
//! `dampf.backend.ArithSelection`.
//!
//! The port follows Java method for method. It reads what it needs of the function (ranges, places,
//! values held in registers, A's width) from a [`SelectionCtx`], gets MIR operands with
//! [`SelectionCtx::operand`] / [`SelectionCtx::dest`] and writes LIR with [`SelectionCtx::ins`]. The
//! compiler's is [`crate::backend::selection::Selection`]; the unit tests have one of their own that
//! records what is written.

use crate::backend::selection::number_mem;
use crate::lir::{Imm, Index, LOperand, Mem, Owner, Width};
use crate::target::snes_target;
use dampfr_mir::mir::{BinOp, BlockId, CastKind, Function, Instr, InstrId, MType, Op, Value};
use dampfr_mir::passes::strength_reduce;

// -------------------------------------------------------------- static helpers (Selection.*)

/// Number of 16-bit words a type takes in the frame. Matches Java `Selection.words(MType)`.
pub fn words(t: MType) -> usize {
    if t.size() <= 2 { 1 } else { 2 }
}

/// Immediate operand for a 16-bit constant. Java: `Selection.imm(int)`.
pub fn imm(n: u32) -> LOperand {
    LOperand::Imm(Imm::new(format!("${:04X}", n & 0xFFFF)))
}

/// Memory operand for a register of the runtime (R0, R2, ...). Java: `Selection.reg(name)`.
pub fn reg(name: &str) -> LOperand {
    LOperand::Mem(Mem::new(Width::Dp, name.to_string(), 0, Index::None, false))
}

/// Follow copy-like MIR instructions back to the source value. `null` through a `Copy` MIR node.
/// Java: `Selection.throughCopies(v)`.
pub fn through_copies<'a>(mut v: &'a Value, f: &'a Function) -> &'a Value {
    loop {
        match v {
            Value::Instr(iid) => {
                let instr = &f.nodes[iid.0];
                match &instr.op {
                    Op::Copy { .. } if !instr.ops.is_empty() => v = &instr.ops[0],
                    _ => return v,
                }
            }
            _ => return v,
        }
    }
}

/// Whether a value lives in a frame place the selector reads (not a constant, undef, or an
/// address). Mirrors ArithSelection's private `inPlace`.
fn in_place<C: SelectionCtx>(v: &Value, ctx: &C) -> bool {
    let through = through_copies(v, ctx.function());
    match through {
        Value::Param(_) => true,
        Value::Instr(i) => !ctx.is_x_resident(*i) && !ctx.is_x_step(*i),
        _ => false,
    }
}

/// Whether an instruction's result is written to its place (not only in A, folded, or in X).
pub fn stored<C: SelectionCtx>(x: InstrId, ctx: &C) -> bool {
    !ctx.is_forward(x) && !ctx.is_folded(x) && !ctx.is_fused(x)
        && !ctx.is_x_step(x) && !ctx.is_x_resident(x)
}

// -------------------------------------------------------------- SelectionCtx trait
//
// What ArithSelection needs of `Selection`, as a trait, so that the unit tests can stand in for it.

/// What ArithSelection reads and writes on the orchestrating `Selection`. Every method mirrors
/// a field or method of `dampf.backend.Selection` it reaches.
pub trait SelectionCtx {
    // --- state readers
    fn function(&self) -> &Function;
    fn m8(&self) -> bool;
    fn interrupt(&self) -> bool;
    fn is_forward(&self, i: InstrId) -> bool;
    fn is_folded(&self, i: InstrId) -> bool;
    fn is_fused(&self, i: InstrId) -> bool;
    fn is_masked(&self, i: InstrId) -> bool;
    fn is_clean_instr(&self, i: InstrId) -> bool;
    fn is_clean_value(&self, v: &Value) -> bool;
    fn has_place(&self, i: InstrId) -> bool;
    fn is_x_step(&self, i: InstrId) -> bool;
    fn is_x_resident(&self, i: InstrId) -> bool;
    fn a_holds(&self, op: &LOperand) -> bool;
    /// Value range `[lo, hi]` in the unsigned view at `block`, or `None` when ranges are off.
    fn range_unsigned(&self, v: &Value, block: Option<BlockId>) -> Option<(u64, u64)>;

    // --- operand / destination lookup
    fn operand(&self, v: &Value, word: usize) -> LOperand;
    fn dest(&self, i: InstrId, word: usize) -> LOperand;

    // --- emission
    fn ins(&mut self, mnemonic: &str, operand: Option<LOperand>);
    fn result(&mut self, i: InstrId, word: usize);
    fn mask_result(&mut self, i: InstrId);
    fn flags_of(&mut self, op: &LOperand);
    fn load_always(&mut self, op: &LOperand);
    fn label(&mut self) -> String;
    fn place(&mut self, label: &str);

    // --- sibling selectors
    fn branch_difference(&mut self, x: &Value, y: &Value);

    // --- AsmWriter extensions
    /// The first `bytes` bytes from `from` on are now `to`'s, in the place they share: no code
    /// (Java `AsmWriter.mark`).
    fn mark_copy(&mut self, to: &Owner, from: &Owner, bytes: i32);
    fn loop_bound(&mut self, loop_label: &str, bound: u32);
}

// -------------------------------------------------------------- ArithSelection
//
// A thin dispatcher: every method takes `ctx: &mut impl SelectionCtx` and mirrors the Java
// method of the same name. `select(InstrId)` dispatches to `bin`, `cast`, etc. based on the
// instruction's Op.

/// Dispatch an arithmetic/cast/shift instruction to the right emitter. Java: `select(Instr)`.
pub fn select<C: SelectionCtx>(ctx: &mut C, iid: InstrId) {
    let op = ctx.function().nodes[iid.0].op.clone();
    match op {
        Op::Bin(_) => bin(ctx, iid),
        Op::Cast(_) => cast(ctx, iid),
        _ => panic!("ArithSelection: not an arithmetic op: {op:?}"),
    }
}

/// Whether an 8-bit add/sub/mul or left shift, done in 16 bits on zero-extended operands,
/// provably gives a result below 256 (the ranges, in the unsigned view).
pub fn stays_byte<C: SelectionCtx>(ctx: &C, iid: InstrId) -> bool {
    let instr = &ctx.function().nodes[iid.0];
    let Op::Bin(op) = instr.op else { return false };
    if instr.ty != MType::I8 { return false; }
    let block = instr.block;
    let Some(x) = ctx.range_unsigned(&instr.ops[0], block) else { return false };
    let Some(y) = ctx.range_unsigned(&instr.ops[1], block) else { return false };
    match op {
        BinOp::Add => x.1 + y.1 <= 0xFF,
        BinOp::Sub => x.0 as i64 - y.1 as i64 >= 0,
        BinOp::Mul => x.1 * y.1 <= 0xFF,
        BinOp::Shl => y.0 == y.1 && y.0 < 8 && (x.1 << y.0) <= 0xFF,
        _ => false,
    }
}

/// `inc`/`dec` on a place, for `x ± 1` whose result goes back to x's place (a counter's step).
/// Returns the mnemonic (`"inc"`, `"dec"`, `"inc8"`, `"dec8"`) or `None`.
pub fn inc_dec<C: SelectionCtx>(ctx: &C, iid: InstrId) -> Option<String> {
    let instr = &ctx.function().nodes[iid.0];
    let Op::Bin(bop) = instr.op else { return None };
    let ty = instr.ty;
    if ty != MType::I16 && ty != MType::I8 { return None; }
    if ctx.m8() || ctx.is_forward(iid) || !ctx.has_place(iid) { return None; }
    if !matches!(&instr.ops[1], Value::Const { .. }) { return None; }
    if matches!(&instr.ops[0], Value::Const { .. }) { return None; }
    let x_through = through_copies(&instr.ops[0], ctx.function());
    if let Value::Instr(i) = x_through {
        if !stored(*i, ctx) { return None; }
    }
    if ctx.operand(&instr.ops[0], 0) != ctx.dest(iid, 0) { return None; }
    if bop != BinOp::Add { return None; }   // canonical: x - c is x + (-c)
    let k_bits = match &instr.ops[1] { Value::Const { bits, .. } => *bits, _ => return None };
    let c = ty.signed(k_bits);
    let base = if c == 1 { "inc" } else if c == -1 { "dec" } else { return None };
    // A clean result: 8-bit inc/dec keeps the high byte, which must be 0 already.
    if ty == MType::I8 && (ctx.is_masked(iid) || (c == -1 && ctx.is_clean_instr(iid))) {
        let x_clean = matches!(x_through, Value::Param(_)) || ctx.is_clean_value(x_through);
        return if x_clean { Some(format!("{base}8")) } else { None };
    }
    Some(base.to_string())
}

/// A step by 1 in memory ([`crate::backend::frame_layout::FrameLayout::steps`]): INC or DEC of
/// the variable itself, in 8 bits for an i8, and of an element at an index with X. INC and DEC have
/// no long form and no absolute,Y form: a variable reached long is loaded, stepped in A and stored,
/// in the same width, and so is an element whose index cannot go into X because X holds a loop's
/// counter (with Y; `selection_plan::other_index` admits no counter in X where the element is in
/// the direct page or reached long). Either way N and Z are the step's, for its comparison with 0.
/// Java: `memoryStep`.
pub fn memory_step(sel: &mut crate::backend::selection::Selection, iid: InstrId) {
    let store = sel.layout.steps[&iid];
    let a = sel.address(&sel.function.nodes[store.0].ops[0].clone());
    let f = sel.fixed(&a.base, a.offset).expect("a step's variable is at a fixed address");
    let instr = &sel.function.nodes[iid.0];
    let Value::Const { bits, .. } = instr.ops[1] else { panic!("a step adds a constant") };
    let m = if instr.ty.signed(bits) == 1 { "inc" } else { "dec" };
    let bytes = instr.ty == MType::I8;
    let mut in_a = f.width == Width::Long;
    let width = || Some(LOperand::Imm(Imm::new("$20")));
    if bytes {
        sel.ins("sep", width());
    }
    let mut at = LOperand::Mem(f);
    if let Some(index) = &a.index {
        // INC and DEC have no absolute,Y form: with m fixed_at indexes with X, with LDA it may take Y
        let ix = through_copies(index, &sel.function).clone();
        let x = matches!(ix, Value::Instr(i) if sel.x_resident.contains_key(&i) || sel.x_steps.contains_key(&i))
            || sel.x_taken.is_none();
        at = crate::backend::memory_selection::fixed_at(sel, &a, 0, if x && !in_a { m } else { "lda" })
            .expect("a step's variable is at a fixed address");
        in_a |= matches!(&at, LOperand::Mem(mem) if mem.index == Index::Y);
    }
    if in_a {
        sel.ins("lda", Some(at.clone()));
        sel.ins(m, Some(LOperand::Acc(crate::lir::Acc)));
        sel.ins("sta", Some(at));
    } else {
        sel.ins(m, Some(at));
    }
    if bytes {
        sel.ins("rep", width());
    }
    sel.nz_step = Some(iid);
}

// -------------------------------------------------------------- Bin dispatch

pub fn bin<C: SelectionCtx>(ctx: &mut C, iid: InstrId) {
    let instr = &ctx.function().nodes[iid.0].clone();
    let Op::Bin(op) = instr.op else { panic!("bin called with non-Bin op") };
    let t = instr.ty;
    let n = words(t);
    let mut x = instr.ops[0].clone();
    let mut y = instr.ops[1].clone();

    match op {
        BinOp::Add | BinOp::Sub => {
            let step = inc_dec(ctx, iid);
            if let Some(ref s) = step {
                // stepped in the place of x, which it shares: x's bytes are its own now (no code)
                let from = ctx.operand(&x, 0);
                let to = ctx.dest(iid, 0);
                if let (LOperand::Mem(from_m), LOperand::Mem(to_m)) = (&from, &to) {
                    if let (Some(from_o), Some(to_o)) = (&from_m.owner, &to_m.owner) {
                        ctx.mark_copy(to_o, from_o, 2);
                    }
                }
                if s.ends_with('8') {
                    ctx.ins("sep", Some(LOperand::Imm(Imm::new("$20"))));
                    ctx.ins(&s[..3], Some(ctx.dest(iid, 0)));
                    ctx.ins("rep", Some(LOperand::Imm(Imm::new("$20"))));
                    return;
                }
                ctx.ins(s, Some(ctx.dest(iid, 0)));
                return;
            }
            if n == 1 && op == BinOp::Add {
                let y_op = ctx.operand(&y, 0);
                if ctx.a_holds(&y_op) {
                    std::mem::swap(&mut x, &mut y);
                }
            }
            ctx.ins(if op == BinOp::Add { "clc" } else { "sec" }, None);
            for w in 0..n {
                ctx.ins("lda", Some(ctx.operand(&x, w)));
                ctx.ins(if op == BinOp::Add { "adc" } else { "sbc" }, Some(ctx.operand(&y, w)));
                ctx.mask_result(iid);
                ctx.result(iid, w);
            }
        }
        BinOp::And | BinOp::Or | BinOp::Xor => {
            if n == 1 {
                let y_op = ctx.operand(&y, 0);
                if ctx.a_holds(&y_op) {
                    std::mem::swap(&mut x, &mut y);
                }
            }
            let mn = match op { BinOp::And => "and", BinOp::Or => "ora", _ => "eor" };
            for w in 0..n {
                ctx.ins("lda", Some(ctx.operand(&x, w)));
                ctx.ins(mn, Some(ctx.operand(&y, w)));
                if n == 1 {
                    ctx.mask_result(iid);
                }
                ctx.result(iid, w);
            }
        }
        BinOp::Mul => {
            let x_const = matches!(&x, Value::Const { .. });
            let y_const = matches!(&y, Value::Const { .. });
            if n == 1 && x_const != y_const {
                let (v, c) = if x_const {
                    let Value::Const { bits, .. } = &x else { unreachable!() };
                    (y.clone(), *bits)
                } else {
                    let Value::Const { bits, .. } = &y else { unreachable!() };
                    (x.clone(), *bits)
                };
                multiply_by(ctx, &v, c, t);
                ctx.mask_result(iid);
                ctx.result(iid, 0);
            } else if byte_factors(ctx, iid) {
                ctx.ins("sep", Some(LOperand::Imm(Imm::new("$20"))));
                ctx.ins("lda", Some(ctx.operand(&x, 0)));
                ctx.ins("sta", Some(wrmpya()));
                ctx.ins("lda", Some(ctx.operand(&y, 0)));
                ctx.ins("sta", Some(wrmpyb()));
                ctx.ins("nop", None);
                ctx.ins("nop", None);
                ctx.ins("rep", Some(LOperand::Imm(Imm::new("$20"))));
                ctx.ins("lda", Some(rdmpy()));
                ctx.mask_result(iid);
                ctx.result(iid, 0);
            } else if n == 1 {
                ctx.ins("lda", Some(ctx.operand(&y, 0)));
                ctx.ins("sta", Some(reg("R0")));
                ctx.ins("lda", Some(ctx.operand(&x, 0)));
                ctx.ins("jsl", Some(LOperand::Label(crate::lir::Label::new(
                    if ctx.interrupt() { "dampf_mul16_soft" } else { "dampf_mul16" }))));
                ctx.mask_result(iid);
                ctx.result(iid, 0);
            } else {
                to32(ctx, &x, reg("R0"), reg("R2"));
                to32(ctx, &y, reg("R4"), reg("R6"));
                ctx.ins("jsl", Some(LOperand::Label(crate::lir::Label::new(
                    if ctx.interrupt() { "dampf_mul32_soft" } else { "dampf_mul32" }))));
                from32(ctx, iid, reg("R8"), reg("R10"));
            }
        }
        BinOp::Udiv | BinOp::Urem => {
            let rem = op == BinOp::Urem;
            if n == 1 {
                ctx.ins("lda", Some(ctx.operand(&y, 0)));
                ctx.ins("sta", Some(reg("R0")));
                ctx.ins("lda", Some(ctx.operand(&x, 0)));
                ctx.ins("jsl", Some(LOperand::Label(crate::lir::Label::new("dampf_udiv16"))));
                if rem { ctx.ins("lda", Some(reg("R2"))); }
                ctx.result(iid, 0);
            } else {
                to32(ctx, &x, reg("R0"), reg("R2"));
                to32(ctx, &y, reg("R4"), reg("R6"));
                ctx.ins("jsl", Some(LOperand::Label(crate::lir::Label::new("dampf_udiv32"))));
                let (lo_name, hi_name) = if rem { ("R12", "R14") } else { ("R8", "R10") };
                from32(ctx, iid, reg(lo_name), reg(hi_name));
            }
        }
        BinOp::Sdiv | BinOp::Srem => {
            let rem = op == BinOp::Srem;
            if n == 1 {
                sign_extend(ctx, &x, t, reg("R0"), reg("R2"));
                sign_extend(ctx, &y, t, reg("R4"), reg("R6"));
            } else {
                to32(ctx, &x, reg("R0"), reg("R2"));
                to32(ctx, &y, reg("R4"), reg("R6"));
            }
            ctx.ins("jsl", Some(LOperand::Label(crate::lir::Label::new("dampf_sdiv32"))));
            if n == 1 {
                let r = if rem { reg("R12") } else { reg("R8") };
                ctx.ins("lda", Some(r));
                ctx.mask_result(iid);
                ctx.result(iid, 0);
            } else {
                let (lo_name, hi_name) = if rem { ("R12", "R14") } else { ("R8", "R10") };
                from32(ctx, iid, reg(lo_name), reg(hi_name));
            }
        }
        BinOp::Shl | BinOp::Lshr | BinOp::Ashr => shift(ctx, iid),
        BinOp::Abds => abs_diff(ctx, iid),
    }
}

// -------------------------------------------------------------- AbsDiff

fn abs_diff<C: SelectionCtx>(ctx: &mut C, iid: InstrId) {
    let instr = ctx.function().nodes[iid.0].clone();
    if instr.ty != MType::I16 {
        panic!("abds of {}: only i16 is made", instr.ty);
    }
    let negate = ctx.label();
    let done = ctx.label();
    let is_zero = matches!(&instr.ops[1], Value::Const { bits: 0, .. });
    if is_zero {
        let op0 = ctx.operand(&instr.ops[0], 0);
        ctx.flags_of(&op0);
        ctx.ins("bpl", Some(LOperand::Label(crate::lir::Label::new(&done))));
    } else {
        ctx.branch_difference(&instr.ops[0], &instr.ops[1]);
        let no_overflow = ctx.label();
        ctx.ins("bvc", Some(LOperand::Label(crate::lir::Label::new(&no_overflow))));
        ctx.ins("bpl", Some(LOperand::Label(crate::lir::Label::new(&negate))));
        ctx.ins("bra", Some(LOperand::Label(crate::lir::Label::new(&done))));
        ctx.place(&no_overflow);
        ctx.ins("bpl", Some(LOperand::Label(crate::lir::Label::new(&done))));
    }
    ctx.place(&negate);
    ctx.ins("eor", Some(imm(0xFFFF)));
    ctx.ins("inc", Some(LOperand::Acc(crate::lir::Acc)));
    ctx.place(&done);
    ctx.result(iid, 0);
}

fn wrmpya() -> LOperand { LOperand::Mem(number_mem(snes_target::WRMPYA as i64)) }
fn wrmpyb() -> LOperand { LOperand::Mem(number_mem(snes_target::WRMPYB as i64)) }
fn rdmpy() -> LOperand { LOperand::Mem(number_mem(snes_target::RDMPY as i64)) }

/// Whether `x * y` is the 16-bit product of two bytes (an i8, or an i16 whose factors have
/// known unsigned range <= 0xFF). Not in interrupt code (ADR-6FM9TXV4).
pub fn byte_factors<C: SelectionCtx>(ctx: &C, iid: InstrId) -> bool {
    let instr = &ctx.function().nodes[iid.0];
    let Op::Bin(bop) = instr.op else { return false };
    if ctx.interrupt() || bop != BinOp::Mul { return false; }
    if matches!(&instr.ops[0], Value::Const { .. }) || matches!(&instr.ops[1], Value::Const { .. }) { return false; }
    if !in_place(&instr.ops[0], ctx) || !in_place(&instr.ops[1], ctx) { return false; }
    if instr.ty == MType::I8 { return true; }
    if instr.ty != MType::I16 { return false; }
    let block = instr.block;
    let Some(x) = ctx.range_unsigned(&instr.ops[0], block) else { return false };
    let Some(y) = ctx.range_unsigned(&instr.ops[1], block) else { return false };
    x.1 <= 0xFF && y.1 <= 0xFF
}

// -------------------------------------------------------------- multiply_by + shiftA

/// `A = x * c` (low 16 bits), by NAF digits of `c` (Horner); runs of shifts of 8+ use XBA.
fn multiply_by<C: SelectionCtx>(ctx: &mut C, x: &Value, c: i64, t: MType) {
    let digits = strength_reduce::naf(t.wrap(c), 16);
    if digits.is_empty() {
        ctx.ins("lda", Some(imm(0)));
        return;
    }
    let xs = ctx.operand(x, 0);
    let top = digits.last().unwrap().0 as i32;
    ctx.ins("lda", Some(xs.clone()));
    if !digits.last().unwrap().1 {
        // top digit is -1 (only for a constant of 2^16 - ...): start from -x
        ctx.ins("eor", Some(imm(0xFFFF)));
        ctx.ins("inc", Some(LOperand::Acc(crate::lir::Acc)));
    }
    let mut k: i32 = digits.len() as i32 - 2;
    let mut shifts: i32 = 0;
    for pos in (0..top).rev() {
        shifts += 1;
        if k >= 0 && digits[k as usize].0 as i32 == pos {
            shift_a(ctx, BinOp::Shl, shifts);
            shifts = 0;
            if digits[k as usize].1 {
                ctx.ins("clc", None);
                ctx.ins("adc", Some(xs.clone()));
            } else {
                ctx.ins("sec", None);
                ctx.ins("sbc", Some(xs.clone()));
            }
            k -= 1;
        }
    }
    shift_a(ctx, BinOp::Shl, shifts);
}

fn to32<C: SelectionCtx>(ctx: &mut C, v: &Value, lo: LOperand, hi: LOperand) {
    ctx.ins("lda", Some(ctx.operand(v, 0)));
    ctx.ins("sta", Some(lo));
    ctx.ins("lda", Some(ctx.operand(v, 1)));
    ctx.ins("sta", Some(hi));
}

fn from32<C: SelectionCtx>(ctx: &mut C, iid: InstrId, lo: LOperand, hi: LOperand) {
    ctx.ins("lda", Some(lo));
    ctx.result(iid, 0);
    ctx.ins("lda", Some(hi));
    ctx.result(iid, 1);
}

/// `A = v as a signed 16-bit number` (sign-extending from i1/i8/i16).
pub fn load_signed_16<C: SelectionCtx>(ctx: &mut C, v: &Value, t: MType) {
    ctx.ins("lda", Some(ctx.operand(v, 0)));
    let m: u32 = match t { MType::I8 => 0x80, MType::I1 => 1, _ => 0 };
    if m != 0 {
        ctx.ins("eor", Some(imm(m)));
        ctx.ins("sec", None);
        ctx.ins("sbc", Some(imm(m)));
    }
}

/// Stores A (a signed 16-bit number) to `lo` and its sign (0 or $FFFF) to `hi`.
pub fn store_with_sign<C: SelectionCtx>(ctx: &mut C, lo: LOperand, hi: LOperand) {
    let positive = ctx.label();
    ctx.ins("sta", Some(lo));
    ctx.ins("ldx", Some(imm(0)));
    ctx.ins("cmp", Some(imm(0x8000)));
    ctx.ins("bcc", Some(LOperand::Label(crate::lir::Label::new(&positive))));
    ctx.ins("dex", None);
    ctx.place(&positive);
    ctx.ins("stx", Some(hi));
}

pub fn sign_extend<C: SelectionCtx>(ctx: &mut C, v: &Value, t: MType, lo: LOperand, hi: LOperand) {
    load_signed_16(ctx, v, t);
    store_with_sign(ctx, lo, hi);
}

// -------------------------------------------------------------- shifts

/// Whether a shift is unrolled (one by a constant below the width). Shifts by a variable count,
/// and by the width or more, loop.
pub fn unrolled(instr: &Instr) -> bool {
    let Op::Bin(_) = instr.op else { return false };
    let Value::Const { bits, .. } = &instr.ops[1] else { return false };
    *bits >= 0 && (*bits as u32) < instr.ty.bits()
}

const WORD_SHIFT: i32 = 3;

pub fn shift<C: SelectionCtx>(ctx: &mut C, iid: InstrId) {
    let instr = ctx.function().nodes[iid.0].clone();
    let Op::Bin(bop) = instr.op else { panic!("shift called with non-Bin op") };
    let t = instr.ty;
    let bits = t.bits() as i32;
    let x = instr.ops[0].clone();
    let y = instr.ops[1].clone();
    if unrolled(&instr) {
        let count = match &y { Value::Const { bits, .. } => *bits as i32, _ => unreachable!() };
        unrolled_shift(ctx, iid, count);
        return;
    }
    // X = the shift count, at most the width
    match &y {
        Value::Const { bits: kb, .. } => {
            ctx.ins("ldx", Some(imm((*kb).min(bits as i64) as u32)));
        }
        _ => {
            let have = ctx.label();
            let big = ctx.label();
            let y_ty = y.ty(ctx.function());
            if words(y_ty) == 2 {
                let op1 = ctx.operand(&y, 1);
                ctx.load_always(&op1);
                ctx.ins("bne", Some(LOperand::Label(crate::lir::Label::new(&big))));
            }
            ctx.ins("lda", Some(ctx.operand(&y, 0)));
            ctx.ins("cmp", Some(imm(bits as u32)));
            ctx.ins("bcc", Some(LOperand::Label(crate::lir::Label::new(&have))));
            ctx.place(&big);
            ctx.ins("lda", Some(imm(bits as u32)));
            ctx.place(&have);
            ctx.ins("tax", None);
        }
    }
    let loop_lbl = ctx.label();
    let done = ctx.label();
    if words(t) == 1 {
        if bop == BinOp::Ashr {
            load_signed_16(ctx, &x, t);
        } else {
            ctx.ins("lda", Some(ctx.operand(&x, 0)));
        }
        ctx.ins("cpx", Some(imm(0)));
        ctx.ins("beq", Some(LOperand::Label(crate::lir::Label::new(&done))));
        ctx.place(&loop_lbl);
        ctx.loop_bound(&loop_lbl, bits as u32);
        match bop {
            BinOp::Shl => ctx.ins("asl", Some(LOperand::Acc(crate::lir::Acc))),
            BinOp::Lshr => ctx.ins("lsr", Some(LOperand::Acc(crate::lir::Acc))),
            _ => {
                ctx.ins("cmp", Some(imm(0x8000)));
                ctx.ins("ror", Some(LOperand::Acc(crate::lir::Acc)));
            }
        }
        ctx.ins("dex", None);
        ctx.ins("bne", Some(LOperand::Label(crate::lir::Label::new(&loop_lbl))));
        ctx.place(&done);
        ctx.mask_result(iid);
        ctx.result(iid, 0);
    } else {
        let lo = ctx.dest(iid, 0);
        let hi = ctx.dest(iid, 1);
        to32(ctx, &x, lo.clone(), hi.clone());
        ctx.ins("cpx", Some(imm(0)));
        ctx.ins("beq", Some(LOperand::Label(crate::lir::Label::new(&done))));
        ctx.place(&loop_lbl);
        ctx.loop_bound(&loop_lbl, bits as u32);
        step_both(ctx, bop, lo.clone(), hi.clone());
        ctx.ins("dex", None);
        ctx.ins("bne", Some(LOperand::Label(crate::lir::Label::new(&loop_lbl))));
        ctx.place(&done);
    }
}

/// Shifts a 32-bit value in `lo`/`hi` by one place, in memory.
fn step_both<C: SelectionCtx>(ctx: &mut C, op: BinOp, lo: LOperand, hi: LOperand) {
    match op {
        BinOp::Shl => {
            ctx.ins("asl", Some(lo));
            ctx.ins("rol", Some(hi));
        }
        BinOp::Lshr => {
            ctx.ins("lsr", Some(hi));
            ctx.ins("ror", Some(lo));
        }
        _ => {
            ctx.ins("lda", Some(hi.clone()));
            ctx.ins("cmp", Some(imm(0x8000)));
            ctx.ins("ror", Some(hi));
            ctx.ins("ror", Some(lo));
        }
    }
}

/// Shifts A (a 16-bit word; signed for ASHR) by `count` places (0..15). From 8 places on, the
/// bytes swap (`XBA`); the rest goes a place at a time.
fn shift_a<C: SelectionCtx>(ctx: &mut C, op: BinOp, mut count: i32) {
    if count >= 8 {
        ctx.ins("xba", None);
        match op {
            BinOp::Shl => ctx.ins("and", Some(imm(0xFF00))),
            BinOp::Lshr => ctx.ins("and", Some(imm(0x00FF))),
            _ => {
                ctx.ins("and", Some(imm(0x00FF)));
                ctx.ins("eor", Some(imm(0x0080)));
                ctx.ins("sec", None);
                ctx.ins("sbc", Some(imm(0x0080)));
            }
        }
        count -= 8;
    }
    for _ in 0..count {
        match op {
            BinOp::Shl => ctx.ins("asl", Some(LOperand::Acc(crate::lir::Acc))),
            BinOp::Lshr => ctx.ins("lsr", Some(LOperand::Acc(crate::lir::Acc))),
            _ => {
                ctx.ins("cmp", Some(imm(0x8000)));
                ctx.ins("ror", Some(LOperand::Acc(crate::lir::Acc)));
            }
        }
    }
}

pub fn unrolled_shift<C: SelectionCtx>(ctx: &mut C, iid: InstrId, count: i32) {
    let instr = ctx.function().nodes[iid.0].clone();
    let Op::Bin(bop) = instr.op else { panic!("unrolled_shift called with non-Bin op") };
    let t = instr.ty;
    let x = instr.ops[0].clone();
    if words(t) == 1 {
        if bop == BinOp::Ashr {
            load_signed_16(ctx, &x, t);
        } else {
            ctx.ins("lda", Some(ctx.operand(&x, 0)));
        }
        shift_a(ctx, bop, count);
        ctx.mask_result(iid);
        ctx.result(iid, 0);
        return;
    }
    let lo = ctx.dest(iid, 0);
    let hi = ctx.dest(iid, 1);
    let xl = ctx.operand(&x, 0);
    let xh = ctx.operand(&x, 1);
    let right = match bop { BinOp::Shl => None, other => Some(other) };
    if count >= 16 {
        match right {
            None => {
                ctx.ins("lda", Some(xl));
                shift_a(ctx, BinOp::Shl, count - 16);
                ctx.ins("sta", Some(hi));
                ctx.ins("stz", Some(lo));
            }
            Some(op) => {
                ctx.ins("lda", Some(xh));
                shift_a(ctx, op, count - 16);
                if op == BinOp::Lshr {
                    ctx.ins("sta", Some(lo));
                    ctx.ins("stz", Some(hi));
                } else {
                    store_with_sign(ctx, lo, hi);
                }
            }
        }
        return;
    }
    if count >= WORD_SHIFT {
        match right {
            None => {
                // hi = H << c | L >> 16-c, lo = L << c
                ctx.ins("lda", Some(xh.clone()));
                shift_a(ctx, BinOp::Shl, count);
                ctx.ins("sta", Some(hi.clone()));
                ctx.ins("lda", Some(xl.clone()));
                shift_a(ctx, BinOp::Lshr, 16 - count);
                ctx.ins("ora", Some(hi.clone()));
                ctx.ins("sta", Some(hi));
                ctx.ins("lda", Some(xl));
                shift_a(ctx, BinOp::Shl, count);
                ctx.ins("sta", Some(lo));
            }
            Some(op) => {
                // lo = L >> c | H << 16-c, hi = H >> c
                ctx.ins("lda", Some(xl.clone()));
                shift_a(ctx, BinOp::Lshr, count);
                ctx.ins("sta", Some(lo.clone()));
                ctx.ins("lda", Some(xh.clone()));
                shift_a(ctx, BinOp::Shl, 16 - count);
                ctx.ins("ora", Some(lo.clone()));
                ctx.ins("sta", Some(lo));
                ctx.ins("lda", Some(xh));
                shift_a(ctx, op, count);
                ctx.ins("sta", Some(hi));
            }
        }
        return;
    }
    to32(ctx, &x, lo.clone(), hi.clone());
    for _ in 0..count {
        step_both(ctx, bop, lo.clone(), hi.clone());
    }
}

// -------------------------------------------------------------- cast

pub fn cast<C: SelectionCtx>(ctx: &mut C, iid: InstrId) {
    let instr = ctx.function().nodes[iid.0].clone();
    let Op::Cast(kind) = instr.op else { panic!("cast called with non-Cast op") };
    let from_ty = instr.ops[0].ty(ctx.function());
    let to_ty = instr.ty;
    if kind == CastKind::Sext {
        load_signed_16(ctx, &instr.ops[0], from_ty);
        if words(to_ty) == 1 {
            ctx.mask_result(iid);
            ctx.result(iid, 0);
        } else {
            store_with_sign(ctx, ctx.dest(iid, 0), ctx.dest(iid, 1));
        }
        return;
    }
    // zext, trunc, ptrtoint, inttoptr: low bits, zero-extended
    ctx.ins("lda", Some(ctx.operand(&instr.ops[0], 0)));
    ctx.mask_result(iid);
    ctx.result(iid, 0);
    if words(to_ty) == 2 {
        if words(from_ty) == 2 {
            ctx.ins("lda", Some(ctx.operand(&instr.ops[0], 1)));
            ctx.result(iid, 1);
        } else {
            ctx.ins("stz", Some(ctx.dest(iid, 1)));
        }
    }
}

// -------------------------------------------------------------- tests

#[cfg(test)]
mod tests;
