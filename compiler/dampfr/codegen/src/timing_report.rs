//! The timing report that dampf writes beside the ROM (`.timing.txt`), and the two checks that can
//! refuse a program for its time: DAMPF_BUDGET and the IRQ's window. Port of `writeTiming`,
//! `writeFrameBudget`, `checkBudgets` and `checkIrqWindow` of `dampf.Compiler`.

use dampfr_frontend::collections::{HashMap, HashSet};
use std::fmt::Write;

use dampfr_frontend::ast::{LineHdma, Program, Stmt};
use dampfr_frontend::source::SourcePos;
use dampfr_mir::context_copies::Contexts;
use dampfr_mir::lower::mir_label;

use crate::asm_functions::AsmFunction;
use crate::backend::irq_window::{self, WINDOW};
use crate::backend::module_timing::ModuleTiming;
use crate::backend::timing::{Bound, UNBOUNDED};
use crate::backend::top_lines::TopLine;

/// What the source says about a function's time.
pub struct Limits {
    pub name: String,
    pub label: String,
    /// Where the function is defined.
    pub pos: SourcePos,
    /// The line its body ends on (its closing brace); None without a body.
    pub end_line: Option<u32>,
    /// DAMPF_BUDGET.
    pub budget: Option<i64>,
    /// SDEVKIT_IRQ_HDMA.
    pub irq_hdma: LineHdma,
}

/// The limits of every function of `program`, the copies for the interrupts among them.
pub fn limits(program: &Program) -> Vec<Limits> {
    program.functions.iter().map(|f| Limits {
        name: f.name.clone(),
        label: mir_label(&f.label),
        pos: f.definition_pos.clone(),
        end_line: match &f.body {
            Some(Stmt::Block { end, .. }) => Some(end.line),
            _ => None,
        },
        budget: f.budget,
        irq_hdma: f.irq_hdma,
    }).collect()
}

/// Above this share of its budget, a function gets a warning.
const BUDGET_WARNING: f64 = 0.9;
/// The most master cycles a CPU cycle of dampf's code takes outside the old joypad registers: a budget
/// the worst case exceeds by at most this factor may have been written in CPU cycles.
const OLD_UNIT: i64 = 8;
/// One NTSC frame in master cycles: 262 scanlines of 1,364 each (docs/timing.md).
const FRAME: i64 = 262 * 1364;
/// The CPU is halted for 40 master cycles per scanline for DRAM refresh (docs/timing.md).
const DRAM_REFRESH_PER_FRAME: i64 = 262 * 40;

/// What Java's `%n` writes: the report's rows end with it, its comments (a text block, `\n`) do not.
#[cfg(windows)]
const LINE_END: &str = "\r\n";
#[cfg(not(windows))]
const LINE_END: &str = "\n";

const HEADING: &str = "\
# dampf timing: best and worst case per function in master cycles (a CPU cycle is 6, 8
# or 12 of them by the memory it reaches; a frame has 357,368), from entry to return,
# calls included, interrupts, DMA and DRAM refresh not (docs/timing.md). \"unbounded\":
# a loop without a known bound on the way; the first such loop in the function, or the
# first call of a function without a bound, is named after it. \"never\": the function
# never returns. Under a function, its top C lines by their upper-bound contribution
# to the worst case (cost per visit times the maximum visits of their block, the
# product of enclosing loop rounds): the lines where there is most to save.
";

/// The report: every function's best and worst case, the most expensive first, the IRQ's window and the
/// frame as a whole. `without_code`: the functions inlined at every call.
pub fn text(timing: &ModuleTiming, limits: &[Limits], contexts: &Contexts, asm: &[AsmFunction], without_code: &HashSet<String>) -> String {
    text_ending(timing, limits, contexts, asm, without_code, LINE_END)
}

