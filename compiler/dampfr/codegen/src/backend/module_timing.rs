//! How long the functions of a module take, for the timing report and the checks that go with it. Port
//! of what `dampf.backend.MirCodeGen` hands out after `generate`: `timing`, `topLines`, `contextTiming`,
//! `irqWindows` and `unboundedWhy`.

use dampfr_frontend::collections::HashMap;
use std::collections::BTreeMap;

use dampfr_frontend::ast::Interrupt;
use dampfr_frontend::source::SourcePos;
use dampfr_mir::analysis::{CountedLoops, Ranges};
use dampfr_mir::context_copies::Contexts;
use dampfr_mir::mir::{Function, Module, Op};

use crate::backend::irq_window::{IrqWindow, Window};
use crate::backend::timing::{self, Bound, UNBOUNDED};
use crate::backend::top_lines::{self, TopLine};
use crate::lir::LFunction;
use crate::target::master_cycles::Code;

/// The kit's wait for the horizontal blank in the game's IRQ (sdevkit/irq.h).
const IRQ_WAIT: &str = "_sdevkit_irq_wait_hblank";
/// So many C lines of each function are in the report.
const TOP_LINES: usize = 3;

/// All by label.
#[derive(Clone, Debug, Default)]
pub struct ModuleTiming {
    /// The best and worst case of every function, of the runtime's routines and, as `dampf_irq`, of
    /// each interrupt from the moment it is taken to the end of its RTI.
    pub bounds: BTreeMap<String, Bound>,
    /// The C lines that cost most in each function that has code from C.
    pub top_lines: BTreeMap<String, Vec<TopLine>>,
    /// Why a function has no worst case: the first loop in it without a bound ("loop at file:line"),
    /// else the first call of a function without one ("calls f").
    pub unbounded_why: BTreeMap<String, String>,
    /// What the IRQ handler does after its wait for the horizontal blank, if there is one.
    pub irq_window: Option<(String, Window)>,
}

/// The bound of `label`; none for a function nobody knows.
pub fn bound_of(bounds: &HashMap<String, Bound>, label: &str) -> Bound {
    bounds.get(label).copied().unwrap_or(Bound::new(0, UNBOUNDED))
}

/// `module`, its functions' `ranges` and their finished `code` (`None` for one written in assembly), with
/// the `bounds` of all of them and of the runtime's routines.
pub fn of(
    module: &Module, ranges: &[Ranges], code: &[Option<LFunction>], bounds: &HashMap<String, Bound>, contexts: &Contexts,
    speeds: &Code,
) -> ModuleTiming {
    let mut out = ModuleTiming::default();
    // (the C body that an assembly function is checked against is not in the ROM)
    for ((f, ranges), code) in module.functions.iter().zip(ranges).zip(code).filter(|((f, _), _)| f.check_of.is_none()) {
        let bound = bound_of(bounds, &f.name);
        out.bounds.insert(f.name.clone(), bound);
        let Some(code) = code else { continue };
        out.top_lines.insert(f.name.clone(), top_lines::of(f, code, ranges, TOP_LINES));
        if !bound.bounded() {
            out.unbounded_why.insert(f.name.clone(), unbounded_why(f, ranges, bounds));
        }
    }
    out.bounds.extend(timing::runtime(speeds.fast_rom));
    if !contexts.handlers.is_empty() {
        out.bounds.extend(timing::runtime_soft(speeds.fast_rom));
    }
    for (interrupt, label) in &contexts.handlers {
        let stub = timing::interrupt_stub(*interrupt, speeds.fast_rom);
        out.bounds.insert(format!("dampf_{}", interrupt.key()), Bound::new(stub, stub).plus(bound_of(bounds, label)));
    }
    if let Some(label) = contexts.handlers.get(&Interrupt::IRQ) {
        let by_label: HashMap<&str, &LFunction> = module.functions.iter().zip(code)
            .filter_map(|(f, code)| Some((f.name.as_str(), code.as_ref()?))).collect();
        let code_of = |label: &str| by_label.get(label).copied();
        let bound = |label: &str| bound_of(bounds, label);
        if let Some(handler) = code_of(label) {
            out.irq_window = Some((label.clone(), IrqWindow::new(speeds, IRQ_WAIT, &code_of, &bound).of(handler)));
        }
    }
    out
}

fn unbounded_why(f: &Function, ranges: &Ranges, bounds: &HashMap<String, Bound>) -> String {
    let mut first: Option<&SourcePos> = None;
    for l in CountedLoops::find(f) {
        if timing::head_runs(&l, ranges, f) < UNBOUNDED {
            continue;
        }
        let at = f.terminator(l.head()).map(|t| &f.nodes[t.0].pos);
        if at.is_some_and(|at| first.is_none_or(|first| at.line < first.line)) {
            first = at;
        }
    }
    if let Some(at) = first {
        return format!("loop at {}:{}", at.file.rsplit('/').next().unwrap_or_default(), at.line);
    }
    f.blocks.iter().flat_map(|b| &b.instrs)
        .find_map(|i| match &f.nodes[i.0].op {
            Op::Call { callee } if !bound_of(bounds, callee).bounded() => Some(format!("calls {callee}")),
            _ => None,
        })
        .unwrap_or_else(|| "a loop without a bound".to_string())
}
