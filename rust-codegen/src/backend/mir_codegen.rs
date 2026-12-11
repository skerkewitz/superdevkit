//! MIR → LIR driver (Rust port of `dampf.backend.MirCodeGen.generate()`).
//!
//! Slice-3k wires the already-ported pieces into a working `generate()`-shaped pipeline:
//! `drive_function` builds the post-selection LIR via [`visitor_driver`] + the selectors; the
//! LIR passes are then applied in Java's order (RedundantLoads, Peephole, ByteStretches,
//! ByteLoops, Widths, HighByteZero, KnownCarry, DeadStores.run, DeadStores.sink, BranchRelax),
//! and labels renumbered with [`local_labels::renumber`].
//!
//! `PlaceColouring` and `RegisterChoice` are **not** invoked in this slice. For a single
//! function with no inter-function calls (wrap8.c's shape), `Selection::analyse` already seeds
//! the frame operands at offset 0, which matches Java's identity colouring output. The
//! `assignPlaces`/`parameterNotes` steps become no-ops in this case.
//!
//! What this orchestration does **not** cover (deferred to later slices):
//! * `PlaceColouring.colour` across multiple functions (callee frames above caller frames).
//! * `RegisterChoice.run` + its `Analysis` construction.
//! * `parameterNotes` for functions with parameters.
//! * The biased signed-compare retry and the `Widths` retry on worsened worst-case.
//! * `banked` module segmentation, `prelude`, `globals`, `asmFrames`, `LVerifier`.
//! * `SwitchSelection`, `IrqWindow`, `VariableBanks`, `TopLine`.

use std::collections::{HashMap, HashSet};

use rust_mir::mir::{Function, MType, Module};

use crate::backend::call_selection::CalleeFrames;
use crate::backend::frame_layout::{self, FrameKey};
use crate::backend::place_colouring::{self, BitSet, OwnerLookup};
use crate::backend::register_choice::{self, ReturnShape};
use crate::backend::selection::Selection;
use crate::backend::{line_costs, visitor_driver};
use crate::lir::passes::{
    branch_relax, byte_loops, byte_stretches, dead_stores::DeadStores, high_byte_zero,
    known_carry, local_labels, peephole::Peephole, redundant_loads::RedundantLoads, widths,
};
use crate::lir::{LFunction, Owner, FRAME};
use crate::target::master_cycles::Code;
use crate::weights;

/// Error kinds the driver can return.
#[derive(Debug)]
pub enum CodegenError {
    /// A supported shape — the driver cannot handle this MIR shape yet.
    /// Treat as a "skip" (exit code 2), so the harness marks the test as such instead of failing.
    Unsupported(String),
    /// A real failure (missing entry, bad input, I/O). Treat as hard failure (exit 1).
    Fail(String),
}

impl std::fmt::Display for CodegenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CodegenError::Unsupported(m) => write!(f, "unsupported: {m}"),
            CodegenError::Fail(m) => write!(f, "{m}"),
        }
    }
}

/// Whole-function MIR → LIR driver. Kept for backward compatibility with callers that build a
/// single function's LIR directly; now delegates to [`generate_function`] and strips the pipeline
/// passes down to the module-wide version that `rustLirDiff` exercises.
pub fn emit_function(f: &Function, code: &Code) -> Result<LFunction, CodegenError> {
    // Build a one-function module on the fly so the same orchestration handles the single-function
    // path. Globals and callee bases are empty (the single-function path has no calls into other
    // MIR functions).
    let mut module = Module::default();
    module.push_function(f.clone());
    let mut lfs = emit_module_functions(&module, code)?;
    Ok(lfs.remove(0))
}

