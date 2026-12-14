//! MIR → LIR driver (Rust port of `dampf.backend.MirCodeGen.generate()`).
//!
//! Slice-3k wires the already-ported pieces into a working `generate()`-shaped pipeline:
//! `drive_function` builds the post-selection LIR via [`visitor_driver`] + the selectors; the
//! LIR passes are then applied in Java's order (RedundantLoads, Peephole, ByteStretches,
//! ByteLoops, Widths, HighByteZero, KnownCarry, DeadStores.run, DeadStores.sink, BranchRelax),
//! and labels renumbered with [`local_labels::renumber`].
//!
//! Every function is selected first, with the frame bases `FrameLayout` proposes. Then, callees
//! first (Java's `colourPlaces`), each gets its registers and its places: its frame begins where
//! the highest frame of the functions it calls ends, as the colouring left them. A frame can come
//! out smaller or larger than proposed, so a caller placed on the proposed sizes could overlap it.
//!
//! A function with a signed comparison of 16-bit values is selected twice, with the comparisons by
//! subtraction and in the biased form; the form with the smaller worst case is placed.
//!
//! What this orchestration does **not** cover (deferred to later slices):
//! * `banked` module segmentation, `prelude`, `globals`, `asmFrames`, `LVerifier`.
//! * `SwitchSelection`, `VariableBanks`.

use dampfr_frontend::collections::{HashMap, HashSet};
use std::rc::Rc;

use dampfr_frontend::source::SourcePos;
use dampfr_mir::analysis::Ranges;
use dampfr_mir::context_copies::Contexts;
use dampfr_mir::mir::{BlockId, Function, InstrId, MType, Module, Op, ParamId, SlotId};
use dampfr_mir::pass_limit::PassLimit;

use crate::backend::contexts::{self, Pages};
use crate::backend::frame_layout::{self, FrameKey, FrameLayout};
use crate::backend::mir_prelude;
use crate::backend::module_layout::{CalleeParam, ModuleLayout, PlacedFrames};
use crate::backend::place_colouring::{self, Analysis, BitSet, OwnerLookup, Place, rep};
use crate::backend::register_choice::{self, ReturnShape};
use crate::backend::selection::{Selection, ValueKey};
use crate::backend::module_timing::{self, ModuleTiming};
use crate::backend::timing::{self, Bound};
use crate::backend::{branch_selection, line_costs, visitor_driver};
use crate::codegen::asm_frames;
use crate::lir::passes::{
    branch_relax, byte_loops, byte_stretches, dead_stores::DeadStores, high_byte_zero,
    known_carry, local_labels, peephole::Peephole, redundant_loads::RedundantLoads, widths,
};
use crate::lir::place_check;
use crate::lir::{DirectiveKind, LDirective, LFunction, LItem, Name, Owner};
use crate::snes;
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
    /// The C program is the reason, at this place.
    Program(SourcePos, String),
}

impl std::fmt::Display for CodegenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CodegenError::Unsupported(m) => write!(f, "unsupported: {m}"),
            CodegenError::Fail(m) => write!(f, "{m}"),
            CodegenError::Program(pos, m) => write!(f, "{pos}: error: {m}"),
        }
    }
}

/// What selection made of one function: its code, places not coloured yet.
struct Selected {
    sel: Selection,
    lf: LFunction,
    /// The order of the function's blocks, for the timing.
    order: Vec<BlockId>,
    /// The small-loop bounds the selector recorded, for `timing::of` in the `run_parts` callback.
    loop_bounds: HashMap<String, i64>,
}

/// The code of a module.
pub struct Emitted {
    /// The LIR of every function, in `module.functions` order; `None` for one written in assembly,
    /// which has no code here.
    pub functions: Vec<Option<LFunction>>,
    /// The direct page of each interrupt context.
    pub pages: Pages,
    /// The offsets from `dampf_frame` of the parameters of each C body that dampf's check runs
    /// against an assembly function, by its label.
    pub checked_params: HashMap<String, Vec<i32>>,
    /// How long the functions take.
    pub timing: ModuleTiming,
}

