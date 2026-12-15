//! Rust port of `MirCodeGen.layout()` (call graph and *proposed* frame bases) and of the order and
//! arithmetic by which `MirCodeGen.colourPlaces` gives the frames their final ones.
//!
//! Java walks every function once to collect `callees[f] = [g, …]` (each g a callee named by
//! a `call` instruction in f's body, deduplicated by identity in insertion order). It then
//! builds `FrameLayout` for each f, stores `frameSize[f] = layout.size`, and computes
//! `base(f) = max_{c in callees[f]} base(c) + frameSize[c]` memoised, with 0 for leaves.
//!
//! These bases only serve selection's decisions. The colouring then makes a frame smaller or larger
//! than `FrameLayout` proposed, so the addresses in the code come from [`PlacedFrames`]: callees
//! first ([`ModuleLayout::callees_first`]), each frame above those of its callees *as coloured*.
//!
//! The Rust port exposes the maps as [`ModuleLayout`], plus a convenience
//! [`ModuleLayout::into_callee_frames`] that packs `(name → base)` into the form
//! [`crate::backend::call_selection::CalleeFrames`] expects.

use dampfr_frontend::collections::{HashMap, HashSet};
use std::collections::BTreeMap;

use dampfr_mir::analysis::ranges::Ranges;
use dampfr_mir::mir::{InstrId, Module, Op, ParamId, Value};

use crate::backend::call_selection::CalleeFrames;
use crate::backend::frame_layout::{FrameKey, FrameLayout};
use crate::backend::selection::words;

/// Call-graph and frame-base result for one MIR module.
pub struct ModuleLayout {
    /// `f.name → [callee name, …]`, in insertion order, deduplicated. A function whose body
    /// contains no `call` instructions is absent from the map.
    pub callees: HashMap<String, Vec<String>>,
    /// `f.name → FrameLayout.size` for every MIR function in the module.
    pub frame_sizes: HashMap<String, i32>,
    /// `f.name → FrameLayout` for every MIR function in the module.
    pub layouts: HashMap<String, FrameLayout>,
    /// `f.name → base(f)` as proposed for selection, for every MIR function in the module.
    pub bases: HashMap<String, i32>,
    /// `f.name → { caller-instr-id → the callee's parameter }` — values
    /// computed directly into the callee's parameter slot. Java's `argumentsInPlace`
    /// (`MirCodeGen.layout()`): a value used as one argument of one later call in the same
    /// block, with no other call on the way, lives at the callee's own parameter place; the
    /// call needs not copy it.
    pub arguments_in_place: HashMap<String, HashMap<InstrId, CalleeParam>>,
}

/// A parameter of a called function (Java: the `Value.Param` in `argumentOf`). Its address depends
/// on where the callee's frame is: proposed for selection, placed for the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalleeParam {
    pub callee: String,
    pub param: ParamId,
}

/// Where each function's frame lies after the colouring (Java: `placedBase`, `placedSize` and
/// `frameTotal`). Filled callees first.
#[derive(Debug, Clone, Default)]
pub struct PlacedFrames {
    frames: HashMap<String, PlacedFrame>,
    /// The end of the highest frame placed so far.
    pub total: i32,
}

/// One function's frame after the colouring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacedFrame {
    pub base: i32,
    pub size: i32,
}

impl PlacedFrame {
    pub fn end(&self) -> i32 { self.base + self.size }
}

impl PlacedFrames {
    /// Where `name`'s frame begins: where the highest frame of the functions it calls ends (0 for
    /// a leaf). Panics if a callee is not placed yet.
    pub fn base_above_callees(&self, name: &str, layout: &ModuleLayout) -> i32 {
        layout.callees.get(name).into_iter().flatten().map(|c| self.of(c).end()).max().unwrap_or(0)
    }

    /// Records that `name`'s frame takes `[base, end)`.
    pub fn place(&mut self, name: &str, base: i32, end: i32) {
        self.frames.insert(name.to_string(), PlacedFrame { base, size: end - base });
        self.total = self.total.max(end);
    }

    /// `name`'s frame. Panics if it is not placed yet.
    pub fn of(&self, name: &str) -> PlacedFrame {
        *self.frames.get(name).unwrap_or_else(|| panic!("the frame of {name} is not placed yet"))
    }
}

