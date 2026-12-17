//! MIR interpreter. Direct port of `dampf.mir.Interpreter`.
//!
//! Memory model: globals live one after the other from $10000; every call gets a frame from
//! $400000. Addresses below $10000 are I/O — stores there are dropped, loads read 0. Pointers
//! are plain 32-bit addresses.

use crate::mir::*;
use dampfr_frontend::collections::HashMap;

const GLOBALS: i64 = 0x10000;
const FRAMES: i64 = 0x400000;
const SIZE: i64 = 0x800000;

/// Sees every value an instruction produces, and each parameter's value on entry to its function: tests check
/// the range analysis with it ([`crate::analysis::ranges::checker`]). Java's `Interpreter.Observer`.
/// `f` is the function's index in the module.
pub trait Observer {
    fn value(&mut self, f: usize, id: InstrId, bits: i64);

    fn param(&mut self, _f: usize, _p: ParamId, _bits: i64) {}
}

pub struct Interpreter<'a> {
    module: &'a Module,
    observer: Option<Box<dyn Observer + 'a>>,
    mem: Vec<u8>,
    global_address: HashMap<String, i64>,
    global_size: HashMap<String, i32>,
    frame_top: i64,
    steps: u64,
    max_steps: u64,
    layouts: HashMap<usize, Layout>,
}

#[derive(Clone, Debug)]
struct Layout {
    /// Total number of value slots (one per param, one per value-producing instr).
    values: usize,
    /// Index into the per-frame values array for each Param.
    param_index: Vec<usize>,
    /// Index into the per-frame values array for each Instr node.
    node_index: Vec<i32>, // -1 for void instructions
    /// Byte offset within the frame for each Slot.
    slot_offset: Vec<i32>,
    frame_size: i32,
}

struct Frame {
    values: Vec<i64>,
    slot_base: i64,
    slot_offset: Vec<i32>,
}

impl<'a> Interpreter<'a> {
    pub fn new(module: &'a Module, max_steps: u64) -> Self {
        let mut it = Self {
            module,
            observer: None,
            mem: vec![0u8; SIZE as usize],
            global_address: HashMap::default(),
            global_size: HashMap::default(),
            frame_top: FRAMES,
            steps: 0,
            max_steps,
            layouts: HashMap::default(),
        };
        it.init_globals();
        it
    }

    fn init_globals(&mut self) {
        let mut next = GLOBALS;
        for g in &self.module.globals {
            self.global_address.insert(g.symbol.clone(), next);
            self.global_size.insert(g.symbol.clone(), g.size);
            next += g.size.max(1) as i64;
            if next >= FRAMES {
                panic!("the globals do not fit the interpreter's memory");
            }
        }
        // Second pass: initial contents, now that every symbol has an address.
        let globals = self.module.globals.clone();
        for g in &globals {
            let base = self.global_address[&g.symbol];
            for d in &g.init {
                let v = match &d.symbol {
                    Some(sym) => self.global_address[sym] + d.value,
                    None => d.value,
                };
                self.store(base + d.offset as i64, d.size as usize, v);
            }
        }
    }

    /// From now on `observer` sees every value ([`Observer`]).
    pub fn observe(&mut self, observer: impl Observer + 'a) {
        self.observer = Some(Box::new(observer));
    }

    pub fn address_of(&self, symbol: &str) -> i64 { self.global_address[symbol] }

    /// `size` bytes at an address, little endian. Addresses below GLOBALS read 0.
    pub fn load(&self, address: i64, size: usize) -> i64 {
        let mut v: i64 = 0;
        for i in 0..size {
            let a = address + i as i64;
            let byte = if a < GLOBALS { 0 } else { self.mem[a as usize] };
            v |= (byte as i64) << (8 * i);
        }
        v
    }

    fn store(&mut self, address: i64, size: usize, value: i64) {
        for i in 0..size {
            let a = address + i as i64;
            let b = ((value >> (8 * i)) & 0xFF) as u8;
            if a >= GLOBALS {
                self.mem[a as usize] = b;
            }
        }
    }