/// Emit the LIR for every function in `module`. The variables in `code.ram_long` are the ones in
/// WRAM's second bank; `contexts` says which functions interrupt handlers reach. `asm`: the best
/// and worst case of each function written in assembly. `limit` counts the applications of the passes
/// on the LIR, in Java's order, and stops them at its limit.
pub fn emit_module_functions(
    module: &Module, code: &Code, contexts: &Contexts, asm: &HashMap<String, Bound>, limit: &PassLimit,
) -> Result<Emitted, CodegenError> {
    let mut module = module.clone();
    let ranges = mir_prelude::run(&mut module);
    emit_placed(&module, &ranges, code, contexts, asm, limit).map(|(code, _)| code)
}

/// The code of a function must not run on into what lies behind it. `unreachable()` is no code, so it
/// cannot be the end, which dampf has no message for.
fn check_end(f: &Function) -> Result<(), CodegenError> {
    let last = f.blocks.last().and_then(|b| b.instrs.last()).map(|id| &f.nodes[id.0]);
    match last {
        Some(i) if matches!(i.op, Op::Unreachable) => Err(CodegenError::Program(i.pos.clone(),
            "unreachable() cannot be the end of a function's code".to_string())),
        _ => Ok(()),
    }
}

/// The frames must fit between the start of `dampf_frame` and the stack.
fn check_frame_total(total: i32) -> Result<(), CodegenError> {
    if total > snes::MAX_FRAME {
        return Err(CodegenError::Fail(format!(
            "the frames need {total} bytes, more than {}", snes::MAX_FRAME)));
    }
    Ok(())
}

/// The LIR of `module` after [`mir_prelude::run`], which gave the functions' `ranges`, and where
/// each function's frame was placed.
fn emit_placed(
    module: &Module,
    ranges: &[Ranges],
    code: &Code,
    contexts: &Contexts,
    asm: &HashMap<String, Bound>,
    limit: &PassLimit,
) -> Result<(Emitted, PlacedFrames), CodegenError> {
    if let Some(f) = module.functions.iter().find(|f| f.blocks.is_empty()) {
        return Err(CodegenError::Unsupported(format!("function '{}' has no blocks", f.name)));
    }
    module.functions.iter().filter(|f| !f.is_asm).try_for_each(check_end)?;

    // Globals: the ROM symbols go into Selection.rom for every function.
    let rom: HashSet<String> = module
        .globals
        .iter()
        .filter(|g| g.read_only)
        .map(|g| g.symbol.clone())
        .collect();

    let module_layout = ModuleLayout::build(module, ranges);
    check_frame_total(module_layout.proposed_total())?;
    contexts::check_calls(module, &module_layout, contexts).map_err(CodegenError::Fail)?;
    let empty = HashMap::default();
    let sources = Rc::new(visitor_driver::SourceLines::default());

    // A function with signed comparisons of 16-bit values in both forms; each selection starts
    // from nothing, so neither sees what the other left.
    let mut selected: Vec<Option<(Selected, Option<Selected>)>> = module
        .functions
        .iter()
        .zip(ranges)
        .map(|(f, ranges)| {
            let arg_in_place = module_layout.arguments_in_place.get(&f.name).unwrap_or(&empty);
            let form = |biased| select(f, ranges, module, &module_layout, arg_in_place, &rom, code, contexts, biased, &sources);
            (!f.is_asm).then(|| (form(false), branch_selection::has_signed_compare(f).then(|| form(true))))
        })
        .collect();

    // The places, on the code: a function's frame lies above the frames of all it calls.
    let mut placed = PlacedFrames::default();
    let callees_first = module_layout.callees_first(module);
    let mut unfinished: Vec<Option<Unfinished>> = module.functions.iter().map(|_| None).collect();
    for &fi in &callees_first {
        let f = &module.functions[fi];
        if f.is_asm {
            placed.place(&f.name, 0, asm_frame_end(f, &module_layout));
            continue;
        }
        let arg_in_place = module_layout.arguments_in_place.get(&f.name).unwrap_or(&empty);
        let (s, biased) = selected[fi].take().expect("each function is placed once");
        unfinished[fi] = Some(place(f, &ranges[fi], s, biased, module, &module_layout, arg_in_place, &mut placed, code, limit)?);
    }
    for (f, u) in module.functions.iter().zip(&mut unfinished) {
        if let Some(u) = u {
            u.passes_before_widths(&f.name, limit);
        }
    }
    let mut bounds = timing::runtime(code.fast_rom);
    bounds.extend(timing::runtime_soft(code.fast_rom));
    bounds.extend(asm.iter().map(|(label, bound)| (label.clone(), *bound)));
    let mut out: Vec<Option<LFunction>> = module.functions.iter().map(|_| None).collect();
    for fi in callees_first {
        out[fi] = unfinished[fi].take().map(|u| u.finish(&module.functions[fi], &ranges[fi], &mut bounds, code, limit));
    }
    let pages = if contexts.handlers.is_empty() {
        check_frame_total(placed.total)?;
        Pages::new()
    } else {
        contexts::place(module, contexts, &placed).map_err(CodegenError::Fail)?
    };
    let checked_params = module.functions.iter().filter(|f| f.check_of.is_some()).map(|f| {
        let offset = |p| module_layout.param_offset(&CalleeParam { callee: f.name.clone(), param: ParamId(p) });
        (f.name.clone(), (0..f.params.len()).map(|p| placed.of(&f.name).base + offset(p)).collect())
    }).collect();
    let timing = module_timing::of(module, ranges, &out, &bounds, contexts, code);
    Ok((Emitted { functions: out, pages, checked_params, timing }, placed))
}

