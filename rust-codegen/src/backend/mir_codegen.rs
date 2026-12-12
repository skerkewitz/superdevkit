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

use rust_mir::analysis::Ranges;
use rust_mir::mir::{BlockId, Function, MType, Module};

use crate::backend::frame_layout::{self, FrameKey};
use crate::backend::module_layout::ModuleLayout;
use crate::backend::place_colouring::{self, Analysis, BitSet, OwnerLookup, Place, PlaceKey, rep};
use crate::backend::register_choice::{self, ReturnShape};
use crate::backend::selection::Selection;
use crate::backend::timing::{self, Bound, UNBOUNDED as TIMING_UNBOUNDED};
use crate::backend::{line_costs, visitor_driver};
use crate::lir::passes::{
    branch_relax, byte_loops, byte_stretches, dead_stores::DeadStores, high_byte_zero,
    known_carry, local_labels, peephole::Peephole, redundant_loads::RedundantLoads, widths,
};
use crate::lir::{DirectiveKind, LDirective, LFunction, LItem, Owner, FRAME};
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

    // Module-level call graph + per-function base: callees first, caller's frame sits above
    // the highest callee's frame. `callee_bases` names every MIR function's base for
    // `call_selection` to pick up, independent of the order Rust iterates `module.functions`.
    let module_layout = ModuleLayout::build(module);
    let callee_bases = module_layout.into_callee_frames();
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

        let f_base = *module_layout.bases.get(&f.name).unwrap_or(&0);

        // Build Selection — layout + ranges + seeded `place`/`incoming` maps, shifted by this
        // function's frame base so operands print with their absolute frame offset.
        let mut sel = Selection::analyse(f.clone());
        if f_base != 0 {
            for v in sel.place.values_mut() { *v += f_base; }
            for v in sel.incoming.values_mut() { *v += f_base; }
        }
        // `argumentsInPlace`: a value computed directly into the callee's parameter place.
        // Override this function's `place[Instr(v)]` to the callee's own parameter slot so the
        // selector emits the store there; `call_selection` then skips the arg copy via its
        // `stored && same` check, matching Java.
        let empty = HashMap::new();
        let arg_in_place = module_layout
            .arguments_in_place
            .get(&f.name)
            .unwrap_or(&empty);
        for (&iid, &abs) in arg_in_place {
            sel.place.insert(FrameKey::Instr(iid), abs);
        }
        sel.rom = rom.clone();

        // Drive MIR → LIR (visitor driver). No profile counts for now.
        let order: Vec<BlockId> = visitor_driver::drive_function(&mut sel, module, &callee_bases, None);
        let place_map = sel.place.clone();
        let incoming_map = sel.incoming.clone();

        // Pull the LFunction from `sel.out`, preserving the small-loop bounds the selector
        // recorded (needed by `timing::of` inside the `run_parts` worst-case callback).
        let asm = std::mem::take(&mut sel.out);
        let loop_bounds: HashMap<String, i64> = asm.loop_bounds.iter()
            .map(|(k, &v)| (k.clone(), v as i64)).collect();
        let mut lf = asm.into_function();

        // Value ranges for `timing::of` (counted-loops oracle).
        let ranges = Ranges::analyze(f);

        // Parameter notes: one `; parameter <type> <name> at <place>` line at the start of
        // every function, matching Java's `MirCodeGen.parameterNotes`.
        prepend_parameter_notes(&mut lf, f, &sel);

        // --- LIR passes, Java order:
        let result_in_a = !matches!(f.result, MType::Void);

        // Weights by MIR block name: 8 to the power of the loop depth for the whole choice of
        // registers, the estimate for the parts of loops and for Widths (as in Java).
        let depth_weights = weights::of(f, |_| None::<i64>);
        let mir_weights_early = weights::estimated(f, |_| None::<i64>);

        // --- PlaceColouring + RegisterChoice (slice-3l insertion). Mirrors Java's
        // `colourPlaces` for a single-function module: the Frame has no callees to colour first,
        // `newBase = 0`, slots+params are fixed at their layout offset, and the colouring base
        // is `slots_end`. For wrap8 that's 0.
        let lookup = OwnerLookup::from_mir(f, &place_map, &incoming_map)
            .with_callee_params(f, module, &module_layout)
            .with_arguments_in_place(arg_in_place);
        let own_keys: HashSet<String> = own_key_set(f);
        let own_for_tracked = own_keys.clone();
        let tracked_cb = move |k: &str, _incoming: bool| own_for_tracked.contains(k);
        let shape = ReturnShape {
            returns_a: result_in_a,
            returns_x: matches!(f.result, MType::I32 | MType::Ptr),
        };
        let analyse = |lf: &LFunction| place_colouring::analyse(lf, &tracked_cb, &lookup);
        let rc_weights = lir_weights(&lf, &depth_weights);
        let rc_loops: Vec<HashSet<usize>> = lir_loops_for(f, &lf);
        let own_for_choice = own_keys.clone();
        let tracked_owner: Box<dyn Fn(&Owner) -> bool> = Box::new(move |o: &Owner| own_for_choice.contains(&o.key));
        register_choice::run(&mut lf, &analyse, &tracked_owner, &rc_weights, &rc_loops, shape);

        // --- Second RegisterChoice phase: `run_parts` (Java's `runParts`). A tracked group may
        // take X or Y for the part of a loop that leaves the register alone, loaded on entry
        // and stored on exit. Weights are per-block estimates (`Weights.estimated`) so the
        // fractional loop-run counts match Java. Each applied part plan is judged against the
        // worst-case cycles of the whole finished code (`finished_worst` below): a plan that
        // grows the worst case is reverted. Matches Java `MirCodeGen.chooseRegisters` lines
        // 777-790, with the `finishedWorst` callback that re-colours and re-runs the LIR passes
        // on a cloned function before calling `timing::of`.
        let start = f_base + sel.layout.slots_end;
        let zero_extended_fn = make_zero_extended(f);
        let code_model = code.clone();
        let fn_name_for_err = f.name.clone();
        let finished_worst = |snapshot: &LFunction| -> i64 {
            finished_worst(
                snapshot,
                f,
                &order,
                &ranges,
                &loop_bounds,
                &code_model,
                &tracked_cb,
                &lookup,
                start,
                result_in_a,
                &zero_extended_fn,
                arg_in_place,
                &fn_name_for_err,
                &mir_weights_early,
            )
        };
        // (the first phase cut the code into new blocks)
        let rc_part_weights = lir_weights(&lf, &mir_weights_early);
        let rc_part_loops: Vec<HashSet<usize>> = lir_loops_for(f, &lf);
        register_choice::run_parts(
            &mut lf,
            &analyse,
            &tracked_owner,
            &rc_part_weights,
            Some(&finished_worst),
            &rc_part_loops,
            shape,
        );

        // Re-analyse after RegisterChoice (the LIR shape changed) and colour.
        let mut an_post = analyse(&lf);
        // colour() places coloured groups starting at `base(f) + slots_end(f)` — above this
        // function's params and locals, matching Java's `newBase + l.slotsEnd`.
        place_colouring::colour(&mut an_post, start, f.name.as_str());
        place_colouring::assign_places(&mut lf, &an_post, FRAME);

        // Own-byte set from the post-colouring addresses (Java's `ownValueBytes` reads from
        // `placeAt`, which is kept up-to-date through `colourPlaces`). Using the pre-colouring
        // offsets here would leave `sta` to a coalesced high word's final slot invisible to
        // `DeadStores` because the slot's offset in `own` would be the pre-colouring one.
        let own_bits = own_value_bytes(f, &an_post, arg_in_place);

        // RedundantLoads, Peephole, ByteStretches, ByteLoops (one pass each per Java).
        RedundantLoads::new(result_in_a).run(&mut lf);
        Peephole::new().run(&mut lf);
        byte_stretches::run(&mut lf);
        byte_loops::run(&mut lf, result_in_a);

        // Widths: needs per-LIR-block weights (map MIR block name → LIR block index).
        let widths_weights = lir_weights(&lf, &mir_weights_early);
        widths::run(&mut lf, result_in_a, &widths_weights, true /* fast_rom */);

        // finish(): HighByteZero, KnownCarry, DeadStores.run, DeadStores.sink, BranchRelax.
        // zero_extended predicate: byte params are always zero-extended; byte instructions are
        // treated as zero-extended only where the selector's `clean` set says so. Slice-3k keeps
        // `clean` empty on the way out of selection (its population is deferred alongside
        // MirCodeGen's `cleanBytes` map), so the predicate below mirrors Java for `clean.isEmpty()`.
        high_byte_zero::run(&mut lf, &zero_extended_fn);
        known_carry::run(&mut lf);
        let ds = DeadStores::new(own_bits);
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

