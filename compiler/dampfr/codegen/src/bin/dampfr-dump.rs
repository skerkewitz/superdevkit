//! `dampfr-dump`: what dampfr makes of a program on the way to its ROM, as text. The Gradle tasks
//! `dampfr...Diff` compare it with what the programs in `java-side/` print of dampf.
//!
//! ```text
//! dampfr-dump lir-text <file.s>             parse the file as LIR, print it back
//! dampfr-dump lir-dump [--raw-mir] <file.c> the LIR dampf's pipeline gives; --raw-mir: without the MIR optimizer
//! dampfr-dump weights <file.c>              the weight of every block
//! dampfr-dump frame-layout <file.c>         the frame of every function
//! dampfr-dump timing <bundle.txt>           the best and worst case of the functions in a bundle of java-side/TimingDump
//! ```
//!
//! The commands that read C take `-I dir` and `-D name[=value]` for the preprocessor. Exit codes: 0 success,
//! 2 the file needs something that is not ported, 1 any other failure (message on stderr).

use std::process::ExitCode;

use dampfr_codegen::backend::frame_layout::{FrameKey, FrameLayout};
use dampfr_codegen::backend::timing::{self, Bound};
use dampfr_codegen::one_file::{CompileError, front_end, lowered};
use dampfr_codegen::program;
use dampfr_codegen::target::master_cycles::Code;
use dampfr_frontend::collections::HashMap;
use dampfr_frontend::pp;
use dampfr_mir::analysis::Ranges;
use dampfr_mir::mir::{BlockId, MType, Module, ParamId, SlotId};
use dampfr_mir::pass_limit::PassLimit;

/// The same allocator as dampfr's (ADR-6H93K8W0): the Gradle tasks run this program on every program.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const USAGE: &str = "usage: dampfr-dump lir-text <file.s> | lir-dump [--raw-mir] <file.c> | weights <file.c> | frame-layout <file.c> | timing <bundle.txt>";

fn main() -> ExitCode {
    let (options, args) = match pp::Options::from_args(std::env::args().skip(1)) {
        Ok(parsed) => parsed,
        Err(e) => {
            eprintln!("dampfr-dump: {e}");
            return ExitCode::from(1);
        }
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let text = match args[..] {
        ["lir-text", path] => lir_text(path).map_err(CompileError::Fail),
        ["lir-dump", path] => lir_dump(path, &options, false),
        ["lir-dump", "--raw-mir", path] => lir_dump(path, &options, true),
        ["weights", path] => plain_mir(path, &options).map(|m| weights(&m)),
        ["frame-layout", path] => plain_mir(path, &options).map(|m| frame_layout(&m)),
        ["timing", path] => bounds(path).map_err(CompileError::Fail),
        _ => Err(CompileError::Fail(USAGE.to_string())),
    };
    match text {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(e) => e.report(),
    }
}

fn lir_text(path: &str) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let unit = dampfr_codegen::lir::parser::parse(&text)?;
    Ok(dampfr_codegen::lir::printer::print(&unit))
}

/// The LIR of every function as `dampf.lir.LPrinter` prints it. The code is selected from optimised
/// MIR, as dampf does it; `raw`: from the MIR as it was lowered, which dampf never does (more shapes
/// for the tests). Mirrors `java-side/LirDump`.
fn lir_dump(path: &str, options: &pp::Options, raw: bool) -> Result<String, CompileError> {
    let mut l = lowered(path, options, "test_main")?;
    let code = if raw { Code::fast() } else { l.optimise(true, &PassLimit::none())?.0 };
    dampfr_codegen::codegen::emit_module_lir_text(&l.module, &code, &l.contexts, &l.asm_bounds())
        .map_err(|e| program::Error::from(e).into())
}

/// The file's MIR as the lowering writes it, without the copies of functions for interrupts: what
/// `java-side/WeightsDump` and `java-side/FrameLayoutDump` look at.
fn plain_mir(path: &str, options: &pp::Options) -> Result<Module, CompileError> {
    Ok(dampfr_mir::lower::lower(&front_end(path, options, "test_main")?))
}

/// `func <name>`, then `  <block> <weight>` for each of its blocks, with the six decimals Java prints.
fn weights(module: &Module) -> String {
    let mut out = String::new();
    for f in &module.functions {
        out.push_str(&format!("func {}\n", f.name));
        let weights = dampfr_codegen::weights::of(f, |_| None);
        for b in &f.blocks {
            out.push_str(&format!("  {} {:.6}\n", b.name, weights.get(&b.name).copied().unwrap_or(0.0)));
        }
    }
    out
}

