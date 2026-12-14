//! MIR data types. Direct port of `dampf.mir.{MType,Value,Instr,Block,MFunction,MModule}`.
//!
//! An instruction is both a `Value` (something other instructions use as an operand) and an
//! owned node in a block. Nodes live in an arena (`Function::nodes`); operands and jump targets
//! are indices. This is the Rust way to express Java's object-identity SSA graph without using
//! `Rc<RefCell<..>>` everywhere.

use crate::range::Range;
use dampfr_frontend::source::SourcePos;
use dampfr_frontend::collections::HashMap;

// ---------------------------------------------------------------------- types

/// A MIR value type. Integers carry no signedness: the operations do (sdiv/udiv, slt/ult, ...).
/// `I1` is a truth value; `Ptr` is dampf's 4-byte pointer, 32 bits in the interpreter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MType {
    Void,
    I1,
    I8,
    I16,
    I32,
    Ptr,
}

impl MType {
    pub fn size(self) -> i32 {
        match self {
            MType::Void => 0,
            MType::I1 | MType::I8 => 1,
            MType::I16 => 2,
            MType::I32 | MType::Ptr => 4,
        }
    }
    pub fn bits(self) -> u32 {
        match self {
            MType::Void => 0,
            MType::I1 => 1,
            MType::I8 => 8,
            MType::I16 => 16,
            MType::I32 | MType::Ptr => 32,
        }
    }
    /// Unsigned low-`bits` mask applied to `v`.
    pub fn wrap(self, v: i64) -> i64 {
        let b = self.bits();
        if b == 0 { 0 }
        else if b >= 64 { v }
        else { (v as u64 & ((1u64 << b) - 1)) as i64 }
    }
    /// Sign-extend the low `bits` of `v` to a signed i64.
    pub fn signed(self, v: i64) -> i64 {
        let u = self.wrap(v) as u64;
        let b = self.bits();
        if b == 0 { return 0; }
        if (u >> (b - 1)) != 0 {
            (u as i64) - (1i64 << b)
        } else {
            u as i64
        }
    }
}

impl std::fmt::Display for MType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            MType::Void => "void", MType::I1 => "i1", MType::I8 => "i8",
            MType::I16 => "i16", MType::I32 => "i32", MType::Ptr => "ptr",
        };
        f.write_str(s)
    }
}

// ---------------------------------------------------------------------- operators

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add, Sub, Mul,
    Udiv, Sdiv, Urem, Srem,
    And, Or, Xor,
    Shl, Lshr, Ashr,
    Abds, // absolute difference of signed values
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pred { Eq, Ne, Ult, Ule, Ugt, Uge, Slt, Sle, Sgt, Sge }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastKind { Zext, Sext, Trunc, PtrToInt, IntToPtr }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BranchHint { None, True, False }

// ---------------------------------------------------------------------- values

/// A reference to a value (an instruction, a param, a constant, an address, or undef).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Value {
    /// A constant. `bits` is wrapped to `ty`: an i8 -1 is held as 0xFF (Java's `Value.Const`
    /// wraps in its constructor). Made only by [`Value::constant`]; read the number it stands
    /// for with `ty.signed(*bits)` where its sign matters.
    Const { ty: MType, bits: i64, wrapped: Wrapped },
    Param(ParamId),
    GlobalAddr(String),
    SlotAddr(SlotId),
    Undef(MType),
    Instr(InstrId),
}

/// The proof that a constant's bits are wrapped to its type. Its field is private, so a
/// `Value::Const { .. }` literal compiles only in this module and every other place has to go
/// through [`Value::constant`]. Patterns name it with `..`.
///
/// ```
/// use dampfr_mir::mir::{MType, Value};
/// let Value::Const { bits, .. } = Value::constant(MType::I8, -1) else { unreachable!() };
/// assert_eq!(bits, 0xFF);
/// ```
/// ```compile_fail,E0063
/// use dampfr_mir::mir::{MType, Value};
/// let v = Value::Const { ty: MType::I8, bits: -1 };
/// ```
/// ```compile_fail,E0423
/// use dampfr_mir::mir::{MType, Value, Wrapped};
/// let v = Value::Const { ty: MType::I8, bits: -1, wrapped: Wrapped(()) };
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Wrapped(());