    pub fn call(&mut self, function_name: &str, args: Vec<i64>) -> i64 {
        let f_idx = *self.module.by_name.get(function_name)
            .unwrap_or_else(|| panic!("no function {function_name}"));
        self.run(f_idx, args)
    }

    fn layout(&mut self, f_idx: usize) -> Layout {
        if let Some(l) = self.layouts.get(&f_idx) { return l.clone(); }
        let f = &self.module.functions[f_idx];
        let mut param_index = vec![0usize; f.params.len()];
        let mut node_index = vec![-1i32; f.nodes.len()];
        let mut n = 0usize;
        for (i, _) in f.params.iter().enumerate() {
            param_index[i] = n; n += 1;
        }
        for b in &f.blocks {
            for id in &b.instrs {
                if f.nodes[id.0].ty != MType::Void {
                    node_index[id.0] = n as i32; n += 1;
                }
            }
        }
        let mut slot_offset = vec![0i32; f.slots.len()];
        let mut size = 0i32;
        for (i, s) in f.slots.iter().enumerate() {
            slot_offset[i] = size;
            size += s.size.max(1);
        }
        let l = Layout { values: n, param_index, node_index, slot_offset, frame_size: size };
        self.layouts.insert(f_idx, l.clone());
        l
    }

    fn run(&mut self, f_idx: usize, args: Vec<i64>) -> i64 {
        let layout = self.layout(f_idx);
        let frame_start = self.frame_top;
        if frame_start + layout.frame_size as i64 >= SIZE {
            panic!("out of frame memory");
        }
        self.frame_top = frame_start + layout.frame_size as i64;
        let mut frame = Frame {
            values: vec![0i64; layout.values],
            slot_base: frame_start,
            slot_offset: layout.slot_offset.clone(),
        };
        // Params.
        {
            let f = &self.module.functions[f_idx];
            for (i, p) in f.params.iter().enumerate() {
                frame.values[layout.param_index[i]] = p.ty.wrap(args[i]);
                if let Some(o) = self.observer.as_mut() {
                    o.param(f_idx, ParamId(i), frame.values[layout.param_index[i]]);
                }
            }
        }

        let mut prev: Option<BlockId> = None;
        let mut block = BlockId(0);
        let result = loop {
            match self.step_block(f_idx, &layout, &mut frame, prev, block) {
                StepResult::Return(v) => break v,
                StepResult::Goto(next) => { prev = Some(block); block = next; }
            }
        };
        self.frame_top = frame_start;
        result
    }