/// The end of the frame of a function written in assembly: a leaf's, so it begins at dampf_frame.
/// Its parameters and locals are where the assembly expects them.
fn asm_frame_end(f: &Function, layouts: &ModuleLayout) -> i32 {
    let layout = &layouts.layouts[&f.name];
    let keys = (0..f.params.len()).map(|k| FrameKey::Param(ParamId(k))).chain([FrameKey::Slot(SlotId(0))]);
    for (key, (symbol, at)) in keys.zip(asm_frames::places(f)) {
        if let Some(offset) = layout.offset.get(&key) {
            assert_eq!(*offset, at, "the place of {symbol}");
        }
    }
    layout.slots_end
}

/// MIR → LIR of one function, with the proposed frame bases. `biased`: signed comparisons of 16-bit
/// values as unsigned ones of `x ^ $8000` and `y ^ $8000`, instead of by subtraction.
#[allow(clippy::too_many_arguments)]
fn select(
    f: &Function,
    ranges: &Ranges,
    module: &Module,
    module_layout: &ModuleLayout,
    arg_in_place: &HashMap<InstrId, CalleeParam>,
    rom: &HashSet<String>,
    code: &Code,
    contexts: &Contexts,
    biased: bool,
    sources: &Rc<visitor_driver::SourceLines>,
) -> Selected {
    // Build Selection — layout + ranges + seeded `place`/`incoming` maps, shifted by this
    // function's frame base so operands print with their absolute frame offset.
    let f_base = module_layout.bases[&f.name];
    let mut sel = Selection::analyse(f.clone(), ranges.clone());
    for v in sel.place.values_mut() { *v += f_base; }
    for v in sel.incoming.values_mut() { *v += f_base; }
    // `argumentsInPlace`: a value computed directly into the callee's parameter place.
    // Override this function's `place[Instr(v)]` to the callee's own parameter slot so the
    // selector emits the store there; `call_selection` then skips the arg copy via its
    // `stored && same` check, matching Java.
    for (&iid, p) in arg_in_place {
        sel.place.insert(FrameKey::Instr(iid), module_layout.proposed_param(p));
    }
    sel.rom = rom.clone();
    let context = contexts.of.get(&f.name).copied();
    sel.abs_frame = contexts::frame_symbol(context);
    sel.interrupt = context.is_some();
    sel.second_bank = code.ram_long.iter().cloned().collect();
    sel.branch_biased = biased;
    sel.sources = sources.clone();

    // Drive MIR → LIR (visitor driver). No profile counts for now.
    let order = visitor_driver::drive_function(&mut sel, module, &module_layout.into_callee_frames(), None);
    let asm = std::mem::take(&mut sel.out);
    let loop_bounds = asm.loop_bounds.iter().map(|(k, &v)| (k.clone(), v as i64)).collect();
    Selected { sel, lf: asm.into_function(), order, loop_bounds }
}