/// [`text`] with `%n` as `nl`.
fn text_ending(timing: &ModuleTiming, limits: &[Limits], contexts: &Contexts, asm: &[AsmFunction], without_code: &HashSet<String>,
    nl: &str) -> String {
    let row = |out: &mut String, first: &str, second: &str, rest: &str| row(out, first, second, rest, nl);
    let notes = notes(timing, limits, contexts, asm, without_code);
    let mut out = HEADING.to_string();
    row(&mut out, "best", "worst", "function");
    let mut by_worst: Vec<(&String, &Bound)> = timing.bounds.iter().collect();
    by_worst.sort_by_key(|(_, b)| std::cmp::Reverse(b.worst.min(UNBOUNDED)));
    for (label, bound) in by_worst {
        let best = if bound.best < UNBOUNDED { bound.best.to_string() } else { "never".to_string() };
        let note = notes.get(label).map_or(String::new(), |n| format!("   ({n})"));
        row(&mut out, &best, &cycles(bound.worst), &format!("{label}{note}"));
        for l in timing.top_lines.get(label).into_iter().flatten() {
            row(&mut out, "", &l.worst.to_string(), &format!("  {}:{}   {}", l.file, l.line, l.text));
        }
    }
    if let Some((label, window)) = timing.irq_window.as_ref().filter(|(_, w)| w.waits) {
        write!(out, "{nl}# The IRQ's window (ADR-6FRX1GYC, ADR-6FVWK4JE): master cycles from the end of the wait{nl}\
            # for the horizontal blank to the end of the last PPU register write, and the room:{nl}\
            # {WINDOW} less the HDMA the handler declares for its line (SDEVKIT_IRQ_HDMA).{nl}").unwrap();
        let worst = window.worst.map_or("no write".to_string(), cycles);
        row(&mut out, &irq_window::room(hdma(limits, label)).to_string(), &worst, &format!("{label}   (after the wait; room, worst)"));
    }
    frame(&mut out, timing, nl);
    out
}

/// Where a function inlined at every call is: `; game.c:12-30`, its file's name and the lines from its definition
/// to the end of its body. Its copies are in its callers under these lines, and nothing else in the build's files
/// says where it is (the compiler explorer of the studio finds them so). Java's `Compiler.lines`.
fn lines(l: &Limits) -> String {
    match l.end_line {
        Some(end) => format!("; {}:{}-{end}", l.pos.file.rsplit('/').next().unwrap_or_default(), l.pos.line),
        None => String::new(),
    }
}

fn row(out: &mut String, first: &str, second: &str, rest: &str, nl: &str) {
    write!(out, "{first:>12} {second:>12}  {rest}{nl}").unwrap();
}

fn cycles(worst: i64) -> String {
    if worst < UNBOUNDED { worst.to_string() } else { "unbounded".to_string() }
}

/// What stands in brackets behind a label.
fn notes(timing: &ModuleTiming, limits: &[Limits], contexts: &Contexts, asm: &[AsmFunction], without_code: &HashSet<String>)
    -> HashMap<String, String> {
    let mut notes: HashMap<String, String> = timing.unbounded_why.clone().into_iter().collect();
    for label in without_code {
        let why = notes.get(label).map_or(String::new(), |why| format!("{why}; "));
        let lines = limits.iter().find(|l| &l.label == label).map_or(String::new(), lines);
        notes.insert(label.clone(), format!("{why}inlined at every call, no code of its own{lines}"));
    }
    for (interrupt, label) in &contexts.handlers {
        notes.insert(format!("dampf_{}", interrupt.key()),
            format!("the {} from the interrupt to the end of its RTI: entry stub and {label}", interrupt.name()));
    }
    notes.extend(asm.iter().map(|a| (a.label.clone(), format!("assembly, {}", a.file))));
    notes
}

fn hdma(limits: &[Limits], label: &str) -> LineHdma {
    limits.iter().find(|f| f.label == label).map(|f| f.irq_hdma).unwrap_or_default()
}

/// Level 3 (docs/timing.md): the frame has [`FRAME`] master cycles. DRAM refresh costs
/// [`DRAM_REFRESH_PER_FRAME`], and the NMI handler its worst case once; an IRQ runs as often as the game
/// raises it, so its cost per invocation is shown, not subtracted. HDMA is set up at run time and is not
/// accounted for here.
fn frame(out: &mut String, timing: &ModuleTiming, nl: &str) {
    let row = |out: &mut String, first: &str, second: &str, rest: &str| row(out, first, second, rest, nl);
    let worst = |stub: &str| timing.bounds.get(stub).filter(|b| b.bounded()).map(|b| b.worst);
    out.push_str("\n# The frame (docs/timing.md, level 3): what the CPU loses to DRAM refresh and the interrupt\n\
        # handlers, out of the 357,368 master cycles a frame has.\n");
    row(out, &FRAME.to_string(), "", "one NTSC frame (262 scanlines of 1,364)");
    row(out, &format!("-{DRAM_REFRESH_PER_FRAME}"), "", "DRAM refresh (40 of each scanline)");
    if let Some(nmi) = worst("dampf_nmi") {
        row(out, &format!("-{nmi}"), "", "dampf_nmi once per frame");
    }
    if let Some(irq) = worst("dampf_irq") {
        row(out, "", &format!("-{irq}"), "dampf_irq per invocation (the game decides how often)");
    }
    let left = FRAME - DRAM_REFRESH_PER_FRAME - worst("dampf_nmi").unwrap_or(0);
    row(out, &left.to_string(), "", "for the game's code, before IRQ invocations and HDMA");
}