    /// Runs one block of `f_idx` to its terminator; returns either the function's return value
    /// (Ret reached) or the next block (Jump/Branch/Switch taken).
    fn step_block(
        &mut self,
        f_idx: usize,
        layout: &Layout,
        frame: &mut Frame,
        prev: Option<BlockId>,
        block: BlockId,
    ) -> StepResult {
        // Phis in lockstep: read every incoming value before writing any destination.
        let phi_count = {
            let f = &self.module.functions[f_idx];
            let b = &f.blocks[block.0];
            let mut n = 0;
            while n < b.instrs.len() && matches!(f.nodes[b.instrs[n].0].op, Op::Phi { .. }) { n += 1; }
            n
        };
        let mut phi_values: Vec<i64> = Vec::with_capacity(phi_count);
        for k in 0..phi_count {
            let phi_arg = {
                let f = &self.module.functions[f_idx];
                let id = f.blocks[block.0].instrs[k];
                let ops_k = match &f.nodes[id.0].op {
                    Op::Phi { from } => from.iter().position(|p| Some(*p) == prev)
                        .unwrap_or_else(|| panic!("phi in {:?} has no operand for {:?}", block, prev)),
                    _ => unreachable!(),
                };
                f.nodes[id.0].ops[ops_k].clone()
            };
            phi_values.push(self.eval(f_idx, &phi_arg, frame));
        }
        for k in 0..phi_count {
            let (idx_in_frame, wrapped) = {
                let f = &self.module.functions[f_idx];
                let id = f.blocks[block.0].instrs[k];
                let n = &f.nodes[id.0];
                (layout.node_index[id.0], n.ty.wrap(phi_values[k]))
            };
            frame.values[idx_in_frame as usize] = wrapped;
            if let Some(o) = self.observer.as_mut() {
                o.value(f_idx, self.module.functions[f_idx].blocks[block.0].instrs[k], wrapped);
            }
        }

        let instrs_len = self.module.functions[f_idx].blocks[block.0].instrs.len();
        for k in phi_count..instrs_len {
            self.steps += 1;
            if self.steps > self.max_steps {
                panic!("more than {} MIR instructions: endless loop?", self.max_steps);
            }
            let id = self.module.functions[f_idx].blocks[block.0].instrs[k];
            let kind = discriminant_of(&self.module.functions[f_idx].nodes[id.0].op);
            match kind {
                OpKind::Jump => {
                    let t = match &self.module.functions[f_idx].nodes[id.0].op {
                        Op::Jump { target } => *target, _ => unreachable!(),
                    };
                    return StepResult::Goto(t);
                }
                OpKind::Branch => {
                    let (cond_op, if_true, if_false) = {
                        let n = &self.module.functions[f_idx].nodes[id.0];
                        let (t, e) = match &n.op {
                            Op::Branch { if_true, if_false, .. } => (*if_true, *if_false),
                            _ => unreachable!(),
                        };
                        (n.ops[0].clone(), t, e)
                    };
                    let c = self.eval(f_idx, &cond_op, frame);
                    return StepResult::Goto(if c != 0 { if_true } else { if_false });
                }
                OpKind::Switch => {
                    let (v_op, cases, targets, otherwise) = {
                        let n = &self.module.functions[f_idx].nodes[id.0];
                        match &n.op {
                            Op::Switch { cases, targets, otherwise } =>
                                (n.ops[0].clone(), cases.clone(), targets.clone(), *otherwise),
                            _ => unreachable!(),
                        }
                    };
                    let v = self.eval(f_idx, &v_op, frame);
                    let op_ty = v_op.ty(&self.module.functions[f_idx]);
                    let mut target = otherwise;
                    for (i, c) in cases.iter().enumerate() {
                        if op_ty.wrap(*c) == v { target = targets[i]; break; }
                    }
                    return StepResult::Goto(target);
                }
                OpKind::Ret => {
                    let r = {
                        let f = &self.module.functions[f_idx];
                        let n = &f.nodes[id.0];
                        if n.ops.is_empty() { None } else { Some(n.ops[0].clone()) }
                    };
                    let v = match r {
                        Some(op) => self.eval(f_idx, &op, frame),
                        None => 0,
                    };
                    return StepResult::Return(v);
                }
                OpKind::Unreachable => panic!("a hint does not hold (DAMPF_RANGE)"),
                _ => {
                    let v = self.execute(f_idx, id, frame);
                    let (idx_in_frame, ty) = {
                        let n = &self.module.functions[f_idx].nodes[id.0];
                        (layout.node_index[id.0], n.ty)
                    };
                    if ty != MType::Void {
                        frame.values[idx_in_frame as usize] = v;
                        if let Some(o) = self.observer.as_mut() {
                            o.value(f_idx, id, v);
                        }
                    }
                }
            }
        }
        panic!("block {:?} ran off the end without a terminator", block);
    }

    /// An access's address, checked: one based on a global or a frame slot must lie within that object (C makes
    /// any other access undefined, and dampfr relies on it, ADR-6F8NBESR). Java's `Interpreter.inObject`.
    fn in_object(&self, f_idx: usize, access: InstrId, address: i64, size: i32, frame: &Frame) {
        let f = &self.module.functions[f_idx];
        let (base, length) = match crate::passes::gvn::locate(f, &f.nodes[access.0].ops[0]).base {
            Value::GlobalAddr(g) => (self.global_address[&g], self.global_size[&g]),
            Value::SlotAddr(s) => (frame.slot_base + i64::from(frame.slot_offset[s.0]), f.slots[s.0].size),
            _ => return,
        };
        if address < base || address + i64::from(size) > base + i64::from(length) {
            panic!("an access outside its object: {} at offset {} of {length} bytes ({})",
                crate::printer::instr_text_bare(f, access), address - base, f.nodes[access.0].pos);
        }
    }

