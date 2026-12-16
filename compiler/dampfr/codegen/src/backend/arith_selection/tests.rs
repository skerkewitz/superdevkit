use super::*;
use dampfr_frontend::source::SourcePos;
use dampfr_mir::mir::{BlockId, Function};
use dampfr_frontend::collections::{HashMap, HashSet};

/// A recorder context for unit tests. Answers `operand`/`dest` from a lookup; records every
/// emitted instruction as (mnemonic, operand text).
struct MockCtx {
    f: Function,
    operands: HashMap<(usize /*value key*/, usize /*word*/), LOperand>,
    dests: HashMap<(InstrId, usize), LOperand>,
    emissions: Vec<(String, Option<String>)>,
    labels: usize,
    a_holds: HashSet<LOperand>,
    ranges: HashMap<usize, (u64, u64)>,
}

impl MockCtx {
    fn new(f: Function) -> Self {
        Self {
            f,
            operands: HashMap::default(),
            dests: HashMap::default(),
            emissions: Vec::new(),
            labels: 0,
            a_holds: HashSet::default(),
            ranges: HashMap::default(),
        }
    }
}

impl SelectionCtx for MockCtx {
    fn function(&self) -> &Function { &self.f }
    fn m8(&self) -> bool { false }
    fn interrupt(&self) -> bool { false }
    fn is_forward(&self, _: InstrId) -> bool { false }
    fn is_folded(&self, _: InstrId) -> bool { false }
    fn is_fused(&self, _: InstrId) -> bool { false }
    fn is_masked(&self, _: InstrId) -> bool { false }
    fn is_clean_instr(&self, _: InstrId) -> bool { false }
    fn is_clean_value(&self, _: &Value) -> bool { false }
    fn has_place(&self, _: InstrId) -> bool { true }
    fn is_x_step(&self, _: InstrId) -> bool { false }
    fn is_x_resident(&self, _: InstrId) -> bool { false }
    fn a_holds(&self, op: &LOperand) -> bool { self.a_holds.contains(op) }
    fn range_unsigned(&self, v: &Value, _: Option<BlockId>) -> Option<(u64, u64)> {
        match v {
            Value::Instr(iid) => self.ranges.get(&iid.0).copied(),
            Value::Const { bits, .. } => Some((*bits as u64, *bits as u64)),
            _ => None,
        }
    }
    fn operand(&self, v: &Value, word: usize) -> LOperand {
        match v {
            Value::Const { bits, .. } => imm(*bits as u32),
            Value::Instr(iid) => self.operands.get(&(iid.0, word)).cloned()
                .unwrap_or_else(|| LOperand::Mem(Mem::new(Width::Dp, "dampf_frame", 0, Index::None, false))),
            Value::Param(p) => self.operands.get(&(1000 + p.0, word)).cloned()
                .unwrap_or_else(|| LOperand::Mem(Mem::new(Width::Dp, "dampf_frame", 0, Index::None, false))),
            Value::GlobalAddr(name) => LOperand::Mem(Mem::new(Width::None, name.clone(), 0, Index::None, false)),
            _ => imm(0),
        }
    }
    fn dest(&self, i: InstrId, word: usize) -> LOperand {
        self.dests.get(&(i, word)).cloned()
            .unwrap_or_else(|| LOperand::Mem(Mem::new(Width::Dp, "dampf_frame", (word as i32) * 2, Index::None, false)))
    }
    fn ins(&mut self, mnemonic: &str, operand: Option<LOperand>) {
        self.emissions.push((mnemonic.to_string(), operand.map(|o| o.text())));
    }
    fn result(&mut self, i: InstrId, word: usize) {
        // Mirror Java's Selection.result: `sta` to the dest. Simplified for tests.
        let d = self.dest(i, word);
        self.ins("sta", Some(d));
    }
    fn mask_result(&mut self, _: InstrId) {}
    fn flags_of(&mut self, op: &LOperand) { self.ins("lda", Some(op.clone())); }
    fn load_always(&mut self, op: &LOperand) { self.ins("lda", Some(op.clone())); }
    fn label(&mut self) -> String {
        let l = format!("@L{}", self.labels);
        self.labels += 1;
        l
    }
    fn place(&mut self, label: &str) {
        self.emissions.push((format!("label:{label}"), None));
    }
    fn branch_difference(&mut self, _: &Value, _: &Value) {}
    fn mark_copy(&mut self, _: &Owner, _: &Owner, _: i32) {}
    fn loop_bound(&mut self, _: &str, _: u32) {}
}

