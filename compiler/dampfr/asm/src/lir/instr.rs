//! One 65816 instruction: [`LInstr`], Rust port of `dampf.lir.LInstr`.

use std::sync::Arc;

use crate::lir::{LOperand, Name, Owner};
use crate::target::{cycles65816, master_cycles};

/// A text that the copies of an instruction share.
pub type Text = Arc<str>;

/// A 65816 instruction line. `m16` and `x16` carry the processor state that holds at the
/// instruction (set by the parser or the code generator); `master()` computes the cycles from
/// the opcode, matching `dampf.lir.LInstr.master`.
///
/// It never changes: the `with_` methods make another one. So what its text means (opcode, typed
/// operand) is found out once, when it is made, and a copy of an instruction, of a block or of a
/// whole function shares it.
#[derive(Clone)]
pub struct LInstr(Arc<Fields>);

#[derive(Debug, Clone)]
pub struct Fields {
    pub mnemonic: Name,
    pub operand: Option<Text>,
    pub comment: Option<Text>,
    pub m16: bool,
    pub x16: bool,
    /// Marks a jump or branch whose form `dampfr_codegen::lir::passes::branch_relax` may choose (the code
    /// generator writes the long form).
    pub relaxable: bool,
    /// The frame-place owner of this instruction's operand, if the selector attached one
    /// (`Mem::owner` or `Imm::owner`). Preserved through the LIR passes so
    /// `dampfr_codegen::backend::place_colouring::analyse` can tell the operand's Place identity
    /// apart from text-identical operands of other MIR values. Not part of structural equality
    /// (two instructions with identical text name the same memory cell at run time).
    pub owner: Option<Owner>,
    /// Marks the `lda` or `sta` half of the pair
    /// `dampfr_codegen::backend::selection::Selection::copy` emits for a φ copy. The Rust LIR has no
    /// `LCopy` node (Java models these as a single expand-later item); this flag is the port's
    /// bridge, so `dampfr_codegen::backend::place_colouring::assign_places` can make the pair a mark when
    /// colouring placed the two sides at the same address. Cleared after `assign_places`
    /// runs; no LIR pass needs to preserve it.
    pub from_copy: bool,
    op: Option<LOperand>,
    mode: &'static str,
    opcode: Option<u8>,
    conditional_branch: bool,
}

impl std::ops::Deref for LInstr {
    type Target = Fields;
    #[inline]
    fn deref(&self) -> &Fields {
        &self.0
    }
}

impl std::fmt::Debug for LInstr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl PartialEq for LInstr {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
            || self.mnemonic == other.mnemonic
                && self.operand == other.operand
                && self.comment == other.comment
                && self.m16 == other.m16
                && self.x16 == other.x16
                && self.relaxable == other.relaxable
    }
}
impl Eq for LInstr {}

impl LInstr {
    /// A minimal constructor: no relaxable marker, index regs 16 bit.
    pub fn new(mnemonic: impl Into<Name>, operand: Option<Text>, comment: Option<Text>, m16: bool) -> Self {
        Self::new_full(mnemonic, operand, comment, m16, true, false)
    }

    /// Full constructor matching `dampf.lir.LInstr`'s widest form.
    pub fn new_full(
        mnemonic: impl Into<Name>,
        operand: Option<Text>,
        comment: Option<Text>,
        m16: bool,
        x16: bool,
        relaxable: bool,
    ) -> Self {
        let mnemonic = mnemonic.into();
        let op = operand.as_deref().map(|o| LOperand::parse(&mnemonic, o));
        let mode = cycles65816::mode(&mnemonic, operand.as_deref());
        let opcode = cycles65816::opcode(&mnemonic, mode);
        Self(Arc::new(Fields {
            mnemonic, operand, comment, m16, x16, relaxable, owner: None, from_copy: false, op, mode, opcode,
            conditional_branch: opcode.is_some_and(cycles65816::is_conditional_branch),
        }))
    }

    /// This instruction with `change` made to its fields, none of which may be the mnemonic or the operand.
    fn with(mut self, change: impl FnOnce(&mut Fields)) -> Self {
        change(Arc::make_mut(&mut self.0));
        self
    }

    /// Attach a frame-place owner to this instruction's operand (returns a new LInstr).
    pub fn with_owner(self, owner: Option<Owner>) -> Self {
        if self.owner.is_none() && owner.is_none() {
            return self;
        }
        self.with(|i| {
            i.owner = owner;
            match &mut i.op {
                Some(LOperand::Mem(m)) => m.owner = owner,
                Some(LOperand::Imm(k)) => k.owner = owner,
                _ => {}
            }
        })
    }

    /// The same instruction marked as half of a φ copy, or not.
    pub fn with_from_copy(self, from_copy: bool) -> Self {
        self.with(|i| i.from_copy = from_copy)
    }

    /// Opcode of this instruction, or `None` if the cycle table does not know it (name or mode
    /// mismatch — matches Java's `LInstr.known() == false`).
    #[inline]
    pub fn opcode(&self) -> Option<u8> {
        self.opcode
    }