/// FrameLayout's decisions per function:
///
/// ```text
/// func <name>
///   size <size>
///   slotsEnd <slotsEnd>
///   param <name> <offset>
///   slot <name> <offset>
///   %<n> fused | folded | <offset>
/// ```
fn frame_layout(module: &Module) -> String {
    let mut out = String::new();
    for f in &module.functions {
        let layout = FrameLayout::new(f, &Ranges::analyze(f));
        let offset = |key: FrameKey| layout.offset.get(&key).copied().unwrap_or(-1);
        out.push_str(&format!("func {}\n  size {}\n  slotsEnd {}\n", f.name, layout.size, layout.slots_end));
        for (i, p) in f.params.iter().enumerate() {
            out.push_str(&format!("  param {} {}\n", p.name, offset(FrameKey::Param(ParamId(i)))));
        }
        for (i, s) in f.slots.iter().enumerate() {
            out.push_str(&format!("  slot {} {}\n", s.name, offset(FrameKey::Slot(SlotId(i)))));
        }
        // the instructions with a value, numbered in the order of the blocks as the MIR printer does
        let values = f.blocks.iter().flat_map(|b| &b.instrs).filter(|i| f.nodes[i.0].ty != MType::Void);
        for (n, i) in values.enumerate() {
            let place = if layout.fused.contains(i) {
                "fused".to_string()
            } else if layout.folded.contains(i) {
                "folded".to_string()
            } else {
                offset(FrameKey::Instr(*i)).to_string()
            };
            out.push_str(&format!("  %{n} {place}\n"));
        }
    }
    out
}

/// The best and worst case of each function of a bundle (its MIR, its LIR and what goes with them) that
/// Java wrote: `func <name>`, then `  bound <best> <worst>`.
///
/// Bundle format (produced by `compiler/dampfr/codegen/java-side/TimingDump.java`):
/// ```text
/// ===META===
/// func <name>
///   order <bname> <bname> ...
///   loop <label> <rounds>
///   ...
/// ===MIR===
/// <MIR text>
/// ===LIR===
/// <LIR text>
/// ```
fn bounds(path: &str) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let (meta, mir, lir) = split_bundle(&text).map_err(|e| format!("bundle: {e}"))?;
    let module = dampfr_mir::parser::parse(mir);
    let unit = dampfr_codegen::lir::parser::parse(lir).map_err(|e| format!("lir parse: {e}"))?;
    let per_function = parse_meta(meta);
    let mut out = String::new();
    for f in &module.functions {
        let (Some(m), Some(lf)) = (per_function.get(&f.name), unit.functions().find(|lf| lf.name() == f.name)) else {
            continue;
        };
        let order: Vec<BlockId> = m.order.iter().filter_map(|n| f.blocks.iter().position(|b| &b.name == n).map(BlockId)).collect();
        let b = timing::of(f, lf, &m.loop_bounds, &order, &Ranges::analyze(f), &Code::fast(), &|_| Bound::zero());
        out.push_str(&format!("func {}\n  bound {} {}\n", f.name, b.best, b.worst));
    }
    Ok(out)
}

#[derive(Default)]
struct FunctionMeta {
    order: Vec<String>,
    loop_bounds: HashMap<String, i64>,
}

fn split_bundle(text: &str) -> Result<(&str, &str, &str), String> {
    let (_, rest) = text.split_once("===META===\n").ok_or("missing ===META===")?;
    let (meta, rest) = rest.split_once("===MIR===\n").ok_or("missing ===MIR===")?;
    let (mir, lir) = rest.split_once("===LIR===\n").ok_or("missing ===LIR===")?;
    Ok((meta, mir, lir))
}

/// `func <name>`, then its `  order <block> ...` and its `  loop <label> <rounds>` lines.
fn parse_meta(meta: &str) -> HashMap<String, FunctionMeta> {
    let mut out: HashMap<String, FunctionMeta> = HashMap::default();
    let mut function = String::new();
    for line in meta.lines() {
        if let Some(name) = line.strip_prefix("func ") {
            function = name.trim().to_string();
            out.insert(function.clone(), FunctionMeta::default());
        } else if let Some(of) = out.get_mut(&function) {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words[..] {
                ["order", ..] => of.order = words[1..].iter().map(|w| w.to_string()).collect(),
                ["loop", label, rounds] => {
                    if let Ok(rounds) = rounds.parse() {
                        of.loop_bounds.insert(label.to_string(), rounds);
                    }
                }
                _ => {}
            }
        }
    }
    out
}