/// Chooses the registers of `f`, gives its places their addresses above the frames of all it calls
/// (Java's `colourPlaces`; the callees must be in `placed`, `f` is added to it) and runs the LIR
/// passes. `biased`: `f` with its signed comparisons in the biased form, taken instead where the
/// form by subtraction would make the worst case larger. `bounds`: the best and worst case of the
/// runtime's routines and of every function finished so far, `f`'s callees among them; `f`'s are
/// added.
#[allow(clippy::too_many_arguments)]
fn place(
    f: &Function,
    ranges: &Ranges,
    selected: Selected,
    biased: Option<Selected>,
    module: &Module,
    module_layout: &ModuleLayout,
    arg_in_place: &HashMap<InstrId, CalleeParam>,
    placed: &mut PlacedFrames,
    code: &Code,
    limit: &PassLimit,
) -> Result<Unfinished, CodegenError> {
    let Selected { sel, mut lf, order, mut loop_bounds } = selected;
    let layout = &module_layout.layouts[&f.name];
    let base = placed.base_above_callees(&f.name, module_layout);

    // --- LIR passes, Java order:
    let result_in_a = !matches!(f.result, MType::Void);

    // Weights by MIR block name: 8 to the power of the loop depth for the whole choice of
    // registers, the estimate for the parts of loops and for Widths (as in Java).
    let depth_weights = weights::of(f, |_| None::<i64>);
    let mir_weights_early = weights::estimated(f, |_| None::<i64>);

    // --- RegisterChoice + PlaceColouring, as Java's `colourPlaces`: parameters and slots are
    // fixed at their layout offset from `base`, the callees' parameters in the callees' placed
    // frames, and the colouring starts after `slots_end`.
    let lookup = OwnerLookup::from_mir(f, layout, base)
        .with_callee_params(f, module, module_layout, placed)
        .with_arguments_in_place(arg_in_place, module_layout, placed);
    let own_keys: HashSet<Name> = own_key_set(f);
    let own_for_tracked = own_keys.clone();
    let tracked_cb = move |k: Name, _incoming: bool| own_for_tracked.contains(&k);
    let shape = ReturnShape {
        returns_a: result_in_a,
        returns_x: matches!(f.result, MType::I32 | MType::Ptr),
    };
    let analyse = |lf: &LFunction| place_colouring::analyse(lf, &tracked_cb, &lookup);
    let own_for_choice = own_keys.clone();
    let tracked_owner: Box<dyn Fn(&Owner) -> bool> = Box::new(move |o: &Owner| own_for_choice.contains(&o.key));

    // --- Second RegisterChoice phase: `run_parts` (Java's `runParts`). A tracked group may
    // take X or Y for the part of a loop that leaves the register alone, loaded on entry
    // and stored on exit. Weights are per-block estimates (`Weights.estimated`) so the
    // fractional loop-run counts match Java. Each applied part plan is judged against the
    // worst-case cycles of the whole finished code (`finished_worst` below): a plan that
    // grows the worst case is reverted. Matches Java `MirCodeGen.chooseRegisters` lines
    // 777-790, with the `finishedWorst` callback that re-colours and re-runs the LIR passes
    // on a cloned function before calling `timing::of`.
    let start = base + layout.slots_end;
    let callees = module_layout.callees.get(&f.name).map_or(&[][..], Vec::as_slice);
    let zero_extended = zero_extended_keys(f, module, callees, &sel.clean);
    let zero_extended_fn = |o: &Owner| zero_extended.contains(&o.key);
    let code_model = code.clone();
    let fn_name_for_err = f.name.clone();
    let finished_worst = |snapshot: &LFunction, loop_bounds: &HashMap<String, i64>| -> i64 {
        finished_worst(
            snapshot,
            f,
            &order,
            ranges,
            loop_bounds,
            &code_model,
            &tracked_cb,
            &lookup,
            start,
            result_in_a,
            &zero_extended_fn,
            arg_in_place,
            &fn_name_for_err,
            &mir_weights_early,
            &sel.abs_frame,
        )
    };
    let choose_registers = |lf: &mut LFunction, loop_bounds: &HashMap<String, i64>| {
        let weights = lir_weights(lf, &depth_weights);
        let loops = lir_loops_for(f, lf);
        register_choice::run(lf, &analyse, &tracked_owner, &weights, &loops, shape, limit);
        // (the first phase cut the code into new blocks)
        let weights = lir_weights(lf, &mir_weights_early);
        let loops = lir_loops_for(f, lf);
        let worst = |lf: &LFunction| finished_worst(lf, loop_bounds);
        register_choice::run_parts(lf, &analyse, &tracked_owner, &weights, Some(&worst), &loops, shape, limit);
    };
    // The places are checked twice: before a register can take one, and with their addresses.
    let is_own = |o: &Owner| own_keys.contains(&o.key);
    let is_parameter = |o: &Owner| o.key.starts_with('p');
    let check_written = |lf: &LFunction| report(f, place_check::written(lf, &is_own, &is_parameter));
    check_written(&lf)?;
    choose_registers(&mut lf, &loop_bounds);
    if let Some(mut biased) = biased {
        // Each form with the registers chosen for it. Equal worst cases, two unbounded ones too,
        // keep the form by subtraction. (`order` and `sel` serve both: the block order and what
        // is read of `sel` below do not depend on the form. The loop bounds do, their labels are
        // the selection's.)
        check_written(&biased.lf)?;
        choose_registers(&mut biased.lf, &biased.loop_bounds);
        if finished_worst(&biased.lf, &biased.loop_bounds) < finished_worst(&lf, &loop_bounds) {
            lf = biased.lf;
            loop_bounds = biased.loop_bounds;
        }
    }

    // Re-analyse after RegisterChoice (the LIR shape changed) and colour.
    let mut an_post = place_colouring::analyse_limited(&lf, &tracked_cb, &lookup, limit);
    // colour() places coloured groups starting at `base(f) + slots_end(f)` — above this
    // function's params and locals, matching Java's `newBase + l.slotsEnd`.
    let at = place_colouring::colour(&mut an_post, start, f.name.as_str());
    placed.place(&f.name, base, frame_end(start, &at, &an_post, &lookup, &own_keys));

    // Parameter notes: one `; parameter <type> <name> at <place>` line at the start of
    // every function, matching Java's `MirCodeGen.parameterNotes`.
    prepend_parameter_notes(&mut lf, f, &sel, layout, base);
    place_colouring::assign_places(&mut lf, &an_post, &sel.abs_frame);
    report(f, place_check::check(&lf, &is_own, &is_parameter))?;
    lf.drop_marks();

    // Own-byte set from the post-colouring addresses (Java's `ownValueBytes` reads from
    // `placeAt`, which is kept up-to-date through `colourPlaces`). Using the pre-colouring
    // offsets here would leave `sta` to a coalesced high word's final slot invisible to
    // `DeadStores` because the slot's offset in `own` would be the pre-colouring one.
    let own_bits = own_value_bytes(f, &an_post, arg_in_place);

    Ok(Unfinished { lf, order, loop_bounds, abs_frame: sel.abs_frame, zero_extended, own_bits, weights: mir_weights_early, result_in_a })
}