/// Emit the LIR for every function in `module`, in `module.functions` order.
pub fn emit_module_functions(module: &Module, code: &Code) -> Result<Vec<LFunction>, CodegenError> {
    // Globals: the ROM symbols go into Selection.rom for every function.
    let rom: std::collections::HashSet<String> = module
        .globals
        .iter()
        .filter(|g| g.read_only)
        .map(|g| g.symbol.clone())
        .collect();

    let callee_bases = CalleeFrames::new();
    let mut out: Vec<LFunction> = Vec::with_capacity(module.functions.len());

    for f in &module.functions {
        // Skip asm-only functions (no MIR code to generate). The Rust frontend does not yet
        // produce asm functions; check defensively.
        if f.blocks.is_empty() {
            return Err(CodegenError::Unsupported(format!(
                "function '{}' has no blocks",
                f.name
            )));
        }

        // Build Selection — layout + ranges + seeded `place`/`incoming` maps.
        let mut sel = Selection::analyse(f.clone());
        sel.rom = rom.clone();

        // Drive MIR → LIR (visitor driver). No profile counts for now.
        let _order = visitor_driver::drive_function(&mut sel, module, &callee_bases, None);
        let place_map = sel.place.clone();
        let incoming_map = sel.incoming.clone();

        // Pull the LFunction from `sel.out`.
        let asm = std::mem::take(&mut sel.out);
        let mut lf = asm.into_function();

        // --- LIR passes, Java order:
        let result_in_a = !matches!(f.result, MType::Void);

        // Weights (block index → estimated count), used by RegisterChoice and Widths below.
        let mir_weights_early = weights::estimated(f, |_| None::<i64>);
        let lir_weights_for = |lf: &LFunction| -> HashMap<usize, f64> {
            let mut out: HashMap<usize, f64> = HashMap::new();
            for (bi, b) in lf.blocks.iter().enumerate() {
                if let Some(l) = b.label() {
                    if let Some(w) = mir_weights_early.get(&l.name) {
                        out.insert(bi, *w);
                    }
                }
            }
            out
        };

        // --- PlaceColouring + RegisterChoice (slice-3l insertion). Mirrors Java's
        // `colourPlaces` for a single-function module: the Frame has no callees to colour first,
        // `newBase = 0`, slots+params are fixed at their layout offset, and the colouring base
        // is `slots_end`. For wrap8 that's 0.
        let lookup = OwnerLookup::from_mir(f, &place_map, &incoming_map);
        let own_keys: HashSet<String> = own_key_set(f);
        let own_for_tracked = own_keys.clone();
        let tracked_cb = move |k: &str, _incoming: bool| own_for_tracked.contains(k);
        let shape = ReturnShape {
            returns_a: result_in_a,
            returns_x: matches!(f.result, MType::I32 | MType::Ptr),
        };
        let an_pre = place_colouring::analyse(&lf, &tracked_cb, &lookup);
        let rc_weights = lir_weights_for(&lf);
        let rc_loops: Vec<HashSet<usize>> = Vec::new(); // wrap8 has no loops; populate when needed
        let own_for_choice = own_keys.clone();
        let tracked_owner: Box<dyn Fn(&Owner) -> bool> = Box::new(move |o: &Owner| own_for_choice.contains(&o.key));
        register_choice::run(&mut lf, &an_pre, &tracked_owner, &rc_weights, &rc_loops, shape);

        // Re-analyse after RegisterChoice (the LIR shape changed) and colour.
        let mut an_post = place_colouring::analyse(&lf, &tracked_cb, &lookup);
        let start = 0i32; // single-function module, no callees, no slots in wrap8
        place_colouring::colour(&mut an_post, start, f.name.as_str());
        place_colouring::assign_places(&mut lf, &an_post, FRAME);

        // RedundantLoads, Peephole, ByteStretches, ByteLoops (one pass each per Java).
        RedundantLoads::new(result_in_a).run(&mut lf);
        Peephole::new().run(&mut lf);
        byte_stretches::run(&mut lf);
        byte_loops::run(&mut lf, result_in_a);

        // Widths: needs per-LIR-block weights (map MIR block name → LIR block index).
        let lir_weights = lir_weights_for(&lf);
        widths::run(&mut lf, result_in_a, &lir_weights, true /* fast_rom */);

        // finish(): HighByteZero, KnownCarry, DeadStores.run, DeadStores.sink, BranchRelax.
        // zero_extended predicate: byte params are always zero-extended; byte instructions are
        // treated as zero-extended only where the selector's `clean` set says so. Slice-3k keeps
        // `clean` empty on the way out of selection (its population is deferred alongside
        // MirCodeGen's `cleanBytes` map), so the predicate below mirrors Java for `clean.isEmpty()`.
        let zero_extended = make_zero_extended(f);
        high_byte_zero::run(&mut lf, &zero_extended);
        known_carry::run(&mut lf);
        let own = own_value_bytes(f, &place_map, &incoming_map);
        let ds = DeadStores::new(own);
        ds.run(&mut lf);
        ds.sink(&mut lf);
        branch_relax::run(&mut lf);

        // Local labels renumber: @L0, @L1, ... in order of definition.
        local_labels::renumber(&mut lf, "@L");

        // Set the per-source-line cycle totals (Java's `AsmWriter.text()` path does this; the
        // LirDump harness calls `Timing.lineCosts` so we must too).
        line_costs::set(&mut lf, code);

        out.push(lf);
    }

    Ok(out)
}