impl ModuleLayout {
    /// Build the layout for `module`. Each function's `FrameLayout` is computed once; the
    /// recursion walking `callees` is memoised. Panics on cycles (Java throws
    /// `IllegalStateException`). `ranges` are the functions' ranges from
    /// [`crate::backend::mir_prelude::run`], in the order of `module.functions`.
    pub fn build(module: &Module, ranges: &[Ranges]) -> Self {
        let mut callees: HashMap<String, Vec<String>> = HashMap::default();
        for f in &module.functions {
            let mut seen: HashSet<String> = HashSet::default();
            for b in &f.blocks {
                for &iid in &b.instrs {
                    if let Op::Call { callee } = &f.nodes[iid.0].op {
                        if module.function(callee).is_some() && seen.insert(callee.clone()) {
                            callees
                                .entry(f.name.clone())
                                .or_default()
                                .push(callee.clone());
                        }
                    }
                }
            }
        }

        let mut frame_sizes: HashMap<String, i32> = HashMap::default();
        let mut layouts: HashMap<String, FrameLayout> = HashMap::default();
        for (f, ranges) in module.functions.iter().zip(ranges) {
            let layout = FrameLayout::new(f, ranges);
            frame_sizes.insert(f.name.clone(), layout.size);
            layouts.insert(f.name.clone(), layout);
        }

        let mut bases: HashMap<String, i32> = HashMap::default();
        for f in &module.functions {
            let mut path: Vec<String> = Vec::new();
            base_of(&f.name, &callees, &frame_sizes, &mut bases, &mut path);
        }

        let arguments_in_place = compute_arguments_in_place(module, &layouts);
        ModuleLayout { callees, frame_sizes, layouts, bases, arguments_in_place }
    }

    /// The end of the highest proposed frame (Java: `frameTotal` after `Selection.layout`).
    pub fn proposed_total(&self) -> i32 {
        self.bases.iter().map(|(name, base)| base + self.frame_sizes[name]).max().unwrap_or(0)
    }

    /// The proposed address of a callee's parameter.
    pub fn proposed_param(&self, p: &CalleeParam) -> i32 {
        self.bases[&p.callee] + self.param_offset(p)
    }

    /// A parameter's offset in its function's frame.
    pub fn param_offset(&self, p: &CalleeParam) -> i32 {
        self.layouts[&p.callee].offset[&FrameKey::Param(p.param)]
    }

    /// The indexes of the module's functions in the order Java's `colourPlaces` places them:
    /// `module.functions` in order, each after all the functions it calls.
    pub fn callees_first(&self, module: &Module) -> Vec<usize> {
        fn visit(
            name: &str,
            index: &HashMap<&str, usize>,
            callees: &HashMap<String, Vec<String>>,
            done: &mut HashSet<usize>,
            out: &mut Vec<usize>,
        ) {
            let i = index[name];
            if !done.insert(i) {
                return;
            }
            for c in callees.get(name).into_iter().flatten() {
                visit(c, index, callees, done, out);
            }
            out.push(i);
        }
        let index: HashMap<&str, usize> =
            module.functions.iter().enumerate().map(|(i, f)| (f.name.as_str(), i)).collect();
        let mut done = HashSet::default();
        let mut out = Vec::with_capacity(module.functions.len());
        for f in &module.functions {
            visit(&f.name, &index, &self.callees, &mut done, &mut out);
        }
        out
    }

    /// Pack this layout's `name → base` into a [`CalleeFrames`] for [`CallSelection`].
    pub fn into_callee_frames(&self) -> CalleeFrames {
        let mut cf = CalleeFrames::new();
        // Sort by key for determinism in debug output (CalleeFrames is a HashMap internally).
        let sorted: BTreeMap<&str, i32> =
            self.bases.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        for (name, base) in sorted {
            cf.set(name, base);
        }
        cf
    }
}

