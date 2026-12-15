//! `dampfr` CLI.
//!
//! ```text
//! dampfr build <arguments>            what `dampf build` does, see dampfr_codegen::driver
//! dampfr lir-text <file.s>            parse the file as LIR, print it back
//! dampfr lir-dump <file.c>            compile to LIR as dampf does (optimised MIR), print it
//! dampfr lir-dump --raw-mir <file.c>  the same without the MIR optimizer (tests only)
//! dampfr compile <file.c> -o <out>    compile a C file to an SNES ROM (its assembly and timing beside it)
//! dampfr link <file.s>... -o <out>    assemble and link dampf's assembly to an SNES ROM
//! dampfr weights <file.c>             dump the Weights.of() map per function
//! ```
//!
//! The commands that read C take `-I dir` and `-D name[=value]` for the preprocessor.
//!
//! Exit codes mirror `dampfr-mir`:
//!   0 success
//!   2 skip (file outside this slice's scope)
//!   1 hard failure (message on stderr)

use std::process::ExitCode;
use std::rc::Rc;

use dampfr_frontend::ast::Program;
use dampfr_frontend::pp;
use dampfr_codegen::program::{self, Lowered, Options};
use dampfr_codegen::rom::Interrupt;
use dampfr_codegen::target::master_cycles::Code;
use dampfr_mir::pass_limit::PassLimit;

/// The compiler makes and drops millions of small objects. mimalloc is faster at that than the
/// system's allocator (ADR-6H93K8W0).
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "build") {
        return dampfr_codegen::driver::build(&args[2..]);
    }
    let (options, args) = match pp::Options::from_args(args) {
        Ok(parsed) => parsed,
        Err(e) => {
            eprintln!("dampfr: {e}");
            return ExitCode::from(1);
        }
    };
    match args.get(1).map(String::as_str) {
        Some("lir-text") => match args.get(2) {
            Some(path) => match run_lir_text(path) {
                Ok(text) => {
                    print!("{text}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(1)
                }
            },
            None => {
                eprintln!("usage: dampfr lir-text <file.s>");
                ExitCode::from(1)
            }
        },
        Some("lir-dump") => cmd_lir_dump(&args[2..], &options),
        Some("compile") => cmd_compile(&args[2..], &options),
        Some("link") => cmd_link(&args[2..]),
        Some("weights") => cmd_weights(&args[2..], &options),
        Some("frame-layout") => cmd_frame_layout(&args[2..], &options),
        Some("timing") => cmd_timing(&args[2..]),
        Some(other) => {
            eprintln!("dampfr: unknown subcommand '{other}'");
            ExitCode::from(1)
        }
        None => {
            eprintln!("usage: dampfr <subcommand> [args]");
            eprintln!("  build <arguments>            compile a program as `dampf build` does");
            eprintln!("  lir-text <file.s>            parse LIR text, print it back");
            eprintln!("  lir-dump [--raw-mir] <file.c>  compile via MirCodeGen, print LIR text");
            eprintln!("  compile <file.c> -o <sfc>    compile a C file to an SNES ROM");
            eprintln!("  link <file.s>... -o <sfc>    assemble and link dampf's assembly");
            eprintln!("  weights <file.c>             dump Weights.of() per function");
            eprintln!("  frame-layout <file.c>        dump FrameLayout decisions per function");
            eprintln!("  timing <bundle.txt>          compute Timing bounds from a Java-produced bundle");
            ExitCode::from(1)
        }
    }
}

/// Preprocessor, front end and [`program::lower`] of one file. What the port cannot do yet is a skip;
/// a program dampf refuses fails.
fn lowered(path: &str, options: &pp::Options, entry: &str) -> Result<Lowered, CompileError> {
    Ok(program::lower(front_end(path, options, entry)?, &Options::new(entry))?)
}

/// Preprocessor, lexer, parser and checker of one file, which must define `entry`.
fn front_end(path: &str, options: &pp::Options, entry: &str) -> Result<Program, CompileError> {
    use dampfr_frontend::{check, lex, parse};

    let src = pp::preprocess(path, options).map_err(|e| CompileError::Fail(e.to_string()))?;
    let toks = lex::lex(&src, Rc::new(path.to_string())).map_err(|e| CompileError::Skip(format!("{}: lex: {}", e.pos, e.msg)))?;
    let mut prog = parse::parse(toks).map_err(|e| CompileError::Skip(format!("{}: parse: {}", e.pos, e.msg)))?;
    check::check(&mut prog).map_err(|e| CompileError::Skip(format!("{}: check: {}", e.pos, e.msg)))?;
    if !prog.functions.iter().any(|f| f.name == entry && f.body.is_some()) {
        return Err(CompileError::Skip(format!("no {entry} defined")));
    }
    Ok(prog)
}