/// A function's code with its registers chosen and its places at their addresses: what is left are
/// the passes on the LIR.
struct Unfinished {
    lf: LFunction,
    order: Vec<BlockId>,
    loop_bounds: HashMap<String, i64>,
    abs_frame: String,
    /// The owners whose high byte is 0.
    zero_extended: HashSet<Name>,
    own_bits: BitSet,
    /// The estimated weights of the MIR blocks.
    weights: HashMap<String, f64>,
    result_in_a: bool,
}

impl Unfinished {
    fn passes_before_widths(&mut self, function: &str, limit: &PassLimit) {
        let lf = &mut self.lf;
        limit.apply("RedundantLoads", function, || RedundantLoads::new(self.result_in_a).run(lf) > 0);
        limit.apply("Peephole", function, || Peephole::with_absolute_frame(&self.abs_frame).run(lf) > 0);
        limit.apply("ByteStretches", function, || byte_stretches::run(lf) > 0);
        limit.apply("ByteLoops", function, || byte_loops::run(lf, self.result_in_a) > 0);
    }

    /// The widths and the passes after them. `bounds`: the best and worst case of the runtime's
    /// routines and of every function finished so far, `f`'s callees among them; `f`'s are added.
    fn finish(
        self, f: &Function, ranges: &Ranges, bounds: &mut HashMap<String, Bound>, code: &Code, limit: &PassLimit,
    ) -> LFunction {
        let Unfinished { mut lf, order, loop_bounds, zero_extended, own_bits, weights, result_in_a, .. } = self;
        // Widths: needs per-LIR-block weights (map MIR block name → LIR block index).
        let widths_weights = lir_weights(&lf, &weights);
        let mut without = lf.clone();
        let changed = limit.apply("Widths", &f.name, || widths::run(&mut lf, result_in_a, &widths_weights, code.fast_rom) > 0);

        // Java's `finish`: the passes after the widths, then the branches' forms.
        let ds = DeadStores::new(own_bits);
        let zero_extended = |o: &Owner| zero_extended.contains(&o.key);
        let finish = |lf: &mut LFunction, limit: &PassLimit| {
            after_widths(lf, &zero_extended, &ds, limit, &f.name);
            branch_relax::run(lf);
        };
        let bound = |lf: &LFunction, loop_bounds: &HashMap<String, i64>| {
            timing::of(f, lf, loop_bounds, &order, ranges, code, &|callee| {
                module_timing::bound_of(bounds, callee)
            })
        };
        finish(&mut lf, limit);
        if changed {
            // where the widths make the function's worst case, with its calls, larger, it keeps its
            // switches as they were (ADR-6FXZQXQB)
            finish(&mut without, &PassLimit::none());
            let worst = |lf: &LFunction| worst_or_max(|| bound(lf, &loop_bounds));
            if worst(&lf) > worst(&without) {
                lf = without;
            }
        }

        // Local labels renumber: @L0, @L1, ... in order of definition.
        let renamed = local_labels::renumber(&mut lf, "@L");
        let loop_bounds = loop_bounds.into_iter()
            .map(|(label, rounds)| (renamed.get(&label).cloned().unwrap_or(label), rounds))
            .collect();
        let own_bound = bound(&lf, &loop_bounds);
        bounds.insert(f.name.clone(), own_bound);

        // Set the per-source-line cycle totals (Java's `AsmWriter.text()` path does this; the
        // LirDump harness calls `Timing.lineCosts` so we must too).
        line_costs::set(&mut lf, code);
        lf
    }
}

