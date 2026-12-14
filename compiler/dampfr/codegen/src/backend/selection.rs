//! Rust port of `dampf.backend.Selection` (609 LOC Java) — the shared state of instruction
//! selection: the places of values, the LIR being written, and what the registers hold while
//! it is written. The per-kind selectors (`ArithSelection`, `BranchSelection`,
//! `MemorySelection`, `CallSelection`, `SwitchSelection`) live elsewhere and read/write this
//! state; this slice (3g) ports Selection and SelectionPlan with unit tests, and wires
//! [`crate::backend::arith_selection::SelectionCtx`] to the new Selection. The sibling
//! `BranchSelection`, `CallSelection`, the rest of `MemorySelection`, and `RegisterChoice`
//! stay deferred — Selection exposes the state those selectors need as public fields.
//!
//! See [`crate::backend::selection_plan::SelectionPlan`] for the pre-pass that populates
//! `forward`, `masked`, `clean`, `y_indexes`, and the X-counter sets.
//!
//! ## Caveats
//!
//! * `branch_difference` is a stub: it calls `panic!` so ArithSelection's `abds` path (the
//!   only caller) is exercised in isolation only. Full implementation lands with
//!   `BranchSelection` in slice 3h.
//! * `operand`/`dest` assume the caller has populated `place` (and `incoming` for φ copies).
//!   The real driver — `MirCodeGen.layout()` — builds those from `FrameLayout.offset` plus
//!   the base of each function's frame. Tests populate `place` directly.

use dampfr_frontend::collections::{HashMap, HashSet};
use std::rc::Rc;

use dampfr_mir::analysis::ranges::Ranges;
use dampfr_mir::mir::{BlockId, Function, InstrId, MType, ParamId, Value};
use dampfr_mir::range::Range;

use crate::backend::asm_writer::AsmWriter;
use crate::backend::frame_layout::{Address, FrameKey, FrameLayout};
use crate::backend::visitor_driver::SourceLines;
use crate::lir::{Imm, Index, LFunction, LOperand, MarkCopy, Mem, Owner, Raw, Width, FRAME};
use crate::snes;

// ---------------------------------------------------------------- helpers

/// A hashable surrogate of `Value` — identifies params and instructions, enough for the sets
/// that Java keys by object identity. Constants, undefs, and addresses need no key: the sets
/// never contain them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ValueKey {
    Param(ParamId),
    Instr(InstrId),
}

impl ValueKey {
    pub fn of(v: &Value) -> Option<Self> {
        match v {
            Value::Param(p) => Some(ValueKey::Param(*p)),
            Value::Instr(i) => Some(ValueKey::Instr(*i)),
            _ => None,
        }
    }
}

/// The `dampf_ptr+0` direct page slot — pointer P.
pub fn ptr_p() -> Mem {
    Mem::new(Width::Dp, "dampf_ptr", 0, Index::None, false)
}

/// The `dampf_ptr+4` direct page slot — pointer Q.
pub fn ptr_q() -> Mem {
    Mem::new(Width::Dp, "dampf_ptr", 4, Index::None, false)
}

pub fn via_p() -> Mem {
    Mem::new(Width::None, "dampf_ptr", 0, Index::Y, true)
}

pub fn via_q() -> Mem {
    Mem::new(Width::None, "dampf_ptr", 4, Index::Y, true)
}

/// Words a type takes in the frame. Java: `Selection.words(MType)`.
pub fn words(t: MType) -> usize {
    if t.size() <= 2 { 1 } else { 2 }
}

/// Immediate `#$XXXX`.
pub fn imm(v: i64) -> Imm {
    Imm::new(format!("${:04X}", (v & 0xFFFF) as u32))
}

/// The operand for an address given as a number (a hardware register): long, since the data bank
/// is work RAM and an absolute `$2100` would reach `$7E:2100`. Java: `Selection.number`.
pub fn number_mem(address: i64) -> Mem {
    Mem::new(width_for(snes::number_reach()), format!("${:06X}", (address & 0xFFFFFF) as u64), 0, Index::None, false)
}

/// A register of the runtime in the direct page (`z:R0`).
pub fn reg(name: &str) -> Mem {
    Mem::new(Width::Dp, name, 0, Index::None, false)
}

/// Width of a memory operand for a target reach: long or left to the assembler.
pub fn width_for(reach: snes::Reach) -> Width {
    match reach { snes::Reach::Long => Width::Long, _ => Width::None }
}

/// Two operands count as the same frame place if both the LOperand equality AND their owner
/// (if any) match. Java: `Selection.same`.
pub fn same(a: Option<&LOperand>, b: Option<&LOperand>) -> bool {
    let (Some(a), Some(b)) = (a, b) else { return false };
    if a != b { return false; }
    match (a, b) {
        (LOperand::Mem(m), LOperand::Mem(n)) => m.owner == n.owner,
        _ => true,
    }
}

/// The offset of a direct frame place (`z:dampf_frame+6`), -1 for anything else.
pub fn frame_offset(op: &LOperand) -> i32 {
    match op {
        LOperand::Mem(m) => m.frame_offset(),
        _ => -1,
    }
}

/// Follow through transparent MIR instructions (zero-cost casts, etc.). Used by the selector
/// to look through casts where the bytes do not change.
pub fn through_copies<'a>(mut v: &'a Value, f: &'a Function) -> &'a Value {
    loop {
        match v {
            Value::Instr(iid) if crate::backend::frame_layout::transparent(f, *iid) => {
                v = &f.nodes[iid.0].ops[0];
            }
            _ => return v,
        }
    }
}

// ---------------------------------------------------------------- Holds

/// The operand(s) A is known to equal — a frame place matched by address AND owner. Forgotten
/// at labels, calls and stores through pointers, and when an instruction changes A; a place is
/// dropped when something else writes it or a neighbouring byte.
#[derive(Default, Debug, Clone)]
pub struct Holds {
    pub ops: Vec<LOperand>,
}