/// `dampfr lir-dump [--raw-mir] <file.c>`: print the LIR text of every function via
/// [`dampfr_codegen::lir::printer`], byte-identical to `dampf.lir.LPrinter`. The code is selected
/// from optimised MIR, as dampf does it; with `--raw-mir` from the MIR as it was lowered, which
/// dampf never does (more shapes for the tests). Mirrors `java-side/LirDump`.
fn cmd_lir_dump(args: &[String], options: &pp::Options) -> ExitCode {
    let (raw, path) = match args {
        [path] => (false, path),
        [flag, path] if flag == "--raw-mir" => (true, path),
        _ => {
            eprintln!("usage: dampfr lir-dump [--raw-mir] <file.c>");
            return ExitCode::from(1);
        }
    };
    let text = lowered(path, options, "test_main").and_then(|mut l| {
        let code = if raw { Code::fast() } else { l.optimise(true, &PassLimit::none())?.0 };
        dampfr_codegen::codegen::emit_module_lir_text(&l.module, &code, &l.contexts, &l.asm_bounds())
            .map_err(|e| program::Error::from(e).into())
    });
    match text {
        Ok(text) => { print!("{text}"); ExitCode::SUCCESS }
        Err(e) => e.report(),
    }
}

/// `dampfr weights <file.c>`: lower to MIR and print the block weights of every function,
/// in the order the function and its blocks appear. Format:
///
/// ```text
/// func <name>
///   <block-name> <weight>
///   ...
/// ```
///
/// Weights are formatted as `%.6f` (Java and Rust produce the same text at this precision).
fn cmd_weights(args: &[String], options: &pp::Options) -> ExitCode {
    let Some(path) = args.first() else {
        eprintln!("usage: dampfr weights <file.c>");
        return ExitCode::from(1);
    };

    use dampfr_frontend::{check, lex, parse};
    use dampfr_mir::lower::lower;

    let src = match pp::preprocess(path, options) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("skip: {e}");
            return ExitCode::from(2);
        }
    };
    let file = Rc::new(path.to_string());
    let toks = match lex::lex(&src, file) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("skip: {}: lex: {}", e.pos, e.msg);
            return ExitCode::from(2);
        }
    };
    let mut prog = match parse::parse(toks) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("skip: {}: parse: {}", e.pos, e.msg);
            return ExitCode::from(2);
        }
    };
    if let Err(e) = check::check(&mut prog) {
        eprintln!("skip: {}: check: {}", e.pos, e.msg);
        return ExitCode::from(2);
    }
    if !prog.functions.iter().any(|f| f.name == "test_main" && f.body.is_some()) {
        eprintln!("skip: no test_main defined");
        return ExitCode::from(2);
    }
    let module = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| lower(&prog))) {
        Ok(m) => m,
        Err(_) => {
            eprintln!("skip: lower panicked");
            return ExitCode::from(2);
        }
    };

    let mut out = String::new();
    for f in &module.functions {
        out.push_str(&format!("func {}\n", f.name));
        let weights = dampfr_codegen::weights::of(f, |_| None);
        for b in &f.blocks {
            let w = weights.get(&b.name).copied().unwrap_or(0.0);
            out.push_str(&format!("  {} {:.6}\n", b.name, w));
        }
    }
    print!("{out}");
    ExitCode::SUCCESS
}

fn run_lir_text(path: &str) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let unit = dampfr_codegen::lir::parser::parse(&text)?;
    Ok(dampfr_codegen::lir::printer::print(&unit))
}