/// Java `MirCodeGen.argumentsInPlace`: for each call `C = call g(a0, a1, …)` in function `f`,
/// a MIR instruction `v` used as the k-th operand of `C` lives at `g`'s own parameter
/// place if (1) `v` is defined in the same block as `C`, (2) `v` is not a `Phi`, (3) `v`
/// appears exactly once among `C.ops`, (4) `v`'s only uses other than `C` are references
/// *between* `v`'s definition and `C` (counted as `before`), so `uses[v] == 1 + before`,
/// (5) no other call sits between `v`'s definition and `C`, (6) `v`'s word count matches
/// the callee parameter's.
///
/// Returns `f.name → { v.iid → the callee's parameter }`.
fn compute_arguments_in_place(
    module: &Module,
    layouts: &HashMap<String, FrameLayout>,
) -> HashMap<String, HashMap<InstrId, CalleeParam>> {
    let mut out: HashMap<String, HashMap<InstrId, CalleeParam>> = HashMap::default();
    for f in &module.functions {
        // uses[d] = total number of operand references to instr d across the function.
        let mut uses: HashMap<InstrId, usize> = HashMap::default();
        for b in &f.blocks {
            for &iid in &b.instrs {
                for op in &f.nodes[iid.0].ops {
                    if let Value::Instr(d) = op {
                        *uses.entry(*d).or_insert(0) += 1;
                    }
                }
            }
        }
        // Scan each block for Call instructions in order.
        for (bi, b) in f.blocks.iter().enumerate() {
            let block_id = dampfr_mir::mir::BlockId(bi);
            let is_: Vec<InstrId> = b.instrs.clone();
            for (n, &call_iid) in is_.iter().enumerate() {
                let call_node = &f.nodes[call_iid.0];
                let callee_name = match &call_node.op {
                    Op::Call { callee } => callee.clone(),
                    _ => continue,
                };
                let Some(callee) = module.function(&callee_name) else { continue };
                let Some(callee_layout) = layouts.get(&callee_name) else { continue };
                for (k, operand) in call_node.ops.iter().enumerate() {
                    let Value::Instr(v_iid) = operand else { continue };
                    let v_node = &f.nodes[v_iid.0];
                    if matches!(v_node.op, Op::Phi { .. }) { continue; }
                    // v has a place of its own to give up
                    if !layouts[&f.name].offset.contains_key(&FrameKey::Instr(*v_iid)) { continue; }
                    // v must live in this block
                    if v_node.block != Some(block_id) { continue; }
                    // exactly one occurrence in the call's ops
                    let first = call_node.ops.iter().position(|o| Value::same(o, operand)).unwrap();
                    let last = call_node.ops.iter().rposition(|o| Value::same(o, operand)).unwrap();
                    if first != k || last != k { continue; }
                    // find v's position in the block
                    let Some(def_pos) = is_.iter().position(|iid| *iid == *v_iid) else { continue };
                    // count uses of v on the way to the call
                    let mut before = 0usize;
                    let mut call_between = false;
                    for j in (def_pos + 1)..n {
                        let j_node = &f.nodes[is_[j].0];
                        if matches!(j_node.op, Op::Call { .. }) { call_between = true; }
                        if j_node.ops.iter().any(|o| Value::same(o, operand)) { before += 1; }
                    }
                    if uses.get(v_iid).copied().unwrap_or(0) != 1 + before { continue; }
                    if call_between { continue; }
                    if k >= callee.params.len() { continue; }
                    let p = &callee.params[k];
                    if words(p.ty) != words(v_node.ty) { continue; }
                    if !callee_layout.offset.contains_key(&FrameKey::Param(ParamId(k))) { continue; }
                    out.entry(f.name.clone()).or_default()
                        .insert(*v_iid, CalleeParam { callee: callee_name.clone(), param: ParamId(k) });
                }
            }
        }
    }
    out
}