/// DAMPF_BUDGET: a function's worst case (master cycles, calls included) must not be above its budget,
/// and must exist. Checked on the function as compiled on its own; a copy inlined into a caller is part
/// of the caller's bound. A function that nothing reaches has no time and passes. Returns the warnings
/// about functions close to their budgets, or the errors, which [`verdict`] can turn into warnings.
pub fn check_budgets(timing: &ModuleTiming, limits: &[Limits], only_warn: bool) -> Result<Vec<String>, Vec<(SourcePos, String)>> {
    let (mut warnings, mut errors) = (Vec::new(), Vec::new());
    for Limits { name, label, pos, budget, .. } in limits {
        let (Some(budget), Some(Bound { best, worst })) = (*budget, timing.bounds.get(label).copied()) else { continue };
        if worst >= UNBOUNDED {
            let why = timing.unbounded_why.get(label).map_or("a loop without a bound", String::as_str);
            errors.push((pos.clone(), format!("'{name}' has no worst case ({why}), so its budget of {budget} master cycles \
                cannot be guaranteed (DAMPF_BUDGET)")));
        } else if worst > budget {
            let hot = timing.top_lines.get(label).and_then(|l| l.first()).map_or(String::new(), |TopLine { file, line, worst, .. }|
                format!("; its hot line is {file}:{line} (up to {worst} master cycles)"));
            let old_unit = if worst <= budget.saturating_mul(OLD_UNIT) {
                "; DAMPF_BUDGET counts master cycles now, not CPU cycles as it did up to dampf 0.10.1: a budget written in CPU \
                    cycles needs about 6.5 times its number (docs/timing.md)"
            } else {
                ""
            };
            errors.push((pos.clone(), format!("'{name}' takes up to {worst} master cycles, over its budget of {budget} \
                (DAMPF_BUDGET); best case {best}{hot}, see the .timing.txt file{old_unit}")));
        } else if worst as f64 > budget as f64 * BUDGET_WARNING {
            let percent = (100.0 * worst as f64 / budget as f64).round();
            warnings.push(format!("{pos}: warning: '{name}' takes up to {worst} master cycles, {percent} % of its budget of \
                {budget} (DAMPF_BUDGET)"));
        }
    }
    verdict(warnings, errors, only_warn)
}

/// `only_warn`: with a pass limit the passes that prove a loop's bound may not have run, so the errors
/// are warnings, and the program can still be bisected.
fn verdict(mut warnings: Vec<String>, errors: Vec<(SourcePos, String)>, only_warn: bool) -> Result<Vec<String>, Vec<(SourcePos, String)>> {
    if !only_warn && !errors.is_empty() {
        return Err(errors);
    }
    warnings.extend(errors.into_iter().map(|(pos, message)| format!("{pos}: warning: {message}; an error without the pass limit")));
    Ok(warnings)
}

/// The IRQ's window (ADR-6FRX1GYC, ADR-6FVWK4JE): the handler's last PPU register write after its wait
/// for the horizontal blank must end within [`WINDOW`] master cycles of the wait's end, less the HDMA it
/// declares for its line (SDEVKIT_IRQ_HDMA).
pub fn check_irq_window(timing: &ModuleTiming, limits: &[Limits], only_warn: bool) -> Result<Vec<String>, Vec<(SourcePos, String)>> {
    let Some((label, window)) = &timing.irq_window else { return Ok(vec![]) };
    let Some(worst) = window.worst else { return Ok(vec![]) };
    let Some(Limits { name, pos, irq_hdma, .. }) = limits.iter().find(|f| f.label == *label) else { return Ok(vec![]) };
    let room = irq_window::room(*irq_hdma);
    let hdma = if irq_hdma.channels == 0 {
        "without HDMA on the line, which SDEVKIT_IRQ_HDMA would declare (sdevkit/irq.h)".to_string()
    } else {
        format!("{WINDOW} less the {} of the HDMA it declares (SDEVKIT_IRQ_HDMA: channels ${:02X}, {} bytes)",
            irq_window::hdma_cycles(*irq_hdma), irq_hdma.channels, irq_hdma.bytes)
    };
    let message = if worst >= UNBOUNDED {
        format!("'{name}' has a loop between sdevkit_irq_wait_hblank and a register write, so its writes cannot be shown to land \
            in the horizontal blank's {room} master cycles; {hdma}")
    } else if worst > room {
        format!("'{name}' ends its last register write up to {worst} master cycles after sdevkit_irq_wait_hblank returns, over \
            the {room} the horizontal blank leaves: the row may tear; move work before the wait; {hdma}")
    } else {
        return Ok(vec![]);
    };
    verdict(vec![], vec![(pos.clone(), message)], only_warn)
}

#[cfg(test)]
mod tests;