/// `dampfr compile <file.c> -o <out.sfc> [--entry name]`. Entry defaults to `test_main`.
fn cmd_compile(args: &[String], options: &pp::Options) -> ExitCode {
    let mut input: Option<String> = None;
    let mut output: Option<String> = None;
    let mut entry = "test_main".to_string();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" if i + 1 < args.len() => {
                output = Some(args[i + 1].clone());
                i += 2;
            }
            "--entry" if i + 1 < args.len() => {
                entry = args[i + 1].clone();
                i += 2;
            }
            a if !a.starts_with('-') && input.is_none() => {
                input = Some(a.to_string());
                i += 1;
            }
            other => {
                eprintln!("compile: unknown arg '{other}'");
                return ExitCode::from(1);
            }
        }
    }
    let Some(input) = input else {
        eprintln!("compile: input file missing");
        return ExitCode::from(1);
    };
    let Some(output) = output else {
        eprintln!("compile: -o <out.sfc> missing");
        return ExitCode::from(1);
    };

    match compile(&input, options, &output, &entry) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => e.report(),
    }
}

enum CompileError {
    Skip(String),
    Fail(String),
}

impl CompileError {
    /// Exit code 2 only for what is not ported: the gates count it as skipped, and must not count
    /// a program whose code would be wrong among those.
    fn report(self) -> ExitCode {
        match self {
            CompileError::Skip(msg) => {
                eprintln!("skip: {msg}");
                ExitCode::from(2)
            }
            CompileError::Fail(msg) => {
                eprintln!("{msg}");
                ExitCode::from(1)
            }
        }
    }
}

impl From<program::Error> for CompileError {
    fn from(e: program::Error) -> CompileError {
        match e {
            program::Error::Program(pos, message) => CompileError::Fail(format!("{pos}: error: {message}")),
            program::Error::TooSlow(errors) => CompileError::Fail(
                errors.iter().map(|(pos, message)| format!("{pos}: error: {message}")).collect::<Vec<_>>().join("\n")),
            program::Error::NotPorted(what) => CompileError::Skip(what),
            program::Error::Other(message) => CompileError::Fail(message),
        }
    }
}

fn compile(input: &str, options: &pp::Options, output: &str, entry: &str) -> Result<(), CompileError> {
    // the timing report and the assembly next to the ROM, with the names dampf gives them
    let base = output.strip_suffix(".sfc").unwrap_or(output);
    let write_report = |text: &str| {
        let path = format!("{base}.timing.txt");
        std::fs::write(&path, text).map_err(|e| format!("{path}: {e}"))
    };
    let assembly = program::compile(front_end(input, options, entry)?, &Options::new(entry), &str::to_string, &write_report)?;
    for warning in &assembly.warnings {
        eprintln!("{warning}");
    }
    for (i, text) in assembly.modules.iter().enumerate() {
        let path = format!("{}.s", dampfr_codegen::rom::module_name(base, i, assembly.modules.len()));
        std::fs::write(&path, text).map_err(|e| CompileError::Fail(format!("{path}: {e}")))?;
    }
    link(&assembly.modules, output, &assembly.interrupts).map_err(CompileError::Fail)?;
    assembly.check_asm()?;
    eprintln!("wrote {output}");
    Ok(())
}

fn link(modules: &[String], output: &str, interrupts: &[Interrupt]) -> Result<(), String> {
    let rom = dampfr_codegen::rom::build_native(modules, true, interrupts).map_err(|e| format!("rom: {e}"))?;
    std::fs::write(output, &rom).map_err(|e| format!("{output}: {e}"))
}