impl Holds {
    pub fn contains(&self, o: &LOperand) -> bool {
        self.ops.iter().any(|h| same(Some(h), Some(o)))
    }
    pub fn add(&mut self, o: LOperand) {
        if !self.contains(&o) { self.ops.push(o); }
    }
    pub fn clear(&mut self) { self.ops.clear(); }
    pub fn remove_if<F: FnMut(&LOperand) -> bool>(&mut self, mut p: F) {
        self.ops.retain(|o| !p(o));
    }
}

// ---------------------------------------------------------------- Selection

/// The accumulator's width bit of REP and SEP (`$20`).
pub fn width_imm() -> Imm { Imm::new("$20") }

/// A convenience for `LOperand::Imm(width_imm())` equality checks.
pub fn is_width_imm(op: &LOperand) -> bool {
    matches!(op, LOperand::Imm(i) if i.expr == "$20")
}

/// Shared state of MIR → LIR selection.
pub struct Selection {
    pub function: Function,
    pub ranges: Ranges,
    pub layout: FrameLayout,
    pub out: AsmWriter,

    /// The absolute frame address symbol (`dampf_frame` in main code, `dampf_frame_irq` in an
    /// interrupt context).
    pub abs_frame: String,
    /// Running inside an interrupt context: no hardware multiplier (ADR-6FM9TXV4).
    pub interrupt: bool,

    // ---- places and incoming (keyed by MIR object)
    pub place: HashMap<FrameKey, i32>,
    pub incoming: HashMap<InstrId, i32>,

    // ---- SelectionPlan outputs
    pub forward: HashSet<InstrId>,
    pub masked: HashSet<InstrId>,
    pub clean: HashSet<ValueKey>,
    /// Values, not keys: an index can be a constant.
    pub y_indexes: HashSet<Value>,
    pub x_resident: HashMap<InstrId, InstrId>,
    pub x_steps: HashMap<InstrId, i64>,
    pub x_blocks: HashMap<BlockId, InstrId>,
    pub x_bounds: HashSet<ValueKey>,

    // ---- globals and second-bank variables
    pub rom: HashSet<String>,
    pub second_bank: HashSet<String>,

    // ---- running tracker state
    pub m8: bool,
    pub last_transfer: bool,
    pub nz_from_a: bool,
    pub a_holds: Holds,
    pub x_holds: Option<LOperand>,
    pub y_holds: Option<LOperand>,
    pub ptr_p_val: Option<Value>,
    pub ptr_q_val: Option<Value>,
    pub x_taken: Option<InstrId>,

    pub held_rep: bool,
    pub held_and: bool,

    pub labels: u32,

    /// Comparisons whose only use is their block's branch (populated by FrameLayout).
    pub fused: HashSet<InstrId>,
    /// Instructions the selector does not compute (folded into a load/store operand).
    pub folded: HashSet<InstrId>,

    /// Signed comparisons of 16-bit values in the biased form, as unsigned ones of `x ^ $8000` and
    /// `y ^ $8000`, instead of by subtraction. `mir_codegen` selects a function that has one both
    /// ways and keeps the form with the smaller worst case.
    pub branch_biased: bool,
    /// The C lines, shared by the functions of a module.
    pub sources: Rc<SourceLines>,
}

impl Selection {
    /// A fresh Selection with no state. Caller fills `place`/`incoming` from `layout` + a base,
    /// `rom` and `second_bank` from the module.
    pub fn new(function: Function, ranges: Ranges, layout: FrameLayout) -> Self {
        let fused = layout.fused.clone();
        let folded = layout.folded.clone();
        Self {
            function,
            ranges,
            layout,
            out: AsmWriter::new(),
            abs_frame: FRAME.to_string(),
            interrupt: false,
            place: HashMap::default(),
            incoming: HashMap::default(),
            forward: HashSet::default(),
            masked: HashSet::default(),
            clean: HashSet::default(),
            y_indexes: HashSet::default(),
            x_resident: HashMap::default(),
            x_steps: HashMap::default(),
            x_blocks: HashMap::default(),
            x_bounds: HashSet::default(),
            rom: HashSet::default(),
            second_bank: HashSet::default(),
            m8: false,
            last_transfer: false,
            nz_from_a: false,
            a_holds: Holds::default(),
            x_holds: None,
            y_holds: None,
            ptr_p_val: None,
            ptr_q_val: None,
            x_taken: None,
            held_rep: false,
            held_and: false,
            labels: 0,
            fused,
            folded,
            branch_biased: false,
            sources: Rc::default(),
        }
    }

    /// Build from a Function and its ranges (those of [`crate::backend::mir_prelude::run`]: they
    /// know what the removed hint checks said), computing FrameLayout internally.
    pub fn analyse(function: Function, ranges: Ranges) -> Self {
        let layout = FrameLayout::new(&function, &ranges);
        // Caller is responsible for seeding `place`/`incoming` and `rom`/`second_bank` afterward.
        let mut sel = Selection::new(function, ranges, layout);
        // Seed places from layout at offset 0 (matches the single-function test case where only
        // one function's frame sits at `dampf_frame`).
        let offsets: Vec<(FrameKey, i32)> = sel.layout.offset.iter().map(|(k, v)| (*k, *v)).collect();
        for (k, v) in offsets { sel.place.insert(k, v); }
        let incoming_entries: Vec<(InstrId, i32)> = sel.layout.incoming.iter().map(|(k, v)| (*k, *v)).collect();
        for (k, v) in incoming_entries { sel.incoming.insert(k, v); }
        sel
    }

    // -------------------------------------------- bank + reach

    /// The bank byte of a pointer to a RAM variable.
    pub fn bank_of(&self, variable: &str) -> i32 {
        if self.second_bank.contains(variable) { snes::SECOND_VARIABLE_BANK } else { snes::VARIABLE_BANK }
    }