    fn eval(&mut self, f_idx: usize, v: &Value, frame: &Frame) -> i64 {
        match v {
            Value::Const { bits, .. } => *bits,
            Value::Param(p) => {
                let idx = self.layout(f_idx).param_index[p.0];
                frame.values[idx]
            }
            Value::GlobalAddr(sym) => self.global_address[sym],
            Value::SlotAddr(s) => frame.slot_base + frame.slot_offset[s.0] as i64,
            Value::Undef(_) => 0,
            Value::Instr(i) => {
                let idx = self.layout(f_idx).node_index[i.0];
                if idx < 0 { 0 } else { frame.values[idx as usize] }
            }
        }
    }

    fn execute(&mut self, f_idx: usize, id: InstrId, frame: &mut Frame) -> i64 {
        // Take a snapshot of what we need; avoids holding borrows across mutating `eval`/`store`.
        let (op, ty, ops) = {
            let n = &self.module.functions[f_idx].nodes[id.0];
            (n.op.clone(), n.ty, n.ops.clone())
        };
        match op {
            Op::Bin(b) => {
                let x = self.eval(f_idx, &ops[0], frame);
                let y = self.eval(f_idx, &ops[1], frame);
                bin(b, ty, x, y)
            }
            Op::Cmp(p) => {
                let op0 = ops[0].clone();
                let op_ty = { let f = &self.module.functions[f_idx]; op0.ty(f) };
                let x = self.eval(f_idx, &op0, frame);
                let y = self.eval(f_idx, &ops[1], frame);
                if cmp(p, op_ty, x, y) { 1 } else { 0 }
            }
            Op::Cast(kind) => {
                let x = self.eval(f_idx, &ops[0], frame);
                let from = { let f = &self.module.functions[f_idx]; ops[0].ty(f) };
                match kind {
                    CastKind::Zext | CastKind::Trunc | CastKind::PtrToInt | CastKind::IntToPtr => ty.wrap(x),
                    CastKind::Sext => ty.wrap(from.signed(x)),
                }
            }
            Op::PtrAdd => {
                let base = self.eval(f_idx, &ops[0], frame);
                let off_ty = { let f = &self.module.functions[f_idx]; ops[1].ty(f) };
                let off = self.eval(f_idx, &ops[1], frame);
                MType::Ptr.wrap(base + off_ty.signed(off))
            }
            Op::Load { .. } => {
                let addr = self.address_value(f_idx, &ops[0], frame);
                self.in_object(f_idx, id, addr, ty.size(), frame);
                self.load(addr, ty.size() as usize)
            }
            Op::Store { .. } => {
                let addr = self.address_value(f_idx, &ops[0], frame);
                let val_ty = { let f = &self.module.functions[f_idx]; ops[1].ty(f) };
                self.in_object(f_idx, id, addr, val_ty.size(), frame);
                let val = self.eval(f_idx, &ops[1], frame);
                self.store(addr, val_ty.size() as usize, val);
                0
            }
            Op::Copy { size } => {
                let to = self.address_value(f_idx, &ops[0], frame);
                let from = self.address_value(f_idx, &ops[1], frame);
                let mut tmp = vec![0i64; size as usize];
                for k in 0..size as usize { tmp[k] = self.load(from + k as i64, 1); }
                for k in 0..size as usize { self.store(to + k as i64, 1, tmp[k]); }
                0
            }
            Op::Call { callee } => {
                let args: Vec<i64> = ops.iter().map(|a| self.eval(f_idx, a, frame)).collect();
                let r = self.call(&callee, args);
                ty.wrap(r)
            }
            _ => panic!("cannot execute non-data op here"),
        }
    }