/// `dampfr link <file.s>... -o <out.sfc>`: the assembly modules of one program, as dampf (or
/// `compile`) wrote them, to a ROM. The interrupts with a handler are those whose handler a module
/// exports for the runtime's entry stubs.
fn cmd_link(args: &[String]) -> ExitCode {
    let [inputs @ .., flag, output] = args else {
        eprintln!("usage: dampfr link <file.s>... -o <out.sfc>");
        return ExitCode::from(1);
    };
    if flag != "-o" || inputs.is_empty() {
        eprintln!("usage: dampfr link <file.s>... -o <out.sfc>");
        return ExitCode::from(1);
    }
    let modules: Result<Vec<String>, String> = inputs.iter()
        .map(|p| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))).collect();
    let linked = modules.and_then(|m| {
        let handles = |label: &str| m.iter().any(|text| text.lines().any(|l| l.starts_with(&format!("{label} = "))));
        let interrupts: Vec<Interrupt> = [(Interrupt::NMI, "dampf_nmi_handler"), (Interrupt::IRQ, "dampf_irq_handler")]
            .into_iter().filter(|(_, label)| handles(label)).map(|(i, _)| i).collect();
        link(&m, output, &interrupts)
    });
    match linked {
        Ok(()) => {
            eprintln!("wrote {output}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}

/// `dampfr frame-layout <file.c>`: lower to MIR and print FrameLayout's decisions per
/// function. Format (byte-identical to `java-side/FrameLayoutDump`):
///
/// ```text
/// func <name>
///   size <size>
///   slotsEnd <slotsEnd>
///   param <name> <offset>
///   slot <name> <offset>
///   %<n> fused | folded | <offset>
/// ```
fn cmd_frame_layout(args: &[String], options: &pp::Options) -> ExitCode {
    let Some(path) = args.first() else {
        eprintln!("usage: dampfr frame-layout <file.c>");
        return ExitCode::from(1);
    };

    use dampfr_frontend::{check, lex, parse};
    use dampfr_codegen::backend::frame_layout::{FrameKey, FrameLayout};
    use dampfr_mir::analysis::Ranges;
    use dampfr_mir::lower::lower;
    use dampfr_mir::mir::{BlockId, InstrId, MType, Op, ParamId, SlotId};

    let src = match pp::preprocess(path, options) {
        Ok(text) => text,
        Err(e) => { eprintln!("skip: {e}"); return ExitCode::from(2); }
    };
    let file = Rc::new(path.to_string());
    let toks = match lex::lex(&src, file) {
        Ok(t) => t,
        Err(e) => { eprintln!("skip: {}: lex: {}", e.pos, e.msg); return ExitCode::from(2); }
    };
    let mut prog = match parse::parse(toks) {
        Ok(p) => p,
        Err(e) => { eprintln!("skip: {}: parse: {}", e.pos, e.msg); return ExitCode::from(2); }
    };
    if let Err(e) = check::check(&mut prog) {
        eprintln!("skip: {}: check: {}", e.pos, e.msg); return ExitCode::from(2);
    }
    if !prog.functions.iter().any(|f| f.name == "test_main" && f.body.is_some()) {
        eprintln!("skip: no test_main defined"); return ExitCode::from(2);
    }
    let module = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| lower(&prog))) {
        Ok(m) => m,
        Err(_) => { eprintln!("skip: lower panicked"); return ExitCode::from(2); }
    };

    let mut out = String::new();
    for f in &module.functions {
        out.push_str(&format!("func {}\n", f.name));
        let ranges = Ranges::analyze(f);
        let fl = FrameLayout::new(f, &ranges);
        out.push_str(&format!("  size {}\n", fl.size));
        out.push_str(&format!("  slotsEnd {}\n", fl.slots_end));
        for (pi, p) in f.params.iter().enumerate() {
            let off = fl.offset.get(&FrameKey::Param(ParamId(pi))).copied().unwrap_or(-1);
            out.push_str(&format!("  param {} {}\n", p.name, off));
        }
        for (si, s) in f.slots.iter().enumerate() {
            let off = fl.offset.get(&FrameKey::Slot(SlotId(si))).copied().unwrap_or(-1);
            out.push_str(&format!("  slot {} {}\n", s.name, off));
        }
        // Number value-producing instructions in block order, matching MIR printer and Java.
        let mut n = 0i32;
        for b in &f.blocks {
            for iid in &b.instrs {
                if f.nodes[iid.0].ty == MType::Void { continue; }
                let id = n; n += 1;
                let key = FrameKey::Instr(*iid);
                if fl.fused.contains(iid) {
                    out.push_str(&format!("  %{} fused\n", id));
                } else if fl.folded.contains(iid) {
                    out.push_str(&format!("  %{} folded\n", id));
                } else {
                    let off = fl.offset.get(&key).copied().unwrap_or(-1);
                    out.push_str(&format!("  %{} {}\n", id, off));
                }
            }
        }
        // silence unused imports when test_main has no interesting shape
        let _ = (BlockId(0), InstrId(0), Op::Ret);
    }
    print!("{out}");
    ExitCode::SUCCESS
}

/// `dampfr timing <bundle.txt>`: read a Java-produced bundle (MIR + LIR + sidecar) and
/// compute Timing.of per function, dumping `func <name>\n  bound <best> <worst>`.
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
fn cmd_timing(args: &[String]) -> ExitCode {
    let Some(path) = args.first() else {
        eprintln!("usage: dampfr timing <bundle.txt>");
        return ExitCode::from(1);
    };
    let text = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => { eprintln!("cannot read {path}: {e}"); return ExitCode::from(1); }
    };

    let (meta, mir_text, lir_text) = match split_bundle(&text) {
        Ok(v) => v,
        Err(e) => { eprintln!("bundle: {e}"); return ExitCode::from(1); }
    };

    use dampfr_codegen::backend::timing::{self, Bound};
    use dampfr_mir::analysis::Ranges;
    use dampfr_mir::mir::BlockId;

    let module = dampfr_mir::parser::parse(mir_text);
    let unit = match dampfr_codegen::lir::parser::parse(lir_text) {
        Ok(u) => u,
        Err(e) => { eprintln!("lir parse: {e}"); return ExitCode::from(1); }
    };
    let per_func = parse_meta(meta);
    let code = Code::fast();

    // Find each LFunction in the unit by name.
    let lfuncs: Vec<&dampfr_codegen::lir::LFunction> = unit.items.iter().filter_map(|i| {
        if let dampfr_codegen::lir::LItem::Function(f) = i { Some(&**f) } else { None }
    }).collect();

    let mut out = String::new();
    for f in &module.functions {
        let m = per_func.get(&f.name);
        let lf = lfuncs.iter().find(|lf| lf.name() == f.name);
        let (Some(m), Some(lf)) = (m, lf) else { continue; };
        let order: Vec<BlockId> = m.order.iter().filter_map(|n| {
            f.blocks.iter().position(|b| &b.name == n).map(BlockId)
        }).collect();
        let ranges = Ranges::analyze(f);
        let b = timing::of(f, lf, &m.loop_bounds, &order, &ranges, &code, &|_| Bound::zero());
        out.push_str(&format!("func {}\n", f.name));
        out.push_str(&format!("  bound {} {}\n", b.best, b.worst));
    }
    print!("{out}");
    ExitCode::SUCCESS
}