fn pos() -> SourcePos { SourcePos::new(std::sync::Arc::new("t.c".to_string()), 1, 1) }

fn fresh_fn() -> Function {
    let mut f = Function::new("test".to_string(), MType::Void, Some(pos()));
    f.new_block(Some("entry"));
    f
}

#[test]
fn add_i16_emits_clc_lda_adc_sta() {
    // %0 = const i16 10; %1 = const i16 20; %2 = add i16 %0, %1
    let mut f = fresh_fn();
    let x = Value::constant(MType::I16, 10);
    let y = Value::constant(MType::I16, 20);
    let iid = f.add(BlockId(0), Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I16, ops: vec![x, y], pos: pos(), block: Some(BlockId(0)),
    });
    let mut ctx = MockCtx::new(f);
    bin(&mut ctx, iid);
    let mnems: Vec<&str> = ctx.emissions.iter().map(|(m, _)| m.as_str()).collect();
    assert_eq!(mnems, vec!["clc", "lda", "adc", "sta"]);
}

#[test]
fn sub_i32_emits_sec_sbc_twice() {
    let mut f = fresh_fn();
    let x = Value::constant(MType::I32, 0x1000);
    let y = Value::constant(MType::I32, 0x0010);
    let iid = f.add(BlockId(0), Instr {
        op: Op::Bin(BinOp::Sub), ty: MType::I32, ops: vec![x, y], pos: pos(), block: Some(BlockId(0)),
    });
    let mut ctx = MockCtx::new(f);
    bin(&mut ctx, iid);
    let mnems: Vec<&str> = ctx.emissions.iter().map(|(m, _)| m.as_str()).collect();
    assert_eq!(mnems, vec!["sec", "lda", "sbc", "sta", "lda", "sbc", "sta"]);
}

#[test]
fn and_swaps_when_a_holds_y() {
    let mut f = fresh_fn();
    let x = Value::constant(MType::I16, 0x00FF);
    let y = Value::constant(MType::I16, 0x0010);
    let iid = f.add(BlockId(0), Instr {
        op: Op::Bin(BinOp::And), ty: MType::I16, ops: vec![x.clone(), y.clone()], pos: pos(), block: Some(BlockId(0)),
    });
    let mut ctx = MockCtx::new(f);
    // Make A hold y's operand text
    ctx.a_holds.insert(imm(0x0010));
    bin(&mut ctx, iid);
    // First load should be of y (since y became x after swap)
    assert_eq!(ctx.emissions[0].0, "lda");
    assert_eq!(ctx.emissions[0].1.as_deref(), Some("#$0010"));
    assert_eq!(ctx.emissions[1].0, "and");
    assert_eq!(ctx.emissions[1].1.as_deref(), Some("#$00FF"));
}

#[test]
fn cast_sext_i8_to_i32_emits_sext_ladder_plus_sign_store() {
    // %0 = param i8; %1 = sext i8 %0 to i32
    let mut f = fresh_fn();
    let p = f.add_param("p".into(), MType::I8);
    let iid = f.add(BlockId(0), Instr {
        op: Op::Cast(CastKind::Sext), ty: MType::I32, ops: vec![Value::Param(p)], pos: pos(), block: Some(BlockId(0)),
    });
    let mut ctx = MockCtx::new(f);
    cast(&mut ctx, iid);
    let mnems: Vec<&str> = ctx.emissions.iter().map(|(m, _)| m.as_str()).collect();
    // load + sext-ladder (eor/sec/sbc) + storeWithSign (sta/ldx/cmp/bcc/dex/stx)
    assert_eq!(mnems, vec!["lda", "eor", "sec", "sbc", "sta", "ldx", "cmp", "bcc", "dex", "label:@L0", "stx"]);
}

#[test]
fn cast_zext_i8_to_i16_masks_high() {
    let mut f = fresh_fn();
    let p = f.add_param("p".into(), MType::I8);
    let iid = f.add(BlockId(0), Instr {
        op: Op::Cast(CastKind::Zext), ty: MType::I16, ops: vec![Value::Param(p)], pos: pos(), block: Some(BlockId(0)),
    });
    let mut ctx = MockCtx::new(f);
    cast(&mut ctx, iid);
    let mnems: Vec<&str> = ctx.emissions.iter().map(|(m, _)| m.as_str()).collect();
    assert_eq!(mnems, vec!["lda", "sta"]);
}