    /// How a global is reached: ROM data and second-bank variables long, the others through
    /// the data bank.
    pub fn reach(&self, symbol: &str) -> snes::Reach {
        if self.rom.contains(symbol) { snes::rom_data() } else { snes::variable(self.bank_of(symbol)) }
    }

    // -------------------------------------------- addressing

    /// A direct-page or absolute memory operand for a frame offset.
    pub fn at(&self, offset: i32) -> Mem {
        let dp = snes::in_direct_page(offset, 2);
        let base: &str = if dp { FRAME } else { self.abs_frame.as_str() };
        let width = if dp { Width::Dp } else { Width::Abs };
        Mem::new(width, base, offset, Index::None, false)
    }

    /// Word w of a value's place (a value of this function or a callee parameter), owned by it.
    pub fn place_of(&self, v: &Value, w: i32) -> Mem {
        let (key, owner_key) = match v {
            Value::Param(p) => (FrameKey::Param(*p), format!("p{}", p.0)),
            Value::Instr(i) => (FrameKey::Instr(*i), format!("i{}", i.0)),
            Value::SlotAddr(s) => (FrameKey::Slot(*s), format!("s{}", s.0)),
            _ => panic!("place_of on a non-place value: {v:?}"),
        };
        let off = *self.place.get(&key).unwrap_or_else(|| {
            panic!("no place for {v:?}")
        });
        self.at(off + 2 * w).owned(Owner { key: owner_key.into(), incoming: false, word: 2 * w })
    }

    /// Word w of a φ's incoming place, owned by it.
    pub fn incoming_of(&self, p: InstrId, w: i32) -> Mem {
        let off = *self.incoming.get(&p).expect("no incoming for phi");
        self.at(off + 2 * w).owned(Owner { key: format!("i{}", p.0).into(), incoming: true, word: 2 * w })
    }

    /// Word w (0 low, 1 high) of a value, as an operand of lda/adc/cmp/...
    pub fn operand_of(&self, v: &Value, w: i32) -> LOperand {
        if let Value::Instr(i) = v {
            if self.x_resident.contains_key(i) || self.x_steps.contains_key(i) {
                panic!("instr {i:?} lives in X, no place to read");
            }
        }
        match v {
            Value::Const { ty, bits, .. } => {
                let shifted = if w == 0 {
                    *bits & 0xFFFF
                } else {
                    // `k.bits() >> (16 * w)` with Java's arithmetic right shift
                    let shift = (16 * w).min(63);
                    (*bits as i64) >> shift & 0xFFFF
                };
                let _ = ty;
                LOperand::Imm(imm(shifted))
            }
            Value::Undef(_) => LOperand::Imm(imm(0)),
            Value::GlobalAddr(sym) => {
                if w == 0 {
                    LOperand::Imm(Imm::new(format!(".loword({sym})")))
                } else if self.rom.contains(sym) {
                    LOperand::Imm(Imm::new(format!("^{sym}")))
                } else {
                    LOperand::Imm(imm(self.bank_of(sym) as i64))
                }
            }
            Value::SlotAddr(s) => {
                if w == 0 {
                    let off = *self.place.get(&FrameKey::Slot(*s)).expect("no place for slot");
                    let owner = Owner { key: format!("s{}", s.0).into(), incoming: false, word: 0 };
                    let mut imm_op = Imm::new(format!(".loword({}+{})", self.abs_frame, off));
                    imm_op.owner = Some(owner);
                    LOperand::Imm(imm_op)
                } else {
                    LOperand::Imm(imm(snes::FRAME_BANK as i64))
                }
            }
            Value::Param(p) => {
                let ty = self.function.params[p.0].ty;
                if w as usize >= words(ty) { LOperand::Imm(imm(0)) } else { LOperand::Mem(self.place_of(v, w)) }
            }
            Value::Instr(i) => {
                if crate::backend::frame_layout::transparent(&self.function, *i) {
                    let inner = self.function.nodes[i.0].ops[0].clone();
                    let ty = self.function.nodes[i.0].ty;
                    if w as usize >= words(ty) { LOperand::Imm(imm(0)) } else { self.operand_of(&inner, w) }
                } else {
                    let ty = self.function.nodes[i.0].ty;
                    if w as usize >= words(ty) { LOperand::Imm(imm(0)) } else { LOperand::Mem(self.place_of(v, w)) }
                }
            }
        }
    }

    /// A memory operand for byte `k` of the object at a fixed address, or `None` if it is not
    /// fixed. Java: `Selection.fixed`.
    pub fn fixed(&self, address: &Value, k: i32) -> Option<Mem> {
        match address {
            Value::GlobalAddr(sym) => {
                Some(Mem::new(width_for(self.reach(sym)), sym.clone(), k, Index::None, false))
            }
            Value::SlotAddr(s) => {
                let off = *self.place.get(&FrameKey::Slot(*s))?;
                let owner = Owner { key: format!("s{}", s.0).into(), incoming: false, word: k };
                Some(self.at(off + k).owned(owner))
            }
            Value::Const { bits, .. } => Some(number_mem(*bits + k as i64)),
            _ => None,
        }
    }

    /// Whether an address resolves to a compile-time fixed or statically-indexed location
    /// (no pointer dereference); matches Java `MemorySelection.isFixed`.
    pub fn is_fixed(&self, a: &Address) -> bool {
        self.fixed(&a.base, a.offset).is_some()
    }

    /// `FrameLayout.address` wrapped. Convenience that mirrors `MemorySelection.address`.
    pub fn address(&self, v: &Value) -> Address {
        self.layout.address(&self.function, &self.ranges, v)
    }

    // -------------------------------------------- emitters

