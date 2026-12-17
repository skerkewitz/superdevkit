//! Recognises the one access outside its object that the random tests count apart: Licm moves a load of a global
//! out of a loop body that may never run, so the ROM reads where the program does not, and nobody uses the value.
//! (Such a read can also reach a hardware register; docs/testing.md, Random programs.) Not by its message: a
//! program counts only if
//! - every access outside an object is a load, and the program's values are the PC's with any number in place of
//!   what these loads read;
//! - the pass application that brings in each of them is one of Licm (bisected with the pass limit).
//!
//! Port of `dampf.exec.HoistedLoad`, for the random tests (batch 5).

use dampfr_frontend::ast::Program;
use dampfr_mir::mir::{InstrId, Module, Op, Value};
use dampfr_mir::pass_limit::PassLimit;
use dampfr_mir::printer::instr_text_bare;

use super::mir;
use super::observed::Observed;
use super::pc::Values;

/// How dampfr-mir's interpreter starts the message of the object check.
pub const MESSAGE: &str = "an access outside its object: ";

/// The pass applications ("Licm on f") if the message the optimised MIR stopped with is that known load, or the
/// first of several; `None` if it is anything else. `pc` holds the PC's values, as the globals' types hold them.
pub fn explain(message: &str, program: &Program, globals: &[Observed], pc: &Values) -> Option<String> {
    if !message.starts_with(MESSAGE) {
        return None;
    }
    let h = HoistedLoad { program, globals };
    let mut places = Vec::new();
    loop {
        match h.run(&unlimited(), &places, 0) {
            Outcome::Values(_) => break,
            Outcome::Place(place) if !places.contains(&place) => places.push(place),
            _ => return None,
        }
    }
    let all = unlimited();
    let as_on_pc = |o: Outcome| matches!(o, Outcome::Values(v) if v == *pc);
    if !as_on_pc(h.run(&all, &places, 0)) || !as_on_pc(h.run(&unlimited(), &places, -1)) {
        return None; // the value is used
    }
    let passes = places.iter().map(|place| h.pass(place, &places, all.applied())).collect::<Option<Vec<_>>>()?;
    passes.iter().all(|p| p.starts_with("Licm on ")).then(|| passes.join(", "))
}

/// A limit that never stops the passes but keeps the last application, as Java's `new PassLimit(Long.MAX_VALUE, "")`.
fn unlimited() -> PassLimit {
    PassLimit::new(Some(u64::MAX), "")
}

struct HoistedLoad<'a> {
    program: &'a Program,
    globals: &'a [Observed],
}

/// The values after a run, or the place in the source of the load that ended it, or something else.
enum Outcome {
    Values(Values),
    Place(String),
    Other,
}

impl HoistedLoad<'_> {
    /// The pass application that brings in the load at this place, beside the others; `None` if there is none.
    fn pass(&self, place: &str, places: &[String], applications: u64) -> Option<String> {
        let others: Vec<String> = places.iter().filter(|p| *p != place).cloned().collect();
        let stops_there = |limit: &PassLimit| matches!(self.run(limit, &others, 0), Outcome::Place(p) if p == place);
        if stops_there(&PassLimit::new(Some(0), "")) {
            return None; // the program itself
        }
        let (mut right, mut wrong) = (0, applications);
        let mut last = None;
        while wrong - right > 1 {
            let middle = PassLimit::new(Some((right + wrong) / 2), "");
            if stops_there(&middle) {
                wrong = middle.applied();
                last = middle.last();
            } else {
                right = middle.applied();
            }
        }
        last
    }

    /// Runs the MIR optimised up to the limit. A load outside its object at one of these places reads inside it
    /// instead, and its users get x.
    fn run(&self, limit: &PassLimit, places: &[String], x: i64) -> Outcome {
        let mut m = dampfr_mir::lower::lower(self.program);
        dampfr_mir::optimizer::run_limited(&mut m, limit);
        loop {
            let message = match mir::caught(|| mir::values(&m, self.program, self.globals, true)) {
                Ok(values) => return Outcome::Values(values),
                Err(message) => message,
            };
            let loads = find(&m, &message);
            let Some(&(f, first)) = loads.first() else { return Outcome::Other };
            let node = &m.functions[f].nodes[first.0];
            let place = format!("{} {}", node.pos, node.ty);
            if !places.contains(&place) {
                return Outcome::Place(place);
            }
            for &(f, load) in &loads {
                if !replace(&mut m, f, load, x) {
                    return Outcome::Place(place);
                }
            }
        }
    }
}

/// The loads of an interpreter's message, with the index of their function. Several if a pass copied the code:
/// then all of them are replaced, and if the value of one is used, the results differ and the program fails.
fn find(m: &Module, message: &str) -> Vec<(usize, InstrId)> {
    let mut found = Vec::new();
    for (index, f) in m.functions.iter().enumerate() {
        for &i in f.blocks.iter().flat_map(|b| &b.instrs) {
            if matches!(f.nodes[i.0].op, Op::Load { .. })
                && message.starts_with(&format!("{MESSAGE}{} at offset ", instr_text_bare(f, i)))
                && message.ends_with(&format!("({})", f.nodes[i.0].pos)) {
                found.push((index, i));
            }
        }
    }
    found
}

/// Makes the load read the start of its object and gives x to its users; false if the object is no global.
fn replace(m: &mut Module, f: usize, load: InstrId, x: i64) -> bool {
    let f = &mut m.functions[f];
    let mut object = f.nodes[load.0].ops[0].clone();
    while let Value::Instr(i) = object {
        if !matches!(f.nodes[i.0].op, Op::PtrAdd) {
            break;
        }
        object = f.nodes[i.0].ops[0].clone();
    }
    if !matches!(object, Value::GlobalAddr(_)) {
        return false;
    }
    f.nodes[load.0].ops[0] = object;
    let ty = f.nodes[load.0].ty;
    let other = Value::constant(ty, ty.wrap(x));
    for op in f.nodes.iter_mut().flat_map(|n| &mut n.ops) {
        if matches!(op, Value::Instr(i) if *i == load) {
            *op = other.clone();
        }
    }
    true
}