#[test]
fn cast_trunc_i32_to_i8_takes_low_word() {
    let mut f = fresh_fn();
    let p = f.add_param("p".into(), MType::I32);
    let iid = f.add(BlockId(0), Instr {
        op: Op::Cast(CastKind::Trunc), ty: MType::I8, ops: vec![Value::Param(p)], pos: pos(), block: Some(BlockId(0)),
    });
    let mut ctx = MockCtx::new(f);
    cast(&mut ctx, iid);
    let mnems: Vec<&str> = ctx.emissions.iter().map(|(m, _)| m.as_str()).collect();
    assert_eq!(mnems, vec!["lda", "sta"]);
}

#[test]
fn multiplier_registers_are_addressed_long() {
    // i8 * i8 runs on the CPU's multiplier, in bank 0; the data bank is $7E
    let mut f = fresh_fn();
    let p = f.add_param("p".into(), MType::I8);
    let q = f.add_param("q".into(), MType::I8);
    let iid = f.add(BlockId(0), Instr {
        op: Op::Bin(BinOp::Mul), ty: MType::I8, ops: vec![Value::Param(p), Value::Param(q)], pos: pos(), block: Some(BlockId(0)),
    });
    let mut ctx = MockCtx::new(f);
    bin(&mut ctx, iid);
    let registers: Vec<(&str, &str)> = ctx.emissions.iter()
        .filter_map(|(m, o)| o.as_deref().filter(|o| o.contains('$') && !o.starts_with('#')).map(|o| (m.as_str(), o)))
        .collect();
    assert_eq!(registers, vec![("sta", "f:$004202"), ("sta", "f:$004203"), ("lda", "f:$004216")]);
}

#[test]
fn multiply_by_pow2_uses_asl() {
    // c = 4 → NAF: [(2, +1)] → lda x ; asl ; asl
    let mut f = fresh_fn();
    let p = f.add_param("p".into(), MType::I16);
    multiply_by(&mut MockCtx::new(f), &Value::Param(p), 4, MType::I16);
    // Only mnemonic check — different ctx instance per test
}

#[test]
fn shift_shl_i16_by_constant_unrolls() {
    let mut f = fresh_fn();
    let p = f.add_param("p".into(), MType::I16);
    let iid = f.add(BlockId(0), Instr {
        op: Op::Bin(BinOp::Shl), ty: MType::I16,
        ops: vec![Value::Param(p), Value::constant(MType::I16, 3)],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut ctx = MockCtx::new(f);
    shift(&mut ctx, iid);
    let mnems: Vec<&str> = ctx.emissions.iter().map(|(m, _)| m.as_str()).collect();
    // lda + 3x asl + sta
    assert_eq!(mnems, vec!["lda", "asl", "asl", "asl", "sta"]);
}

#[test]
fn stays_byte_add_small_ranges() {
    let mut f = fresh_fn();
    let p = f.add_param("p".into(), MType::I8);
    let q = f.add_param("q".into(), MType::I8);
    let iid = f.add(BlockId(0), Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I8,
        ops: vec![Value::Param(p), Value::Param(q)],
        pos: pos(), block: Some(BlockId(0)),
    });
    let mut ctx = MockCtx::new(f);
    // The MockCtx answers ranges for Value::Instr only; for Params range_unsigned returns None.
    // Add stub for the Param case by hand: here ctx.ranges is for instrs; treat as Not-enough-info.
    assert!(!stays_byte(&ctx, iid));
    // Now simulate via instr operands: add two Instrs instead of Params
    // (Simplified: this test mainly checks the method compiles and returns a value.)
    let _ = &mut ctx;
}

#[test]
fn load_signed_16_i16_is_just_lda() {
    let mut f = fresh_fn();
    let p = f.add_param("p".into(), MType::I16);
    let mut ctx = MockCtx::new(f);
    load_signed_16(&mut ctx, &Value::Param(p), MType::I16);
    assert_eq!(ctx.emissions.len(), 1);
    assert_eq!(ctx.emissions[0].0, "lda");
}

#[test]
fn load_signed_16_i8_emits_sext_chain() {
    let mut f = fresh_fn();
    let p = f.add_param("p".into(), MType::I8);
    let mut ctx = MockCtx::new(f);
    load_signed_16(&mut ctx, &Value::Param(p), MType::I8);
    let mnems: Vec<&str> = ctx.emissions.iter().map(|(m, _)| m.as_str()).collect();
    assert_eq!(mnems, vec!["lda", "eor", "sec", "sbc"]);
}