    /// The result of `i`, word `w`: store A to its place, unless the next instruction is the
    /// only one that reads it and takes it from A (`forward`).
    pub fn result(&mut self, i: InstrId, w: i32) {
        if w == 0 && self.forward.contains(&i) {
            let d = LOperand::Mem(self.dest_of(i, 0));
            self.a_holds.clear();
            self.a_holds.add(d);
            return;
        }
        let d = LOperand::Mem(self.dest_of(i, w));
        self.ins("sta", Some(d));
    }

    pub fn dest_of(&self, i: InstrId, w: i32) -> Mem {
        self.place_of(&Value::Instr(i), w)
    }

    /// Mask i8 results if a reader needs a clean high byte; matches Java `maskResult`.
    pub fn mask_result(&mut self, i: InstrId) {
        let ty = self.function.nodes[i.0].ty;
        if ty == MType::I8 {
            if self.masked.contains(&i) {
                self.ins("and", Some(LOperand::Imm(imm(0xFF))));
            }
        } else {
            self.mask(ty);
        }
    }

    pub fn mask(&mut self, t: MType) {
        if t == MType::I8 {
            self.ins("and", Some(LOperand::Imm(imm(0xFF))));
        } else if t == MType::I1 {
            self.ins("and", Some(LOperand::Imm(imm(1))));
        }
    }

    /// N and Z for a value: CMP #0 if A holds it already (perhaps never stored, see forward),
    /// else a load (which sets them).
    pub fn flags_of(&mut self, operand: &LOperand) {
        if !self.m8 && self.a_holds.contains(operand) {
            self.flush_held();
            if self.nz_from_a {
                return;
            }
            let imm0 = LOperand::Imm(imm(0));
            self.emit_direct("cmp", Some(imm0.clone()));
            self.track("cmp", Some(&imm0));
        } else {
            self.load_always(operand);
        }
    }

    /// A load that always happens, for code that branches on the flags it sets.
    pub fn load_always(&mut self, operand: &LOperand) {
        self.flush_held();
        self.emit_direct("lda", Some(operand.clone()));
        self.track("lda", Some(operand));
    }

    /// Returns a fresh local label `@L<n>`.
    pub fn next_label(&mut self) -> String {
        let n = self.labels;
        self.labels += 1;
        format!("@L{n}")
    }

    /// Place a label here. Clears every register-tracking state (any path may jump in).
    pub fn place(&mut self, label: &str) {
        self.flush_held();
        self.out.label(label);
        self.a_holds.clear();
        self.x_holds = None;
        self.y_holds = None;
        self.ptr_p_val = None;
        self.ptr_q_val = None;
        self.m8 = false;
        self.last_transfer = false;
        self.nz_from_a = false;
    }

    // -------------------------------------------- held REP / AND

    pub fn flush_held(&mut self) {
        if self.held_rep || self.held_and {
            self.last_transfer = false;
        }
        if self.held_rep {
            self.emit_direct("rep", Some(LOperand::Imm(width_imm())));
        }
        if self.held_and {
            self.emit_direct("and", Some(LOperand::Imm(imm(0xFF))));
        }
        self.held_rep = false;
        self.held_and = false;
    }

    // -------------------------------------------- ins — the central emit path

    /// Instruction with an optional operand. Updates held-REP/AND state, aHolds, x/yHolds,
    /// nzFromA, lastTransfer, m8; returns what was actually written to the LIR.
    pub fn ins(&mut self, mnemonic: &str, operand: Option<LOperand>) {
        self.ins_relax(mnemonic, operand, false);
    }

    pub fn ins_relax(&mut self, mnemonic: &str, operand: Option<LOperand>, relax: bool) {
        if self.x_taken.is_some() && changes_x(mnemonic) {
            panic!("{mnemonic} in a loop whose counter lives in X");
        }
        let width = LOperand::Imm(width_imm());
        let imm_ff = LOperand::Imm(imm(0xFF));

        if mnemonic == "rep" && operand.as_ref() == Some(&width) {
            self.flush_held();
            self.held_rep = true;
            self.track(mnemonic, operand.as_ref());
            return;
        }
        if mnemonic == "and" && operand.as_ref() == Some(&imm_ff) && !self.m8 {
            self.held_and = true;
            self.track(mnemonic, operand.as_ref());
            return;
        }
        if mnemonic == "and" && self.held_and && !self.held_rep {
            if let Some(LOperand::Imm(k)) = operand.as_ref() {
                if let Some(v) = k.value() {
                    if v <= 0xFF { self.held_and = false; }
                }
            }
        }
        if mnemonic == "sep" && operand.as_ref() == Some(&width) && (self.held_rep || self.held_and) {
            let both = self.held_rep;
            self.held_rep = false;
            self.held_and = false;
            if !both {
                self.emit_direct(mnemonic, operand.clone());
            }
            self.track(mnemonic, operand.as_ref());
            return;
        }
        if mnemonic == "lda" && !self.m8 {
            if let Some(op) = &operand {
                if self.a_holds.contains(op) {
                    return;
                }
            }
        }
        if mnemonic != "ldy" {
            self.flush_held();
        }
        if mnemonic == "ldy" && same(operand.as_ref(), self.y_holds.as_ref()) {
            return;
        }
        if mnemonic == "ldx" && same(operand.as_ref(), self.x_holds.as_ref()) {
            return;
        }
        self.emit_direct_relax(mnemonic, operand.clone(), relax);
        self.track(mnemonic, operand.as_ref());
    }

    /// Emit without the held-REP/AND path or any tracking. Used by `flush_held`, `flags_of`,
    /// `load_always`, and the normal `ins` after its guards.
    fn emit_direct(&mut self, mnemonic: &str, operand: Option<LOperand>) {
        self.emit_direct_relax(mnemonic, operand, false);
    }

    fn emit_direct_relax(&mut self, mnemonic: &str, operand: Option<LOperand>, relax: bool) {
        let text = operand.as_ref().map(|o| o.text());
        let owner = operand.as_ref().and_then(|o| match o {
            LOperand::Mem(m) => m.owner.clone(),
            LOperand::Imm(i) => i.owner.clone(),
            _ => None,
        });
        self.out.ins_with_owner(mnemonic, text.as_deref(), None, owner, relax);
    }

