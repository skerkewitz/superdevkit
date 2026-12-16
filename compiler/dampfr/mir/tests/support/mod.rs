//! What the tests ported from dampf's `dampf.mir` tests share: MIR from text, the verifier, the printer, a
//! function by its name, and the interpreter. Each test file uses some of it.
#![allow(dead_code)]

use dampfr_mir::interpret::Interpreter;
use dampfr_mir::mir::{Function, MType, Module, Op};
use dampfr_mir::{dead_code, parser, printer, verifier};

pub fn parse(text: &str) -> Module {
    parser::parse(text)
}

/// Panics with the verifier's errors and the module, as Java's `Verifier.verify` throws.
pub fn verify(m: &Module) {
    let errors = verifier::check(m);
    assert!(errors.is_empty(), "verifier errors: {errors:#?}\n{}", printer::print(m));
}

pub fn print(m: &Module) -> String {
    printer::print(m)
}

pub fn function<'a>(m: &'a mut Module, name: &str) -> &'a mut Function {
    let i = m.by_name[name];
    &mut m.functions[i]
}

/// What `name` returns for `args`, in an interpreter of its own that stops after `steps` instructions.
pub fn call(m: &Module, name: &str, args: &[i64], steps: u64) -> i64 {
    Interpreter::new(m, steps).call(name, args.to_vec())
}

/// Simplify and dead code, repeated as the optimizer repeats them (at most ten rounds).
pub fn clean(f: &mut Function) {
    for _ in 0..10 {
        let simplified = dampfr_mir::passes::simplify::run(f);
        let removed = dead_code::run(f);
        if !simplified && !removed {
            break;
        }
    }
}

/// How often `part` occurs in `text`.
pub fn count(text: &str, part: &str) -> usize {
    text.matches(part).count()
}

/// The printed text of one function, from its `func` line to its closing brace.
pub fn function_text(m: &Module, name: &str) -> String {
    let text = print(m);
    let start = text.find(&format!("func @{name}(")).unwrap_or_else(|| panic!("no function {name}:\n{text}"));
    let end = text[start..].find("\n}\n").map_or(text.len(), |e| start + e + 3);
    text[start..end].to_string()
}

/// `body` with function `name` taken out of the module and the rest of the module beside it, as the optimizer
/// runs a pass that reads the module (`ConstLoads`).
pub fn with_module<R>(m: &mut Module, name: &str, body: impl FnOnce(&Module, &mut Function) -> R) -> R {
    let i = m.by_name[name];
    let mut f = std::mem::replace(&mut m.functions[i], Function::new(String::new(), MType::Void, None));
    let r = body(m, &mut f);
    m.functions[i] = f;
    r
}

/// Whether a block of `f` has a load.
pub fn has_load(f: &Function) -> bool {
    f.blocks.iter().flat_map(|b| &b.instrs).any(|i| matches!(f.nodes[i.0].op, Op::Load { .. }))
}

/// The kinds of the instructions of `f`'s first block, in their order, as Java's tests compare their classes.
pub fn first_block_kinds(f: &Function) -> Vec<&'static str> {
    f.blocks[0].instrs.iter().map(|i| match f.nodes[i.0].op {
        Op::Bin(_) => "bin",
        Op::Cmp(_) => "cmp",
        Op::Cast(_) => "cast",
        Op::PtrAdd => "ptradd",
        Op::Load { .. } => "load",
        Op::Store { .. } => "store",
        Op::Copy { .. } => "copy",
        Op::Call { .. } => "call",
        Op::Phi { .. } => "phi",
        Op::Jump { .. } => "jump",
        Op::Branch { .. } => "br",
        Op::Ret => "ret",
        Op::Switch { .. } => "switch",
        Op::Unreachable => "unreachable",
    }).collect()
}