impl Value {
    /// The constant `v` of type `ty`, wrapped to the type's bits.
    pub fn constant(ty: MType, v: i64) -> Value {
        Value::Const { ty, bits: ty.wrap(v), wrapped: Wrapped(()) }
    }

    pub fn ty<'a>(&self, f: &'a Function) -> MType {
        match self {
            Value::Const { ty, .. } => *ty,
            Value::Param(p) => f.params[p.0].ty,
            Value::GlobalAddr(_) | Value::SlotAddr(_) => MType::Ptr,
            Value::Undef(t) => *t,
            Value::Instr(i) => f.nodes[i.0].ty,
        }
    }

    /// Structural equality of two values. Two `Instr` values are equal iff they point at the
    /// same `InstrId` — matches Java's object-identity comparison between `Value.Instr` nodes.
    pub fn same(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Const { ty: t1, bits: b1, .. }, Value::Const { ty: t2, bits: b2, .. }) => t1 == t2 && b1 == b2,
            (Value::Param(x), Value::Param(y)) => x == y,
            (Value::GlobalAddr(x), Value::GlobalAddr(y)) => x == y,
            (Value::SlotAddr(x), Value::SlotAddr(y)) => x == y,
            (Value::Undef(t1), Value::Undef(t2)) => t1 == t2,
            (Value::Instr(x), Value::Instr(y)) => x == y,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InstrId(pub usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockId(pub usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ParamId(pub usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SlotId(pub usize);

// ---------------------------------------------------------------------- params and slots

#[derive(Clone, Debug)]
pub struct Param {
    pub name: String,
    pub ty: MType,
}

#[derive(Clone, Debug)]
pub struct Slot {
    pub name: String,
    pub size: i32,
}

// ---------------------------------------------------------------------- instructions

/// What an instruction does.
#[derive(Clone, Debug)]
pub enum Op {
    Bin(BinOp),
    Cmp(Pred),
    Cast(CastKind),
    PtrAdd,
    Load { is_volatile: bool },
    Store { is_volatile: bool },
    Copy { size: i32 },
    Call { callee: String },
    Phi { from: Vec<BlockId> },
    Jump { target: BlockId },
    Branch { if_true: BlockId, if_false: BlockId, hint: BranchHint },
    Ret,
    Switch { cases: Vec<i64>, targets: Vec<BlockId>, otherwise: BlockId },
    Unreachable,
}

impl Op {
    pub fn is_terminator(&self) -> bool {
        matches!(self, Op::Jump { .. } | Op::Branch { .. } | Op::Ret | Op::Switch { .. } | Op::Unreachable)
    }
}

/// One MIR instruction. Operands live in `ops`; the result type is `ty` (Void for
/// instructions that produce nothing).
#[derive(Clone, Debug)]
pub struct Instr {
    pub op: Op,
    pub ty: MType,
    pub ops: Vec<Value>,
    pub pos: SourcePos,
    pub block: Option<BlockId>,
}

// ---------------------------------------------------------------------- blocks

#[derive(Clone, Debug, Default)]
pub struct Block {
    pub name: String,
    /// Instruction nodes in order. Phi instructions come first, then the body, then one terminator.
    pub instrs: Vec<InstrId>,
    pub preds: Vec<BlockId>,
}

// ---------------------------------------------------------------------- functions

#[derive(Clone, Debug)]
pub struct Function {
    pub name: String,
    pub result: MType,
    pub pos: Option<SourcePos>,
    pub params: Vec<Param>,
    pub slots: Vec<Slot>,
    pub blocks: Vec<Block>,
    pub nodes: Vec<Instr>,
    /// Caller-derived range per parameter: every call's argument lies in this range (Java's
    /// `Value.Param#known`, written by ParamRanges + PointerParams + IndexParams). Not
    /// serialised: Java's Printer also leaves it off the MIR text.
    pub param_known: HashMap<ParamId, Range>,
    /// Pass-derived range per phi: an induction variable's range in its loop head, or a
    /// pointer-offset phi's range inside its object (Java's `Instr.Phi#known`, written by
    /// Induction + PointerOffsets, carried across Inline, cleared by Collapse). Not
    /// serialised.
    pub phi_known: HashMap<InstrId, Range>,
    /// A stand-in for a function written in assembly (DAMPF_ASM): its parameters, a slot for its
    /// locals and a return. No pass looks into it and no code is made of it. Not serialised, as
    /// [`Function::check_of`] (Java's `MFunction.isAsm` and `checkOf`).
    pub is_asm: bool,
    /// For the C body of a function written in assembly, the function's label: the copy dampf
    /// checks the assembly against, which nothing calls and the ROM does not have.
    pub check_of: Option<String>,
    block_counter: usize,
}

impl Function {
    pub fn new(name: String, result: MType, pos: Option<SourcePos>) -> Self {
        Self {
            name, result, pos,
            params: Vec::new(), slots: Vec::new(), blocks: Vec::new(), nodes: Vec::new(),
            param_known: HashMap::default(),
            phi_known: HashMap::default(),
            is_asm: false,
            check_of: None,
            block_counter: 0,
        }
    }

    pub fn entry(&self) -> BlockId { BlockId(0) }

    pub fn new_block(&mut self, hint: Option<&str>) -> BlockId {
        let n = self.block_counter;
        self.block_counter += 1;
        let name = match hint { Some(h) => format!("b{n}_{h}"), None => format!("b{n}") };
        self.blocks.push(Block { name, ..Default::default() });
        BlockId(self.blocks.len() - 1)
    }

    pub fn add_param(&mut self, name: String, ty: MType) -> ParamId {
        self.params.push(Param { name, ty });
        ParamId(self.params.len() - 1)
    }

    pub fn add_slot(&mut self, name: String, size: i32) -> SlotId {
        self.slots.push(Slot { name, size });
        SlotId(self.slots.len() - 1)
    }

    /// Appends `instr` to `block`. A Phi goes before any non-Phi; a terminator must be last.
    /// Returns the new instruction's id. Updates predecessor edges for terminators.
    pub fn add(&mut self, block: BlockId, mut instr: Instr) -> InstrId {
        if self.is_terminated(block) && !matches!(instr.op, Op::Phi { .. }) {
            panic!("block already terminated: {:?}", block);
        }
        instr.block = Some(block);
        let id = InstrId(self.nodes.len());
        self.nodes.push(instr);
        let is_phi = matches!(self.nodes[id.0].op, Op::Phi { .. });
        let b = &mut self.blocks[block.0];
        if is_phi {
            let mut k = 0;
            while k < b.instrs.len() {
                if !matches!(self.nodes[b.instrs[k].0].op, Op::Phi { .. }) { break; }
                k += 1;
            }
            b.instrs.insert(k, id);
        } else {
            b.instrs.push(id);
        }
        // Register predecessor edges for terminators.
        let succs: Vec<BlockId> = self.successors_of(id);
        for s in succs { self.blocks[s.0].preds.push(block); }
        id
    }

    pub fn terminator(&self, block: BlockId) -> Option<InstrId> {
        let b = &self.blocks[block.0];
        b.instrs.last().copied().filter(|i| self.nodes[i.0].op.is_terminator())
    }

    pub fn is_terminated(&self, block: BlockId) -> bool {
        self.terminator(block).is_some()
    }

    /// Position of `iid` inside its block's `instrs` list. Panics if `iid` is not in a block.
    pub fn position(&self, iid: InstrId) -> (BlockId, usize) {
        let b = self.nodes[iid.0].block.expect("instruction has no block");
        let k = self.blocks[b.0].instrs.iter().position(|i| *i == iid)
            .expect("instruction not in its block's list");
        (b, k)
    }

    /// Inserts `instr` into `block` directly before `at`. Returns the new instruction's id.
    /// Panics if `at` is not in `block`. Does not update predecessor edges (caller's job if
    /// the new instr is a terminator — but typically `insert_before` is used for non-terminator
    /// setup before a terminator).
    pub fn insert_before(&mut self, at: InstrId, mut instr: Instr) -> InstrId {
        let (block, k) = self.position(at);
        instr.block = Some(block);
        let id = InstrId(self.nodes.len());
        self.nodes.push(instr);
        self.blocks[block.0].instrs.insert(k, id);
        let succs = self.successors_of(id);
        for s in succs { self.blocks[s.0].preds.push(block); }
        id
    }

    /// Removes `iid` from its block's `instrs` list and clears `nodes[iid].block`. The node
    /// itself stays in `nodes` (for stable InstrIds); any remaining uses will still resolve to
    /// its `Value::Instr(iid)` but the verifier flags it as not in the function.
    pub fn remove_from_block(&mut self, iid: InstrId) {
        if let Some(b) = self.nodes[iid.0].block {
            self.blocks[b.0].instrs.retain(|i| *i != iid);
            self.nodes[iid.0].block = None;
        }
    }

    /// Replaces the terminator of `block` by `new_term`. Removes the pred-edges from the old
    /// terminator and adds the ones from the new terminator. Panics if `block` has no
    /// terminator yet or `new_term` is not a terminator.
    pub fn replace_terminator(&mut self, block: BlockId, new_term: Instr) {
        assert!(new_term.op.is_terminator(), "new terminator is not a terminator");
        let old_tid = self.terminator(block).expect("no terminator to replace");
        // Detach old pred edges.
        let old_succs = self.successors_of(old_tid);
        for s in &old_succs {
            if let Some(k) = self.blocks[s.0].preds.iter().position(|p| *p == block) {
                self.blocks[s.0].preds.remove(k);
            }
        }
        // Remove the old terminator's instr from the block list.
        self.blocks[block.0].instrs.pop();
        self.nodes[old_tid.0].block = None;
        // Add the new one at the end.
        let mut new_term = new_term;
        new_term.block = Some(block);
        let new_id = InstrId(self.nodes.len());
        self.nodes.push(new_term);
        self.blocks[block.0].instrs.push(new_id);
        let succs = self.successors_of(new_id);
        for s in succs { self.blocks[s.0].preds.push(block); }
    }

    pub fn successors_of(&self, id: InstrId) -> Vec<BlockId> {
        match &self.nodes[id.0].op {
            Op::Jump { target } => vec![*target],
            Op::Branch { if_true, if_false, .. } => vec![*if_true, *if_false],
            Op::Switch { targets, otherwise, .. } => {
                let mut v = targets.clone();
                v.push(*otherwise);
                v
            }
            _ => vec![],
        }
    }
}

// ---------------------------------------------------------------------- module (program)

/// One datum of a global's initial contents: `size` bytes at `offset`, either `value` or
/// (if `symbol` is Some) the address of `symbol` plus `value`. Bytes no datum covers are zero.
#[derive(Clone, Debug)]
pub struct Datum {
    pub offset: i32,
    pub size: i32,
    pub value: i64,
    pub symbol: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Global {
    pub symbol: String,
    pub size: i32,
    pub init: Vec<Datum>,
    pub read_only: bool,
}

#[derive(Clone, Default, Debug)]
pub struct Module {
    pub globals: Vec<Global>,
    pub functions: Vec<Function>,
    /// Lookup from function name to index into `functions`.
    pub by_name: HashMap<String, usize>,
}

impl Module {
    pub fn function(&self, name: &str) -> Option<&Function> {
        self.by_name.get(name).map(|&i| &self.functions[i])
    }
    pub fn push_function(&mut self, f: Function) {
        let i = self.functions.len();
        self.by_name.insert(f.name.clone(), i);
        self.functions.push(f);
    }
}