    /// Update the tracker state after an instruction has been emitted. Mirrors Java's
    /// `Selection.track`.
    fn track(&mut self, mnemonic: &str, operand: Option<&LOperand>) {
        self.last_transfer = matches!(mnemonic, "jmp" | "bra" | "brl" | "jml" | "rtl" | "rts");

        let width = LOperand::Imm(width_imm());
        self.nz_from_a = match mnemonic {
            "lda" | "and" | "ora" | "eor" | "adc" | "sbc" | "txa" | "tya" | "pla" | "tax" | "tay" | "tcd" => !self.m8,
            "asl" | "lsr" | "rol" | "ror" | "inc" | "dec" => !self.m8 && matches!(operand, Some(LOperand::Acc(_))),
            "sta" | "stx" | "sty" | "stz" | "clc" | "sec" | "jmp" | "bra" | "brl" | "pha" | "phx" | "phy"
            | "bcc" | "bcs" | "beq" | "bne" | "bmi" | "bpl" | "bvc" | "bvs" => self.nz_from_a,
            "rep" => self.nz_from_a && operand == Some(&width),
            _ => false,
        };

        let writes_memory = match mnemonic {
            "sta" | "stx" | "sty" | "stz" | "inc" | "dec" | "asl" | "lsr" | "rol" | "ror" => {
                operand.is_some() && !matches!(operand, Some(LOperand::Acc(_)))
            }
            _ => false,
        };
        let op_owned = operand.cloned();
        if writes_memory {
            if let Some(ref op) = op_owned {
                if writes_any_place(op) || Some(op) == self.x_holds.as_ref() {
                    self.x_holds = None;
                }
                if writes_any_place(op) || Some(op) == self.y_holds.as_ref() {
                    self.y_holds = None;
                }
            }
        }
        match mnemonic {
            "ldy" => {
                self.y_holds = op_owned.as_ref().and_then(|o| if trackable(o) { Some(o.clone()) } else { None });
            }
            "ldx" => {
                self.x_holds = op_owned.as_ref().and_then(|o| if trackable(o) { Some(o.clone()) } else { None });
            }
            "inx" | "dex" | "tax" | "tsx" | "plx" => { self.x_holds = None; }
            "iny" | "dey" | "tay" | "ply" => { self.y_holds = None; }
            "jsl" => {
                self.a_holds.clear();
                self.y_holds = None;
                self.x_holds = None;
                self.ptr_p_val = None;
                self.ptr_q_val = None;
            }
            _ => {}
        }
        if writes_memory {
            if let Some(ref op) = op_owned {
                self.forget_place(op);
            }
        }
        match mnemonic {
            "sep" => if op_owned.as_ref() == Some(&LOperand::Imm(width_imm())) {
                self.m8 = true;
                self.a_holds.clear();
            }
            "rep" => if op_owned.as_ref() == Some(&LOperand::Imm(width_imm())) {
                self.m8 = false;
            }
            "lda" => {
                self.a_holds.clear();
                if !self.m8 {
                    if let Some(ref op) = op_owned {
                        if trackable(op) { self.a_holds.add(op.clone()); }
                    }
                }
            }
            "sta" => {
                if let Some(ref op) = op_owned {
                    if writes_any_place(op) {
                        self.a_holds.clear();
                    } else if !self.m8 && trackable(op) {
                        self.a_holds.add(op.clone());
                    }
                }
            }
            "stx" | "sty" | "stz" | "cmp" | "cpx" | "cpy" | "ldx" | "ldy" | "inx" | "dex"
            | "iny" | "dey" | "bcc" | "bcs" | "beq" | "bne" | "bmi" | "bpl" | "bvc" | "bvs"
            | "bra" | "jmp" | "clc" | "sec" => {}
            "asl" | "lsr" | "rol" | "ror" | "inc" | "dec" => {
                if matches!(op_owned, Some(LOperand::Acc(_))) || op_owned.is_none() {
                    self.a_holds.clear();
                }
            }
            _ => self.a_holds.clear(),
        }
    }

    /// A write to a place: A no longer equals it, nor a place that shares a byte with it.
    pub fn forget_place(&mut self, operand: &LOperand) {
        if writes_any_place(operand) {
            self.a_holds.remove_if(|h| !matches!(h, LOperand::Imm(_)));
            return;
        }
        let at = frame_offset(operand);
        let op_clone = operand.clone();
        self.a_holds.remove_if(|h| {
            h == &op_clone || (at >= 0 && frame_offset(h) >= 0 && (frame_offset(h) - at).abs() <= 1)
        });
    }

    /// Copies a pointer value into one of the direct-page `dampf_ptr` slots so a subsequent
    /// `[dp],y` access can reach it. `dp` is either [`ptr_p()`] or [`ptr_q()`]; the high word
    /// goes to `dp + 2` (`dampf_ptr+4+2` when `dp == Q`, written as a `Raw` operand to match
    /// Java's text byte-for-byte). Mirrors `Selection.pointer`.
    pub fn pointer(&mut self, address: Value, dp: &Mem) {
        let lo = self.operand_of(&address, 0);
        self.ins("lda", Some(lo));
        self.ins("sta", Some(LOperand::Mem(dp.clone())));
        let hi = self.operand_of(&address, 1);
        self.ins("lda", Some(hi));
        // Java writes "z:dampf_ptr+4+2" literally when dp == Q; keep the same text.
        let hi_slot = if dp.offset == 4 {
            LOperand::Raw(Raw { text: "z:dampf_ptr+4+2".to_string() })
        } else {
            LOperand::Mem(dp.plus(2))
        };
        self.ins("sta", Some(hi_slot));
    }