    /// Addressing mode as the cycle table names it (`"abs"`, `"dp"`, `"#imm"`, `"[dp],y"`, `""`).
    pub fn mode(&self) -> &'static str {
        self.mode
    }

    /// Whether the cycle table knows this instruction.
    pub fn known(&self) -> bool {
        self.opcode().is_some()
    }

    /// CPU cycles; for a conditional branch the cycles when it is not taken. 0 if unknown.
    pub fn cycles(&self) -> u32 {
        self.opcode().map_or(0, |op| cycles65816::cycles(op, self.m16, self.x16, false))
    }

    /// Byte length of the encoded instruction; 0 if unknown.
    pub fn length(&self) -> u32 {
        match self.opcode() {
            Some(op) => cycles65816::length(op, self.m16, self.x16),
            None => 0,
        }
    }

    /// Typed operand, with its [`owner`](Fields::owner) (Java: `LInstr.op()`).
    #[inline]
    pub fn op(&self) -> Option<&LOperand> {
        self.op.as_ref()
    }

    /// Whether this is a conditional branch (bpl, bne, …).
    #[inline]
    pub fn is_conditional_branch(&self) -> bool {
        self.conditional_branch
    }

    /// Unconditional jump instruction (bra, brl, jmp, jml).
    pub fn is_jump(&self) -> bool {
        matches!(self.mnemonic.as_str(), "bra" | "brl" | "jmp" | "jml")
    }

    /// Return instruction (rtl, rts, rti).
    pub fn is_return(&self) -> bool {
        matches!(self.mnemonic.as_str(), "rtl" | "rts" | "rti")
    }

    /// A short-reach branch (any conditional branch or BRA).
    pub fn is_short_branch(&self) -> bool {
        self.is_conditional_branch() || self.mnemonic == "bra"
    }

    /// Whether control can fall through to the next instruction.
    pub fn falls_through(&self) -> bool {
        !self.is_jump() && !self.is_return()
    }

    /// Whether this instruction ends a basic block.
    pub fn ends_block(&self) -> bool {
        self.is_conditional_branch() || self.is_jump() || self.is_return()
    }

    /// Label a branch or jump goes to, or `None` (a return, an indirect jump, anything else).
    pub fn target(&self) -> Option<&str> {
        let op = self.operand.as_deref()?;
        if !(self.is_conditional_branch() || self.is_jump()) {
            return None;
        }
        if op.starts_with('(') || op.starts_with('[') {
            return None;
        }
        Some(op)
    }

    /// The same instruction with another operand text. A text has no owner, and the old operand's
    /// must not stay: it would call the new place what the old one was (a zero-extended byte).
    pub fn with_operand(&self, new_operand: impl Into<Text>) -> Self {
        Self::new_full(self.mnemonic, Some(new_operand.into()), self.comment.clone(), self.m16, self.x16, self.relaxable)
            .with_from_copy(self.from_copy)
    }

    /// The same instruction with another typed operand, whose owner it takes.
    pub fn with_op(&self, new_operand: &LOperand) -> Self {
        let owner = match new_operand {
            LOperand::Mem(m) => m.owner,
            LOperand::Imm(i) => i.owner,
            _ => None,
        };
        self.with_operand(new_operand.text()).with_owner(owner)
    }

    /// The same instruction run with the accumulator in 16 bits (`m16`) or 8; its operand, with
    /// its owner, as it was.
    pub fn with_m16(&self, m16: bool) -> Self {
        if self.m16 == m16 { self.clone() } else { self.clone().with(|i| i.m16 = m16) }
    }

    /// The same instruction with another mnemonic.
    pub fn with_mnemonic(&self, new_mnemonic: impl Into<Name>) -> Self {
        Self::new_full(new_mnemonic, self.operand.clone(), self.comment.clone(), self.m16, self.x16, self.relaxable)
            .with_owner(self.owner)
            .with_from_copy(self.from_copy)
    }

    /// `JMP (.loword(table+k),X)`: a jump through a table of the function, the dispatch of a
    /// `switch` (its targets: [`LFunction::table_targets`]).
    pub fn is_table_jump(&self) -> bool {
        self.mnemonic == "jmp"
            && self.operand.as_deref().is_some_and(|o| o.starts_with('(') && o.ends_with(",x)"))
    }

    /// The label of the table a [`is_table_jump`](Self::is_table_jump) table jump reads, or `None`.
    pub fn table_label(&self) -> Option<String> {
        if !self.is_table_jump() {
            return None;
        }
        let o = self.operand.as_deref()?;
        let mut e = o[1..o.len() - 3].trim();
        if e.starts_with(".loword(") && e.ends_with(')') {
            e = &e[".loword(".len()..e.len() - 1];
        }
        let mut end = 0;
        for (i, ch) in e.char_indices() {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '@' {
                end = i + ch.len_utf8();
            } else {
                break;
            }
        }
        Some(e[..end].to_string())
    }

    /// Whether this is a call (`jsl` or `jsr`).
    pub fn is_call(&self) -> bool {
        self.mnemonic == "jsl" || self.mnemonic == "jsr"
    }

    /// Master cycles (for a conditional branch: when it is not taken). Zero range if unknown.
    pub fn master(&self, code: &master_cycles::Code) -> master_cycles::Range {
        self.master_internal(code, false)
    }

    /// Master cycles of a conditional branch that is taken (same as [`master`](Self::master) for
    /// any other instruction).
    pub fn master_taken(&self, code: &master_cycles::Code) -> master_cycles::Range {
        self.master_internal(code, self.is_conditional_branch())
    }

    fn master_internal(&self, code: &master_cycles::Code, taken: bool) -> master_cycles::Range {
        match self.opcode() {
            Some(op) => master_cycles::of(op, self.mode, self.operand.as_deref(), self.m16, self.x16, taken, code),
            None => master_cycles::Range::of(0),
        }
    }
}