    fn address_value(&mut self, f_idx: usize, v: &Value, frame: &Frame) -> i64 {
        let a = self.eval(f_idx, v, frame);
        if a < 0 || a >= SIZE {
            panic!("address ${a:X} outside the interpreter's memory");
        }
        a
    }
}

enum StepResult { Return(i64), Goto(BlockId) }

// Cheap discriminant without using std::mem::discriminant (we need to match enums with payloads).
#[derive(Clone, Copy, Eq, PartialEq)]
enum OpKind { Bin, Cmp, Cast, PtrAdd, Load, Store, Copy, Call, Phi, Jump, Branch, Ret, Switch, Unreachable }

fn discriminant_of(op: &Op) -> OpKind {
    match op {
        Op::Bin(_) => OpKind::Bin,
        Op::Cmp(_) => OpKind::Cmp,
        Op::Cast(_) => OpKind::Cast,
        Op::PtrAdd => OpKind::PtrAdd,
        Op::Load { .. } => OpKind::Load,
        Op::Store { .. } => OpKind::Store,
        Op::Copy { .. } => OpKind::Copy,
        Op::Call { .. } => OpKind::Call,
        Op::Phi { .. } => OpKind::Phi,
        Op::Jump { .. } => OpKind::Jump,
        Op::Branch { .. } => OpKind::Branch,
        Op::Ret => OpKind::Ret,
        Op::Switch { .. } => OpKind::Switch,
        Op::Unreachable => OpKind::Unreachable,
    }
}

pub fn bin(op: BinOp, t: MType, x: i64, y: i64) -> i64 {
    let bits = t.bits();
    let raw: i64 = match op {
        BinOp::Add => x.wrapping_add(y),
        BinOp::Sub => x.wrapping_sub(y),
        BinOp::Mul => x.wrapping_mul(y),
        BinOp::Udiv => {
            if y == 0 { panic!("division by zero"); }
            ((x as u64) / (y as u64)) as i64
        }
        BinOp::Urem => {
            if y == 0 { panic!("division by zero"); }
            ((x as u64) % (y as u64)) as i64
        }
        BinOp::Sdiv => {
            if y == 0 { panic!("division by zero"); }
            // C: truncation towards zero. Rust's / on i64 also truncates towards zero.
            t.signed(x).wrapping_div(t.signed(y))
        }
        BinOp::Srem => {
            if y == 0 { panic!("division by zero"); }
            t.signed(x).wrapping_rem(t.signed(y))
        }
        BinOp::And => x & y,
        BinOp::Or => x | y,
        BinOp::Xor => x ^ y,
        BinOp::Shl => if y as u32 >= bits { 0 } else { x.wrapping_shl(y as u32) },
        BinOp::Lshr => if y as u32 >= bits { 0 } else { ((x as u64) >> y) as i64 },
        BinOp::Ashr => {
            let sh = (y as u32).min(bits - 1);
            t.signed(x) >> sh
        }
        BinOp::Abds => {
            let sx = t.signed(x);
            let sy = t.signed(y);
            if sx > sy { x.wrapping_sub(y) } else { y.wrapping_sub(x) }
        }
    };
    t.wrap(raw)
}

pub fn cmp(pred: Pred, t: MType, x: i64, y: i64) -> bool {
    let xu = t.wrap(x) as u64;
    let yu = t.wrap(y) as u64;
    let sx = t.signed(x);
    let sy = t.signed(y);
    match pred {
        Pred::Eq => xu == yu,
        Pred::Ne => xu != yu,
        Pred::Ult => xu < yu,
        Pred::Ule => xu <= yu,
        Pred::Ugt => xu > yu,
        Pred::Uge => xu >= yu,
        Pred::Slt => sx < sy,
        Pred::Sle => sx <= sy,
        Pred::Sgt => sx > sy,
        Pred::Sge => sx >= sy,
    }
}