    /// A word copy between two frame places — matches Java `Selection.copy` (may emit `LCopy`
    /// in 16-bit mode; in 8-bit mode uses lda/sta).
    ///
    /// Both halves are flagged `from_copy`, so
    /// [`crate::backend::place_colouring::assign_places`] can make the pair a mark once colouring
    /// has placed the two sides at the same address (Java's `LCopy` expands to nothing in
    /// that case; the Rust LIR has no `LCopy`, so the pair stays until the elision pass).
    pub fn copy(&mut self, to: Mem, from: Mem) {
        self.flush_held();
        let f_owner = from.owner.clone();
        let t_owner = to.owner.clone();
        let f_text = LOperand::Mem(from).text();
        let t_text = LOperand::Mem(to).text();
        self.out.ins_full("lda", Some(&f_text), None, f_owner, false, true);
        self.out.ins_full("sta", Some(&t_text), None, t_owner, false, true);
        self.a_holds.clear();
        self.nz_from_a = false;
        self.last_transfer = false;
    }

    // -------------------------------------------- xOp
    /// An instruction on the loop value in X (allowed where X is taken).
    pub fn x_op(&mut self, mnemonic: &str, operand: Option<LOperand>) {
        let taken = self.x_taken.take();
        self.ins(mnemonic, operand);
        self.x_taken = taken;
    }

    /// Finalise and return the function's LIR.
    pub fn into_function(self) -> LFunction {
        self.out.into_function()
    }

    /// A = x - y of 16-bit values, with its N, V, Z and C as SBC sets them. Delegates to
    /// [`crate::backend::branch_selection::difference`] (slice 3h).
    pub fn branch_difference(&mut self, x: &Value, y: &Value) {
        crate::backend::branch_selection::difference(self, x, y);
    }
}

// --------------------------------------------- LIR-level helpers

/// A place whose contents a register can hold: a frame place or an immediate. Not an indexed
/// one (`z:dampf_frame+0,x`, an element of a local array): the same operand names another byte
/// when X or Y changes.
pub fn trackable(op: &LOperand) -> bool {
    match op {
        LOperand::Imm(_) => true,
        LOperand::Mem(m) => m.frame() && m.index == Index::None && !m.indirect,
        _ => false,
    }
}

/// A store through a pointer or an index: it may write any frame place.
pub fn writes_any_place(op: &LOperand) -> bool {
    match op {
        LOperand::Mem(m) => m.indirect || (m.frame() && m.index != Index::None),
        _ => false,
    }
}

fn changes_x(mnemonic: &str) -> bool {
    matches!(mnemonic, "ldx" | "inx" | "dex" | "tax" | "tsx" | "plx" | "jsl")
}

// --------------------------------------------- SelectionCtx impl

use crate::backend::arith_selection::SelectionCtx;

impl SelectionCtx for Selection {
    fn function(&self) -> &Function { &self.function }
    fn m8(&self) -> bool { self.m8 }
    fn interrupt(&self) -> bool { self.interrupt }
    fn is_forward(&self, i: InstrId) -> bool { self.forward.contains(&i) }
    fn is_folded(&self, i: InstrId) -> bool { self.folded.contains(&i) }
    fn is_fused(&self, i: InstrId) -> bool { self.fused.contains(&i) }
    fn is_masked(&self, i: InstrId) -> bool { self.masked.contains(&i) }
    fn is_clean_instr(&self, i: InstrId) -> bool { self.clean.contains(&ValueKey::Instr(i)) }
    fn is_clean_value(&self, v: &Value) -> bool {
        match ValueKey::of(v) {
            Some(k) => self.clean.contains(&k),
            None => true, // constants, undefs, addresses are clean by convention
        }
    }
    fn has_place(&self, i: InstrId) -> bool { self.place.contains_key(&FrameKey::Instr(i)) }
    fn is_x_step(&self, i: InstrId) -> bool { self.x_steps.contains_key(&i) }
    fn is_x_resident(&self, i: InstrId) -> bool { self.x_resident.contains_key(&i) }
    fn a_holds(&self, op: &LOperand) -> bool { self.a_holds.contains(op) }
    fn range_unsigned(&self, v: &Value, block: Option<BlockId>) -> Option<(u64, u64)> {
        let r: Option<Range> = match block {
            Some(b) => self.ranges.at_unsigned(&self.function, v, b),
            None => self.ranges.of_unsigned(&self.function, v),
        };
        r.map(|r| (r.lo as u64, r.hi as u64))
    }
    fn operand(&self, v: &Value, word: usize) -> LOperand {
        self.operand_of(v, word as i32)
    }
    fn dest(&self, i: InstrId, word: usize) -> LOperand {
        LOperand::Mem(self.dest_of(i, word as i32))
    }
    fn ins(&mut self, mnemonic: &str, operand: Option<LOperand>) {
        Selection::ins(self, mnemonic, operand);
    }
    fn result(&mut self, i: InstrId, word: usize) {
        Selection::result(self, i, word as i32);
    }
    fn mask_result(&mut self, i: InstrId) { Selection::mask_result(self, i); }
    fn flags_of(&mut self, op: &LOperand) { Selection::flags_of(self, op); }
    fn load_always(&mut self, op: &LOperand) { Selection::load_always(self, op); }
    fn label(&mut self) -> String { self.next_label() }
    fn place(&mut self, label: &str) { Selection::place(self, label); }
    fn branch_difference(&mut self, x: &Value, y: &Value) { Selection::branch_difference(self, x, y); }
    fn mark_copy(&mut self, to: &Owner, from: &Owner, bytes: i32) {
        self.out.mark(vec![MarkCopy { to: to.clone(), from: from.clone(), bytes }]);
    }
    fn loop_bound(&mut self, loop_label: &str, bound: u32) { self.out.loop_bound(loop_label, bound); }
}