fn base_of(
    name: &str,
    callees: &HashMap<String, Vec<String>>,
    frame_sizes: &HashMap<String, i32>,
    bases: &mut HashMap<String, i32>,
    path: &mut Vec<String>,
) -> i32 {
    if let Some(&b) = bases.get(name) {
        return b;
    }
    if path.iter().any(|p| p == name) {
        panic!("recursion through {name}");
    }
    path.push(name.to_string());
    let mut b = 0i32;
    if let Some(cs) = callees.get(name) {
        for c in cs {
            let cb = base_of(c, callees, frame_sizes, bases, path);
            let cs_size = *frame_sizes.get(c).unwrap_or(&0);
            b = b.max(cb + cs_size);
        }
    }
    path.pop();
    bases.insert(name.to_string(), b);
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use dampfr_frontend::source::SourcePos;
    use dampfr_mir::mir::{BlockId, Function, Instr, MType, Op};

    fn pos() -> SourcePos {
        SourcePos::new(std::sync::Arc::new("t.c".to_string()), 1, 1)
    }

    fn build(m: &Module) -> ModuleLayout {
        let ranges: Vec<Ranges> = m.functions.iter().map(Ranges::analyze).collect();
        ModuleLayout::build(m, &ranges)
    }

    fn fresh_fn(name: &str) -> Function {
        let mut f = Function::new(name.to_string(), MType::Void, Some(pos()));
        f.new_block(Some("entry"));
        f
    }

    #[test]
    fn leaf_has_base_zero() {
        let f = fresh_fn("leaf");
        let mut m = Module::default();
        m.push_function(f);
        let ml = build(&m);
        assert_eq!(ml.bases.get("leaf"), Some(&0));
        assert!(!ml.callees.contains_key("leaf"));
    }

    #[test]
    fn caller_base_is_callee_frame_size() {
        // leaf with one slot of 4 bytes → frame_size 4; caller calls leaf → base(caller) = 4.
        let mut leaf = fresh_fn("leaf");
        leaf.add_slot("s0".into(), 4);
        let mut caller = fresh_fn("caller");
        caller.add(BlockId(0), Instr {
            op: Op::Call { callee: "leaf".into() }, ty: MType::Void,
            ops: vec![], pos: pos(), block: Some(BlockId(0)),
        });
        let mut m = Module::default();
        m.push_function(leaf);
        m.push_function(caller);
        let ml = build(&m);
        assert_eq!(ml.bases.get("leaf"), Some(&0));
        assert_eq!(ml.bases.get("caller"), Some(&4));
        assert_eq!(ml.frame_sizes.get("leaf"), Some(&4));
    }

    #[test]
    fn two_callees_pick_max_base() {
        // leaf_a 2 bytes, leaf_b 6 bytes → caller calls both → base(caller) = max(0+2, 0+6) = 6.
        let mut a = fresh_fn("leaf_a");
        a.add_slot("s0".into(), 2);
        let mut b = fresh_fn("leaf_b");
        b.add_slot("s0".into(), 6);
        let mut caller = fresh_fn("caller");
        caller.add(BlockId(0), Instr {
            op: Op::Call { callee: "leaf_a".into() }, ty: MType::Void,
            ops: vec![], pos: pos(), block: Some(BlockId(0)),
        });
        caller.add(BlockId(0), Instr {
            op: Op::Call { callee: "leaf_b".into() }, ty: MType::Void,
            ops: vec![], pos: pos(), block: Some(BlockId(0)),
        });
        let mut m = Module::default();
        m.push_function(a);
        m.push_function(b);
        m.push_function(caller);
        let ml = build(&m);
        assert_eq!(ml.bases.get("caller"), Some(&6));
    }

    #[test]
    fn chain_adds_frames() {
        // a (2b) ← b (4b) ← c; base(c) = base(b) + frame_size(b) = 2 + 4 = 6.
        let mut a = fresh_fn("a");
        a.add_slot("s0".into(), 2);
        let mut b = fresh_fn("b");
        b.add_slot("s0".into(), 4);
        b.add(BlockId(0), Instr {
            op: Op::Call { callee: "a".into() }, ty: MType::Void,
            ops: vec![], pos: pos(), block: Some(BlockId(0)),
        });
        let mut c = fresh_fn("c");
        c.add(BlockId(0), Instr {
            op: Op::Call { callee: "b".into() }, ty: MType::Void,
            ops: vec![], pos: pos(), block: Some(BlockId(0)),
        });
        let mut m = Module::default();
        m.push_function(a);
        m.push_function(b);
        m.push_function(c);
        let ml = build(&m);
        assert_eq!(ml.bases.get("a"), Some(&0));
        assert_eq!(ml.bases.get("b"), Some(&2));
        assert_eq!(ml.bases.get("c"), Some(&6));
    }

    #[test]
    fn callees_dedup_and_order() {
        let mut leaf_a = fresh_fn("leaf_a");
        leaf_a.add_slot("s0".into(), 2);
        let mut leaf_b = fresh_fn("leaf_b");
        leaf_b.add_slot("s0".into(), 2);
        let mut caller = fresh_fn("caller");
        for name in ["leaf_b", "leaf_a", "leaf_b"] {
            caller.add(BlockId(0), Instr {
                op: Op::Call { callee: name.into() }, ty: MType::Void,
                ops: vec![], pos: pos(), block: Some(BlockId(0)),
            });
        }
        let mut m = Module::default();
        m.push_function(leaf_a);
        m.push_function(leaf_b);
        m.push_function(caller);
        let ml = build(&m);
        assert_eq!(ml.callees.get("caller").unwrap(), &vec!["leaf_b".to_string(), "leaf_a".to_string()]);
    }

    #[test]
    fn calls_to_unknown_callee_ignored() {
        // Asm/import callees not in the module are absent from `callees` (and so from the
        // base recursion). base(f) stays 0.
        let mut f = fresh_fn("f");
        f.add(BlockId(0), Instr {
            op: Op::Call { callee: "unknown".into() }, ty: MType::Void,
            ops: vec![], pos: pos(), block: Some(BlockId(0)),
        });
        let mut m = Module::default();
        m.push_function(f);
        let ml = build(&m);
        assert_eq!(ml.bases.get("f"), Some(&0));
        assert!(!ml.callees.contains_key("f"));
    }
}