/// What [`place_check`] found in `function` (five problems at most) as an error: a bug of the
/// selection, the marks or the colouring, whose code would compute wrong values. C can reach it
/// (`*(uint8_t *)w` with a 16-bit `w`, Java fault j), so the error has the function's place.
fn report(f: &Function, problems: Vec<String>) -> Result<(), CodegenError> {
    if problems.is_empty() {
        return Ok(());
    }
    let message = format!("the frame places of {} are wrong: {}", f.name, problems[..problems.len().min(5)].join("; "));
    Err(match &f.pos {
        Some(pos) => CodegenError::Program(pos.clone(), message),
        None => CodegenError::Fail(message),
    })
}

/// The end of a function's frame whose coloured places begin at `start`: after the highest of its
/// own places the code names. A value computed in a callee's parameter lies in the callee's frame
/// and does not count.
fn frame_end(
    start: i32,
    at: &HashMap<Place, i32>,
    an: &Analysis,
    lookup: &OwnerLookup,
    own_keys: &HashSet<Name>,
) -> i32 {
    at.iter()
        .map(|(p, a)| (an.place_info.get(*p).expect("an analysed place"), a))
        .filter(|(named, _)| own_keys.contains(&named.0) && !lookup.external.contains(named))
        .map(|(named, a)| a + lookup.bytes[&named])
        .fold(start, i32::max)
}