// --------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::arith_selection as arith;
    use dampfr_frontend::source::SourcePos;
    use dampfr_mir::mir::{BlockId, Instr, Op};

    fn pos() -> SourcePos { SourcePos::new(std::rc::Rc::new("t.c".to_string()), 1, 1) }

    fn fresh_fn(name: &str) -> Function {
        let mut f = Function::new(name.to_string(), MType::Void, Some(pos()));
        f.new_block(Some("entry"));
        f
    }

    fn mk(function: Function) -> Selection {
        let ranges = Ranges::analyze(&function);
        let layout = FrameLayout::new(&function, &ranges);
        let mut s = Selection::new(function, ranges, layout);
        for (k, v) in s.layout.offset.clone() { s.place.insert(k, v); }
        s
    }

    #[test]
    fn imm_operand_for_const_low_word() {
        let f = fresh_fn("t");
        let s = mk(f);
        let v = Value::constant(MType::I32, 0x1234_5678);
        assert_eq!(s.operand_of(&v, 0), LOperand::Imm(imm(0x5678)));
        assert_eq!(s.operand_of(&v, 1), LOperand::Imm(imm(0x1234)));
    }

    #[test]
    fn global_addr_operand_shape() {
        let f = fresh_fn("t");
        let s = mk(f);
        let v = Value::GlobalAddr("_g".to_string());
        let lo = s.operand_of(&v, 0);
        assert_eq!(lo, LOperand::Imm(Imm::new(".loword(_g)")));
        let hi = s.operand_of(&v, 1);
        assert_eq!(hi, LOperand::Imm(imm(snes::VARIABLE_BANK as i64)));
    }

    #[test]
    fn global_addr_rom_hi_is_bank_byte_expr() {
        let f = fresh_fn("t");
        let mut s = mk(f);
        s.rom.insert("_rodata".to_string());
        let v = Value::GlobalAddr("_rodata".to_string());
        let hi = s.operand_of(&v, 1);
        assert_eq!(hi, LOperand::Imm(Imm::new("^_rodata")));
    }

    #[test]
    fn ins_lda_dedup_when_a_holds() {
        let f = fresh_fn("t");
        let mut s = mk(f);
        let p = Mem::new(Width::Dp, FRAME, 0, Index::None, false);
        s.ins("lda", Some(LOperand::Mem(p.clone())));
        let before = s.out.unit.items.len();
        s.ins("lda", Some(LOperand::Mem(p.clone())));
        assert_eq!(s.out.unit.items.len(), before, "repeat lda should be skipped");
    }

    #[test]
    fn ins_sep_cancels_held_rep_and_and() {
        let f = fresh_fn("t");
        let mut s = mk(f);
        s.ins("rep", Some(LOperand::Imm(width_imm())));
        s.ins("and", Some(LOperand::Imm(imm(0xFF))));
        s.ins("sep", Some(LOperand::Imm(width_imm())));
        // nothing emitted; held_rep and held_and both consumed (they were both held)
        assert_eq!(s.out.unit.items.len(), 0);
        assert!(!s.held_rep && !s.held_and);
    }

    #[test]
    fn ins_sep_emits_when_only_held_and() {
        let f = fresh_fn("t");
        let mut s = mk(f);
        s.ins("and", Some(LOperand::Imm(imm(0xFF))));
        assert!(s.held_and && !s.held_rep);
        s.ins("sep", Some(LOperand::Imm(width_imm())));
        // only `sep` ends up in the LIR; the held AND falls off because SEP wipes A anyway.
        let mnems: Vec<&str> = s.out.unit.items.iter().filter_map(|i| match i {
            crate::lir::LItem::Instr(ii) => Some(ii.mnemonic.as_str()),
            _ => None,
        }).collect();
        assert_eq!(mnems, vec!["sep"]);
        assert!(s.m8);
    }

    #[test]
    fn track_sta_sets_a_holds_for_trackable_place() {
        let f = fresh_fn("t");
        let mut s = mk(f);
        let p = Mem::new(Width::Dp, FRAME, 0, Index::None, false);
        s.ins("lda", Some(LOperand::Imm(imm(5))));
        s.ins("sta", Some(LOperand::Mem(p.clone())));
        assert!(s.a_holds.contains(&LOperand::Mem(p)));
    }

    #[test]
    fn forget_place_drops_neighbouring_byte() {
        let f = fresh_fn("t");
        let mut s = mk(f);
        let p0 = Mem::new(Width::Dp, FRAME, 0, Index::None, false);
        let p1 = Mem::new(Width::Dp, FRAME, 1, Index::None, false);
        s.a_holds.add(LOperand::Mem(p0.clone()));
        s.forget_place(&LOperand::Mem(p1.clone()));
        assert!(!s.a_holds.contains(&LOperand::Mem(p0)));
    }

    #[test]
    fn forget_place_through_pointer_drops_non_immediates() {
        let f = fresh_fn("t");
        let mut s = mk(f);
        let p0 = Mem::new(Width::Dp, FRAME, 0, Index::None, false);
        s.a_holds.add(LOperand::Imm(imm(1)));
        s.a_holds.add(LOperand::Mem(p0.clone()));
        // Indirect pointer store wipes places but keeps immediates.
        let via = Mem::new(Width::None, "dampf_ptr", 0, Index::Y, true);
        s.forget_place(&LOperand::Mem(via));
        assert!(s.a_holds.contains(&LOperand::Imm(imm(1))));
        assert!(!s.a_holds.contains(&LOperand::Mem(p0)));
    }

    #[test]
    fn same_requires_matching_owner() {
        let m1 = LOperand::Mem(Mem::new(Width::Dp, FRAME, 0, Index::None, false));
        let m2 = LOperand::Mem(Mem::new(Width::Dp, FRAME, 0, Index::None, false).owned(
            Owner { key: "x".into(), incoming: false, word: 0 }
        ));
        // Equality ignores owner — but `same` requires owners match.
        assert_eq!(m1, m2);
        assert!(!same(Some(&m1), Some(&m2)));
    }

    #[test]
    fn writes_any_place_detects_indirect_and_indexed_frame() {
        let via = LOperand::Mem(Mem::new(Width::None, "dampf_ptr", 0, Index::Y, true));
        let idx = LOperand::Mem(Mem::new(Width::Dp, FRAME, 0, Index::X, false));
        let direct = LOperand::Mem(Mem::new(Width::Dp, FRAME, 0, Index::None, false));
        assert!(writes_any_place(&via));
        assert!(writes_any_place(&idx));
        assert!(!writes_any_place(&direct));
    }

    #[test]
    fn next_label_increments() {
        let f = fresh_fn("t");
        let mut s = mk(f);
        assert_eq!(s.next_label(), "@L0");
        assert_eq!(s.next_label(), "@L1");
    }

    #[test]
    fn place_wipes_all_tracking_state() {
        let f = fresh_fn("t");
        let mut s = mk(f);
        s.a_holds.add(LOperand::Imm(imm(1)));
        s.x_holds = Some(LOperand::Imm(imm(2)));
        s.y_holds = Some(LOperand::Imm(imm(3)));
        s.ptr_p_val = Some(Value::Undef(MType::Ptr));
        s.m8 = true;
        s.last_transfer = true;
        s.nz_from_a = true;
        s.place("@L0");
        assert!(s.a_holds.ops.is_empty());
        assert!(s.x_holds.is_none());
        assert!(s.y_holds.is_none());
        assert!(s.ptr_p_val.is_none());
        assert!(!s.m8);
        assert!(!s.last_transfer);
        assert!(!s.nz_from_a);
    }

    #[test]
    fn mask_result_i1_emits_and_1() {
        let mut f = fresh_fn("t");
        let iid = f.add(BlockId(0), Instr {
            op: Op::Cast(dampfr_mir::mir::CastKind::Zext), ty: MType::I1,
            ops: vec![Value::constant(MType::I8, 0)],
            pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        s.mask_result(iid);
        let mnems: Vec<&str> = s.out.unit.items.iter().filter_map(|i| match i {
            crate::lir::LItem::Instr(ii) => Some(ii.mnemonic.as_str()),
            _ => None,
        }).collect();
        assert_eq!(mnems, vec!["and"]);
    }

    #[test]
    fn result_forward_leaves_a_holding_dest() {
        // instr: %0 = const i16 42; marked forward.
        let mut f = fresh_fn("t");
        let iid = f.add(BlockId(0), Instr {
            op: Op::Bin(dampfr_mir::mir::BinOp::Add), ty: MType::I16,
            ops: vec![Value::constant(MType::I16, 1), Value::constant(MType::I16, 1)],
            pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        s.forward.insert(iid);
        s.result(iid, 0);
        // Nothing emitted (no sta), A holds the dest.
        let mnems: Vec<&str> = s.out.unit.items.iter().filter_map(|i| match i {
            crate::lir::LItem::Instr(ii) => Some(ii.mnemonic.as_str()),
            _ => None,
        }).collect();
        assert_eq!(mnems, Vec::<&str>::new());
        assert!(!s.a_holds.ops.is_empty());
    }

    #[test]
    fn selectionctx_arith_add_const() {
        // sanity that Selection implements SelectionCtx and ArithSelection sees it
        let mut f = fresh_fn("t");
        let x = Value::constant(MType::I16, 3);
        let y = Value::constant(MType::I16, 5);
        let iid = f.add(BlockId(0), Instr {
            op: Op::Bin(dampfr_mir::mir::BinOp::Add), ty: MType::I16,
            ops: vec![x, y], pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        arith::bin(&mut s, iid);
        let mnems: Vec<&str> = s.out.unit.items.iter().filter_map(|i| match i {
            crate::lir::LItem::Instr(ii) => Some(ii.mnemonic.as_str()),
            _ => None,
        }).collect();
        // clc / lda #$0003 / adc #$0005 / sta <dest>
        assert_eq!(mnems, vec!["clc", "lda", "adc", "sta"]);
    }

    #[test]
    fn selection_fixed_rom_is_long() {
        let f = fresh_fn("t");
        let mut s = mk(f);
        s.rom.insert("_rodata".to_string());
        let m = s.fixed(&Value::GlobalAddr("_rodata".to_string()), 0).unwrap();
        assert_eq!(m.width, Width::Long);
    }

    #[test]
    fn selection_fixed_data_bank_is_none() {
        let f = fresh_fn("t");
        let s = mk(f);
        let m = s.fixed(&Value::GlobalAddr("_g".to_string()), 0).unwrap();
        assert_eq!(m.width, Width::None);
    }

    #[test]
    fn a_number_is_addressed_long() {
        // through the data bank ($7E) a hardware register's address reaches work RAM
        let s = mk(fresh_fn("t"));
        let register = Value::constant(MType::Ptr, 0x2100);
        assert_eq!(s.fixed(&register, 0).unwrap().text(), "f:$002100");
        assert_eq!(s.fixed(&register, 0x15).unwrap().text(), "f:$002115");
        assert_eq!(number_mem(0x80_4216).text(), "f:$804216");
    }

    #[test]
    fn loop_of_a_shift_by_a_variable_has_a_bound() {
        // without it the function has no worst case, and Widths nothing to compare
        let mut f = fresh_fn("t");
        let (p, q) = (f.add_param("p".into(), MType::I16), f.add_param("q".into(), MType::I16));
        let shift = f.add(BlockId(0), Instr {
            op: Op::Bin(dampfr_mir::mir::BinOp::Shl), ty: MType::I16, ops: vec![Value::Param(p), Value::Param(q)], pos: pos(), block: Some(BlockId(0)),
        });
        let mut s = mk(f);
        crate::backend::arith_selection::shift(&mut s, shift);
        assert_eq!(s.out.loop_bounds.values().copied().collect::<Vec<_>>(), [16]);
    }
}