/// The weight of each LIR block from the MIR blocks' weights by name: a block weighs what the last
/// MIR block label in or above it does. Matches Java's `Weights.of(LFunction, Map)`.
fn lir_weights(lf: &LFunction, by_name: &HashMap<String, f64>) -> HashMap<usize, f64> {
    let mut current = 1.0;
    let mut out = HashMap::new();
    for (bi, b) in lf.blocks.iter().enumerate() {
        for it in &b.items {
            if let LItem::Label(l) = it {
                if let Some(w) = by_name.get(&l.name) {
                    current = *w;
                }
            }
        }
        out.insert(bi, current);
    }
    out
}

/// The LIR blocks of each natural loop of `f`, as index sets — what [`register_choice::run`]
/// takes as `loops`. Mirrors Java's `Weights.loops`: a LIR block belongs to a loop when the
/// last MIR block label above it names an MIR block in that loop's block set.
fn lir_loops_for(f: &Function, lf: &LFunction) -> Vec<HashSet<usize>> {
    use crate::lir::LItem;
    let mir_names: HashSet<&str> = f.blocks.iter().map(|b| b.name.as_str()).collect();
    let mut under: HashMap<String, Vec<usize>> = HashMap::new();
    let mut current: Option<String> = None;
    for (bi, b) in lf.blocks.iter().enumerate() {
        for it in &b.items {
            if let LItem::Label(l) = it {
                if mir_names.contains(l.name.as_str()) {
                    current = Some(l.name.clone());
                }
            }
        }
        if let Some(name) = &current {
            under.entry(name.clone()).or_default().push(bi);
        }
    }
    let mut out: Vec<HashSet<usize>> = Vec::new();
    for lp in rust_mir::loops::find(f) {
        let mut set: HashSet<usize> = HashSet::new();
        for bid in &lp.blocks {
            let name = &f.blocks[bid.0].name;
            if let Some(ixs) = under.get(name) {
                for &i in ixs {
                    set.insert(i);
                }
            }
        }
        out.push(set);
    }
    out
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

/// The frame offsets of the bytes of `f`'s value places after colouring: its parameters,
/// instructions and their φ incoming places. Matches `MirCodeGen.ownValueBytes`, which reads
/// from `placeAt` — the post-colouring map — so a sta to a high word whose final slot was
/// moved by coalescing still appears as an own write. Instructions whose value lives in a
/// callee's parameter slot (`argumentOf`) are excluded — a dead-store pass that saw them as
/// own would wrongly delete the writes a call relies on.
fn own_value_bytes(
    f: &Function,
    an: &Analysis,
    argument_of: &HashMap<rust_mir::mir::InstrId, i32>,
) -> BitSet {
    let mut own = BitSet::new();
    let addr_of = |key: &str, incoming: bool| -> Option<i32> {
        let pk = an
            .place_info
            .iter()
            .position(|(k, i)| k == key && *i == incoming)?;
        let p = Place { key: PlaceKey(pk), incoming };
        let gi = *an.group_of.get(&p)?;
        let at = an.groups[rep(&an.groups, gi)].at;
        if at < 0 { None } else { Some(at) }
    };
    for (pi, p) in f.params.iter().enumerate() {
        let key = format!("p{}", pi);
        if let Some(at) = addr_of(&key, false) {
            let w = frame_layout::bytes(p.ty) as usize;
            own.set_range(at as usize, at as usize + w);
        }
    }
    for b in &f.blocks {
        for iid in &b.instrs {
            let node = &f.nodes[iid.0];
            if node.ty == MType::Void { continue; }
            if argument_of.contains_key(iid) { continue; }
            let key = format!("i{}", iid.0);
            for incoming in [false, true] {
                if let Some(at) = addr_of(&key, incoming) {
                    let w = frame_layout::bytes(node.ty) as usize;
                    own.set_range(at as usize, at as usize + w);
                }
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

/// Prepend one `; parameter <ty> %<name> at <place>` directive per parameter of `f`.
///
/// Matches Java's `MirCodeGen.parameterNotes` (prepended before `assignPlaces` runs). Rust's
/// Selection already shifts `place[Param(…)]` by `base(f)` in [`emit_module_functions`]; the
/// note therefore reads the absolute frame address Java prints.
fn prepend_parameter_notes(lf: &mut LFunction, f: &Function, sel: &Selection) {
    if f.params.is_empty() {
        return;
    }
    let mut notes: Vec<LItem> = Vec::with_capacity(f.params.len());
    for (pi, p) in f.params.iter().enumerate() {
        let off = *sel
            .place
            .get(&frame_layout::FrameKey::Param(rust_mir::mir::ParamId(pi)))
            .unwrap_or_else(|| panic!("no place for parameter {} of {}", p.name, f.name));
        let text = sel.at(off).text();
        let line = format!("{:36}; parameter {} %{} at {}", "", p.ty, p.name, text);
        notes.push(LItem::Directive(LDirective {
            kind: DirectiveKind::Note,
            label: None,
            args: Vec::new(),
            comment: Some(format!("parameter {} %{} at {}", p.ty, p.name, text)),
            text: line,
        }));
    }
    let items = lf.items();
    let mut new_items: Vec<LItem> = notes;
    new_items.extend(items);
    lf.rebuild(new_items);
}

/// The worst case of `f` in master cycles with the code of `snapshot` finished as the pipeline
/// finishes it (places coloured, LIR passes applied), calls counted as zero cycles. Returns
/// `i64::MAX` where the function has no bounded worst case or a pass panics — matches Java's
/// `MirCodeGen.worstOf` that uses `Long.MAX_VALUE` as "unbounded" so comparisons treat any
/// bounded code as better.
///
/// Mirrors `dampf.backend.MirCodeGen.finishedWorst` (without the biased-signed-compare retry).
#[allow(clippy::too_many_arguments)]
fn finished_worst<T, Z>(
    snapshot: &LFunction,
    f: &Function,
    order: &[BlockId],
    ranges: &Ranges,
    loop_bounds: &HashMap<String, i64>,
    code: &Code,
    tracked_cb: &T,
    lookup: &OwnerLookup,
    start: i32,
    result_in_a: bool,
    zero_extended_fn: &Z,
    argument_of: &HashMap<rust_mir::mir::InstrId, i32>,
    fn_name: &str,
    mir_weights_early: &HashMap<String, f64>,
) -> i64
where
    T: Fn(&str, bool) -> bool + std::panic::RefUnwindSafe,
    Z: Fn(&Owner) -> bool + std::panic::RefUnwindSafe,
{
    // Catch panics (Java's `catch (RuntimeException e) { return Long.MAX_VALUE; }` in
    // `MirCodeGen.worstOf` / `finishedWorst`). A pass that panics on the snapshot — e.g.
    // `timing::of` on code that falls through its last block before BranchRelax runs —
    // signals "unbounded" so the undo guard treats the plan as neutral (any bounded result
    // beats it). The payload is dropped on purpose; this is the usual way to translate a
    // panic to a sentinel across an FFI-like boundary.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        finished_worst_inner(
            snapshot,
            f,
            order,
            ranges,
            loop_bounds,
            code,
            tracked_cb,
            lookup,
            start,
            result_in_a,
            zero_extended_fn,
            argument_of,
            fn_name,
            mir_weights_early,
        )
    }));
    result.unwrap_or(i64::MAX)
}

#[allow(clippy::too_many_arguments)]
fn finished_worst_inner<T, Z>(
    snapshot: &LFunction,
    f: &Function,
    order: &[BlockId],
    ranges: &Ranges,
    loop_bounds: &HashMap<String, i64>,
    code: &Code,
    tracked_cb: &T,
    lookup: &OwnerLookup,
    start: i32,
    result_in_a: bool,
    zero_extended_fn: &Z,
    argument_of: &HashMap<rust_mir::mir::InstrId, i32>,
    fn_name: &str,
    mir_weights_early: &HashMap<String, f64>,
) -> i64
where
    T: Fn(&str, bool) -> bool,
    Z: Fn(&Owner) -> bool,
{
    // Work on a clone so the live LFunction keeps its uncoloured shape (Java saves/restores
    // placeAt and absFrame around this; we need the clone because `assign_places` mutates `lf`).
    let mut code_lf = snapshot.clone();

    // PlaceColouring.colour on a fresh analysis.
    let mut an = place_colouring::analyse(&code_lf, tracked_cb, lookup);
    place_colouring::colour(&mut an, start, fn_name);
    place_colouring::assign_places(&mut code_lf, &an, FRAME);

    // Own-byte set from the post-colouring analysis (see the main pipeline's comment).
    let own_bits = own_value_bytes(f, &an, argument_of);

    // Pre-widths passes.
    RedundantLoads::new(result_in_a).run(&mut code_lf);
    Peephole::new().run(&mut code_lf);
    byte_stretches::run(&mut code_lf);
    byte_loops::run(&mut code_lf, result_in_a);

    // Widths, then finish() without BranchRelax. Where Widths changed the code, the smaller of the
    // two worst cases counts: the function keeps its switches where Widths would make it larger.
    let mut without = code_lf.clone();
    let widths_weights = lir_weights(&code_lf, mir_weights_early);
    let changed = widths::run(&mut code_lf, result_in_a, &widths_weights, true) > 0;
    let ds = DeadStores::new(own_bits);
    let worst_of = |lf: &mut LFunction| -> i64 {
        high_byte_zero::run(lf, zero_extended_fn);
        known_carry::run(lf);
        ds.run(lf);
        ds.sink(lf);
        // every callee counts as zero cycles (Java's `callee -> new Timing.Bound(0, 0)`)
        let bound: Bound = timing::of(f, lf, loop_bounds, order, ranges, code, &|_| Bound::zero());
        if bound.worst < TIMING_UNBOUNDED { bound.worst } else { i64::MAX }
    };
    let worst = worst_of(&mut code_lf);
    if changed { worst.min(worst_of(&mut without)) } else { worst }
}