/// The weight of each LIR block from the MIR blocks' weights by name: a block weighs what the last
/// MIR block label in or above it does. Matches Java's `Weights.of(LFunction, Map)`.
fn lir_weights(lf: &LFunction, by_name: &HashMap<String, f64>) -> HashMap<usize, f64> {
    let mut current = 1.0;
    let mut out = HashMap::default();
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
    let mut under: HashMap<String, Vec<usize>> = HashMap::default();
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
    for lp in dampfr_mir::loops::find(f) {
        let mut set: HashSet<usize> = HashSet::default();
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
fn own_key_set(f: &Function) -> HashSet<Name> {
    let mut out = HashSet::default();
    for (pi, _) in f.params.iter().enumerate() {
        out.insert(format!("p{}", pi).into());
    }
    for b in &f.blocks {
        for iid in &b.instrs {
            out.insert(format!("i{}", iid.0).into());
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
    argument_of: &HashMap<InstrId, CalleeParam>,
) -> BitSet {
    let mut own = BitSet::new();
    let addr_of = |key: &str, incoming: bool| -> Option<i32> {
        let p = an.place_info.find(key.into(), incoming)?;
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

/// The owner keys of the places whose high byte is 0, for [`high_byte_zero::run`]: those of truth
/// values (always masked), of byte parameters, `f`'s own and its callees' (clean by convention),
/// and of the bytes the selection keeps clean. Not of every byte: one that only byte-wise code
/// reads keeps whatever high byte its code left, such as the truncation of a 16-bit shift.
/// Java: `MirCodeGen.zeroExtended`.
fn zero_extended_keys(f: &Function, module: &Module, callees: &[String], clean: &HashSet<ValueKey>) -> HashSet<Name> {
    let byte = |t: MType| matches!(t, MType::I8 | MType::I1);
    let mut out = HashSet::default();
    for (pi, _) in f.params.iter().enumerate().filter(|(_, p)| byte(p.ty)) {
        out.insert(format!("p{pi}").into());
    }
    for iid in f.blocks.iter().flat_map(|b| &b.instrs) {
        let ty = f.nodes[iid.0].ty;
        if ty == MType::I1 || ty == MType::I8 && clean.contains(&ValueKey::Instr(*iid)) {
            out.insert(format!("i{}", iid.0).into());
        }
    }
    for c in callees {
        let params = &module.function(c).expect("a callee of the call graph has MIR").params;
        for (pi, _) in params.iter().enumerate().filter(|(_, p)| byte(p.ty)) {
            out.insert(format!("c_{c}_p{pi}").into());
        }
    }
    out
}

/// Prepend one `; parameter <ty> %<name> at <place>` directive per parameter of `f`.
///
/// Matches Java's `MirCodeGen.parameterNotes` (prepended before `assignPlaces` runs): `base` is
/// where the colouring placed `f`'s frame.
fn prepend_parameter_notes(lf: &mut LFunction, f: &Function, sel: &Selection, layout: &FrameLayout, base: i32) {
    if f.params.is_empty() {
        return;
    }
    let mut notes: Vec<LItem> = Vec::with_capacity(f.params.len());
    for (pi, p) in f.params.iter().enumerate() {
        let off = base + *layout
            .offset
            .get(&FrameKey::Param(ParamId(pi)))
            .unwrap_or_else(|| panic!("no place for parameter {} of {}", p.name, f.name));
        let text = sel.at(off).text();
        let line = format!("{:36}; parameter {} %{} at {}", "", p.ty, p.name, text);
        notes.push(LItem::directive(LDirective {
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

/// The passes after the widths, except for the branches' forms: what is known of A's high byte and
/// of the carry, dead and sunk stores.
fn after_widths(
    lf: &mut LFunction, zero_extended: &impl Fn(&Owner) -> bool, stores: &DeadStores, limit: &PassLimit, function: &str,
) {
    limit.apply("HighByteZero", function, || high_byte_zero::run(lf, zero_extended) > 0);
    limit.apply("KnownCarry", function, || known_carry::run(lf) > 0);
    limit.apply("DeadStores", function, || stores.run(lf) > 0);
    limit.apply("SinkStores", function, || stores.sink(lf) > 0);
}

/// The worst case `bound` gives, `i64::MAX` where there is none or it panics (Java:
/// `catch (RuntimeException e) { return Long.MAX_VALUE; }`).
fn worst_or_max(bound: impl FnOnce() -> Bound) -> i64 {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(bound)) {
        Ok(b) if b.bounded() => b.worst,
        _ => i64::MAX,
    }
}

/// The worst case of `f` in master cycles with the code of `snapshot` finished as the pipeline
/// finishes it (places coloured, LIR passes applied), calls counted as zero cycles. Returns
/// `i64::MAX` where the function has no bounded worst case or a pass panics — matches Java's
/// `MirCodeGen.worstOf` that uses `Long.MAX_VALUE` as "unbounded" so comparisons treat any
/// bounded code as better.
///
/// Mirrors `dampf.backend.MirCodeGen.finishedWorst`.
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
    argument_of: &HashMap<InstrId, CalleeParam>,
    fn_name: &str,
    mir_weights_early: &HashMap<String, f64>,
    abs_frame: &str,
) -> i64
where
    T: Fn(Name, bool) -> bool + std::panic::RefUnwindSafe,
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
            abs_frame,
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
    argument_of: &HashMap<InstrId, CalleeParam>,
    fn_name: &str,
    mir_weights_early: &HashMap<String, f64>,
    abs_frame: &str,
) -> i64
where
    T: Fn(Name, bool) -> bool,
    Z: Fn(&Owner) -> bool,
{
    // Work on a clone so the live LFunction keeps its uncoloured shape (Java saves/restores
    // placeAt and absFrame around this; we need the clone because `assign_places` mutates `lf`).
    let mut code_lf = snapshot.clone();

    // PlaceColouring.colour on a fresh analysis.
    let mut an = place_colouring::analyse(&code_lf, tracked_cb, lookup);
    place_colouring::colour(&mut an, start, fn_name);
    place_colouring::assign_places(&mut code_lf, &an, abs_frame);
    code_lf.drop_marks();

    // Own-byte set from the post-colouring analysis (see the main pipeline's comment).
    let own_bits = own_value_bytes(f, &an, argument_of);

    // Pre-widths passes.
    RedundantLoads::new(result_in_a).run(&mut code_lf);
    Peephole::with_absolute_frame(abs_frame).run(&mut code_lf);
    byte_stretches::run(&mut code_lf);
    byte_loops::run(&mut code_lf, result_in_a);

    // Widths, then finish() without BranchRelax. Where Widths changed the code, the smaller of the
    // two worst cases counts: the function keeps its switches where Widths would make it larger.
    let mut without = code_lf.clone();
    let widths_weights = lir_weights(&code_lf, mir_weights_early);
    let changed = widths::run(&mut code_lf, result_in_a, &widths_weights, code.fast_rom) > 0;
    let ds = DeadStores::new(own_bits);
    let worst_of = |lf: &mut LFunction| -> i64 {
        after_widths(lf, zero_extended_fn, &ds, &PassLimit::none(), fn_name);
        // every callee counts as zero cycles (Java's `callee -> new Timing.Bound(0, 0)`)
        let bound: Bound = timing::of(f, lf, loop_bounds, order, ranges, code, &|_| Bound::zero());
        if bound.bounded() { bound.worst } else { i64::MAX }
    };
    let worst = worst_of(&mut code_lf);
    if changed { worst.min(worst_of(&mut without)) } else { worst }
}

#[cfg(test)]
mod tests;