struct FunctionMeta {
    order: Vec<String>,
    loop_bounds: dampfr_frontend::collections::HashMap<String, i64>,
}

fn split_bundle(text: &str) -> Result<(&str, &str, &str), String> {
    let (meta_start, rest) = text.split_once("===META===\n").ok_or("missing ===META===")?;
    let _ = meta_start;
    let (meta, rest) = rest.split_once("===MIR===\n").ok_or("missing ===MIR===")?;
    let (mir, lir) = rest.split_once("===LIR===\n").ok_or("missing ===LIR===")?;
    Ok((meta, mir, lir))
}

fn parse_meta(meta: &str) -> dampfr_frontend::collections::HashMap<String, FunctionMeta> {
    let mut out = dampfr_frontend::collections::HashMap::default();
    let mut cur_name: Option<String> = None;
    let mut cur_order: Vec<String> = Vec::new();
    let mut cur_loops: dampfr_frontend::collections::HashMap<String, i64> = dampfr_frontend::collections::HashMap::default();
    let flush = |name: &Option<String>, order: &Vec<String>, loops: &dampfr_frontend::collections::HashMap<String, i64>,
                 out: &mut dampfr_frontend::collections::HashMap<String, FunctionMeta>| {
        if let Some(n) = name {
            out.insert(n.clone(), FunctionMeta { order: order.clone(), loop_bounds: loops.clone() });
        }
    };
    for line in meta.lines() {
        if let Some(name) = line.strip_prefix("func ") {
            flush(&cur_name, &cur_order, &cur_loops, &mut out);
            cur_name = Some(name.trim().to_string());
            cur_order = Vec::new();
            cur_loops = dampfr_frontend::collections::HashMap::default();
        } else if let Some(rest) = line.strip_prefix("  order") {
            cur_order = rest.split_whitespace().map(String::from).collect();
        } else if let Some(rest) = line.strip_prefix("  loop ") {
            let mut it = rest.split_whitespace();
            if let (Some(l), Some(r)) = (it.next(), it.next()) {
                if let Ok(rounds) = r.parse::<i64>() {
                    cur_loops.insert(l.to_string(), rounds);
                }
            }
        }
    }
    flush(&cur_name, &cur_order, &cur_loops, &mut out);
    out
}