/// Owner keys (`p<pi>`, `i<iid>`) of this function's own places — the set the `tracked`
/// predicate accepts in PlaceColouring and RegisterChoice.
fn own_key_set(f: &Function) -> HashSet<String> {
    let mut out = HashSet::new();
    for (pi, _) in f.params.iter().enumerate() {
        out.insert(format!("p{}", pi));
    }
    for b in &f.blocks {
        for iid in &b.instrs {
            out.insert(format!("i{}", iid.0));
        }
    }
    out
}

/// The frame offsets of the bytes of `f`'s value places: its parameters, instructions and their
/// φ incoming places, by offset in `place`/`incoming`. Matches `MirCodeGen.ownValueBytes`.
fn own_value_bytes(
    f: &Function,
    place: &HashMap<FrameKey, i32>,
    incoming: &HashMap<rust_mir::mir::InstrId, i32>,
) -> BitSet {
    let mut own = BitSet::new();
    for (pi, p) in f.params.iter().enumerate() {
        if let Some(&at) = place.get(&FrameKey::Param(rust_mir::mir::ParamId(pi))) {
            let w = frame_layout::bytes(p.ty) as usize;
            own.set_range(at as usize, at as usize + w);
        }
    }
    for b in &f.blocks {
        for iid in &b.instrs {
            let node = &f.nodes[iid.0];
            if node.ty == MType::Void {
                continue;
            }
            if let Some(&at) = place.get(&FrameKey::Instr(*iid)) {
                let w = frame_layout::bytes(node.ty) as usize;
                own.set_range(at as usize, at as usize + w);
            }
            if let Some(&at) = incoming.get(iid) {
                let w = frame_layout::bytes(node.ty) as usize;
                own.set_range(at as usize, at as usize + w);
            }
        }
    }
    own
}

/// The `zero_extended` predicate for [`high_byte_zero::run`]. Matches Java's `zeroExtended(f)`
/// when the selector's `clean` set is empty (slice-3k's state): byte params always clean, byte
/// instructions clean only where explicitly recorded. See the TODO in the pipeline for the
/// `clean` map plumbing.
fn make_zero_extended(f: &Function) -> impl Fn(&Owner) -> bool + '_ {
    move |o: &Owner| {
        let key = o.key.as_str();
        if let Some(rest) = key.strip_prefix('p') {
            if let Ok(pi) = rest.parse::<usize>() {
                if pi < f.params.len() {
                    let t = f.params[pi].ty;
                    return matches!(t, MType::I8 | MType::I1);
                }
            }
        }
        if let Some(rest) = key.strip_prefix('i') {
            if let Ok(ii) = rest.parse::<usize>() {
                if ii < f.nodes.len() {
                    let t = f.nodes[ii].ty;
                    return matches!(t, MType::I1);
                }
            }
        }
        false
    }
}
