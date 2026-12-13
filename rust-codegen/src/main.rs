//! `rust-codegen` CLI.
//!
//! ```text
//! rust-codegen lir-text <file.s>            parse the file as LIR, print it back
//! rust-codegen lir-dump <file.c>            compile to LIR as dampf does (optimised MIR), print it
//! rust-codegen lir-dump --raw-mir <file.c>  the same without the MIR optimizer (tests only)
//! rust-codegen compile <file.c> -o <out>    compile a C file to an SNES ROM (and its assembly)
//! rust-codegen link <file.s>... -o <out>    assemble and link dampf's assembly to an SNES ROM
//! rust-codegen weights <file.c>             dump the Weights.of() map per function
//! ```
//!
//! Exit codes mirror `rust-mir`:
//!   0 success
//!   2 skip (file outside this slice's scope)
//!   1 hard failure (message on stderr)

use std::collections::HashSet;
use std::process::ExitCode;
use std::rc::Rc;

use rust_codegen::backend::mir_codegen::CodegenError;
use rust_codegen::backend::variable_banks;
use rust_codegen::rom::Interrupt;
use rust_mir::context_copies::{self, Contexts};
use rust_codegen::target::master_cycles::Code;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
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
                eprintln!("usage: rust-codegen lir-text <file.s>");
                ExitCode::from(1)
            }
        },
        Some("lir-dump") => cmd_lir_dump(&args[2..]),
        Some("compile") => cmd_compile(&args[2..]),
        Some("link") => cmd_link(&args[2..]),
        Some("weights") => cmd_weights(&args[2..]),
        Some("frame-layout") => cmd_frame_layout(&args[2..]),
        Some("timing") => cmd_timing(&args[2..]),
        Some(other) => {
            eprintln!("rust-codegen: unknown subcommand '{other}'");
            ExitCode::from(1)
        }
        None => {
            eprintln!("usage: rust-codegen <subcommand> [args]");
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

/// Frontend → check → ContextCopies → rust-mir Lower: the MIR before any pass, and the program's
/// interrupt contexts. What the port cannot do yet is a skip; a program dampf refuses fails.
fn raw_mir(path: &str, src: &str, entry: &str) -> Result<(rust_mir::mir::Module, Contexts), CompileError> {
    use dampf_rs::{check, lex, parse};

    let skip = |m: String| CompileError::Skip(m);
    let toks = lex::lex(src, Rc::new(path.to_string())).map_err(|e| skip(format!("{}: lex: {}", e.pos, e.msg)))?;
    let mut prog = parse::parse(toks).map_err(|e| skip(format!("{}: parse: {}", e.pos, e.msg)))?;
    check::check(&mut prog).map_err(|e| skip(format!("{}: check: {}", e.pos, e.msg)))?;
    if !prog.functions.iter().any(|f| f.name == entry && f.body.is_some()) {
        return Err(skip(format!("no {entry} defined")));
    }
    let contexts = context_copies::run(&mut prog, entry)
        .map_err(|e| CompileError::Fail(format!("{}: error: {}", e.pos, e.msg)))?;
    let module = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rust_mir::lower::lower(&prog)))
        .map_err(|e| skip(format!("lower: {:?}", e.downcast_ref::<String>())))?;
    Ok((module, contexts))
}

/// What the program starts from (Java's `Compiler.roots`): the entry and the interrupt handlers.
fn roots<'a>(entry: &'a str, contexts: &'a Contexts) -> Vec<&'a str> {
    std::iter::once(entry).chain(contexts.handlers.values().map(String::as_str)).collect()
}

/// What `dampf.Compiler` does to the MIR before `MirCodeGen`: the functions `roots` (labels)
/// do not reach go, then the optimizer runs. Returns the speeds of the code's accesses, which
/// say which variables live in bank $7F.
fn optimise(module: &mut rust_mir::mir::Module, roots: &[&str]) -> Result<Code, String> {
    rust_mir::reachable::run(module, roots);
    rust_mir::optimizer::run(module);
    Ok(Code::with_ram_long(true, variable_banks::second_bank(module)?))
}

/// `rust-codegen lir-dump [--raw-mir] <file.c>`: print the LIR text of every function via
/// [`rust_codegen::lir::printer`], byte-identical to `dampf.lir.LPrinter`. The code is selected
/// from optimised MIR, as dampf does it; with `--raw-mir` from the MIR as it was lowered, which
/// dampf never does (more shapes for the tests). Mirrors `java-side/LirDump`.
fn cmd_lir_dump(args: &[String]) -> ExitCode {
    let (raw, path) = match args {
        [path] => (false, path),
        [flag, path] if flag == "--raw-mir" => (true, path),
        _ => {
            eprintln!("usage: rust-codegen lir-dump [--raw-mir] <file.c>");
            return ExitCode::from(1);
        }
    };
    let text = std::fs::read_to_string(path).map_err(|e| CompileError::Skip(format!("cannot read {path}: {e}"))).and_then(|src| {
        let (mut module, contexts) = raw_mir(path, &src, "test_main")?;
        let code = if raw { Code::fast() } else { optimise(&mut module, &roots("_test_main", &contexts)).map_err(CompileError::Skip)? };
        rust_codegen::codegen::emit_module_lir_text(&module, &code, &contexts).map_err(CompileError::Skip)
    });
    match text {
        Ok(text) => { print!("{text}"); ExitCode::SUCCESS }
        Err(e) => e.report(),
    }
}

/// `rust-codegen weights <file.c>`: lower to MIR and print the block weights of every function,
/// in the order the function and its blocks appear. Format:
///
/// ```text
/// func <name>
///   <block-name> <weight>
///   ...
/// ```
///
/// Weights are formatted as `%.6f` (Java and Rust produce the same text at this precision).
fn cmd_weights(args: &[String]) -> ExitCode {
    let Some(path) = args.first() else {
        eprintln!("usage: rust-codegen weights <file.c>");
        return ExitCode::from(1);
    };

    use dampf_rs::{check, lex, parse};
    use rust_mir::lower::lower;

    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("skip: cannot read {path}: {e}");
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
        let weights = rust_codegen::weights::of(f, |_| None);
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
    let unit = rust_codegen::lir::parser::parse(&text)?;
    Ok(rust_codegen::lir::printer::print(&unit))
}

/// `rust-codegen compile <file.c> -o <out.sfc> [--entry name]`. Entry defaults to `test_main`.
fn cmd_compile(args: &[String]) -> ExitCode {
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

    match compile(&input, &output, &entry) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => e.report(),
    }
}

enum CompileError {
    Skip(String),
    Fail(String),
}

impl CompileError {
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

fn compile(input: &str, output: &str, entry: &str) -> Result<(), CompileError> {
    let src = std::fs::read_to_string(input)
        .map_err(|e| CompileError::Fail(format!("{input}: {e}")))?;
    let (mut module, contexts) = raw_mir(input, &src, entry)?;
    if has_assembly_function(input, &src) {
        return Err(CompileError::Skip("the program has a function in assembly (DAMPF_ASM)".to_string()));
    }
    let entry_label = rust_mir::lower::mir_label(&format!("_{entry}"));
    if module.function(&entry_label).is_none() {
        return Err(CompileError::Fail(format!("entry function '{entry}' not found in MIR")));
    }
    let roots = roots(&entry_label, &contexts);
    let code = optimise(&mut module, &roots).map_err(CompileError::Fail)?;
    let need_code = rust_mir::reachable::need_code(&module, &roots);
    let without_code: HashSet<String> = module.functions.iter()
        .map(|f| f.name.clone()).filter(|n| !need_code.contains(n)).collect();

    let modules = rust_codegen::codegen::emit_module(&module, &entry_label, &without_code, &code, &contexts).map_err(|e| match e {
        CodegenError::Unsupported(m) => CompileError::Skip(m),
        CodegenError::Fail(m) => CompileError::Fail(m),
    })?;
    // the assembly next to the ROM, with the names dampf gives it
    let base = output.strip_suffix(".sfc").unwrap_or(output);
    for (i, text) in modules.iter().enumerate() {
        let path = if modules.len() == 1 { format!("{base}.s") } else { format!("{base}_{}.s", i + 1) };
        std::fs::write(&path, text).map_err(|e| CompileError::Fail(format!("{path}: {e}")))?;
    }
    if contexts.handlers.contains_key(&Interrupt::IRQ) {
        // dampf refuses one whose PPU writes come too late after its wait (dampf.backend.IrqWindow)
        eprintln!("warning: the timing of the IRQ handler was not checked (IrqWindow is not ported)");
    }
    let interrupts: Vec<Interrupt> = contexts.handlers.keys().copied().collect();
    link(&modules, output, &interrupts).map_err(CompileError::Fail)
}

/// Whether the program has `[[dampf::asm(...)]]` (DAMPF_ASM), which the parser reads over: dampf
/// puts the assembly into the ROM, not the C body.
fn has_assembly_function(path: &str, src: &str) -> bool {
    use dampf_rs::lex::{lex, TokKind};
    let ident = |t: &dampf_rs::lex::Tok, name: &str| matches!(&t.kind, TokKind::Ident(n) if n == name);
    lex(src, Rc::new(path.to_string())).is_ok_and(|toks| toks.windows(4)
        .any(|t| ident(&t[0], "dampf") && t[1].kind == TokKind::Colon && t[2].kind == TokKind::Colon && ident(&t[3], "asm")))
}

fn link(modules: &[String], output: &str, interrupts: &[Interrupt]) -> Result<(), String> {
    let rom = rust_codegen::rom::build_native(modules, true, interrupts).map_err(|e| format!("rom: {e}"))?;
    std::fs::write(output, &rom).map_err(|e| format!("{output}: {e}"))?;
    eprintln!("wrote {output}");
    Ok(())
}

/// `rust-codegen link <file.s>... -o <out.sfc>`: the assembly modules of one program, as dampf (or
/// `compile`) wrote them, to a ROM. The interrupts with a handler are those whose handler a module
/// exports for the runtime's entry stubs.
fn cmd_link(args: &[String]) -> ExitCode {
    let [inputs @ .., flag, output] = args else {
        eprintln!("usage: rust-codegen link <file.s>... -o <out.sfc>");
        return ExitCode::from(1);
    };
    if flag != "-o" || inputs.is_empty() {
        eprintln!("usage: rust-codegen link <file.s>... -o <out.sfc>");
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
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}

/// `rust-codegen frame-layout <file.c>`: lower to MIR and print FrameLayout's decisions per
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
fn cmd_frame_layout(args: &[String]) -> ExitCode {
    let Some(path) = args.first() else {
        eprintln!("usage: rust-codegen frame-layout <file.c>");
        return ExitCode::from(1);
    };

    use dampf_rs::{check, lex, parse};
    use rust_codegen::backend::frame_layout::{FrameKey, FrameLayout};
    use rust_mir::analysis::Ranges;
    use rust_mir::lower::lower;
    use rust_mir::mir::{BlockId, InstrId, MType, Op, ParamId, SlotId};

    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => { eprintln!("skip: cannot read {path}: {e}"); return ExitCode::from(2); }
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

/// `rust-codegen timing <bundle.txt>`: read a Java-produced bundle (MIR + LIR + sidecar) and
/// compute Timing.of per function, dumping `func <name>\n  bound <best> <worst>`.
///
/// Bundle format (produced by `rust-codegen/java-side/TimingDump.java`):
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
        eprintln!("usage: rust-codegen timing <bundle.txt>");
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

    use rust_codegen::backend::timing::{self, Bound};
    use rust_mir::analysis::Ranges;
    use rust_mir::mir::BlockId;

    let module = rust_mir::parser::parse(mir_text);
    let unit = match rust_codegen::lir::parser::parse(lir_text) {
        Ok(u) => u,
        Err(e) => { eprintln!("lir parse: {e}"); return ExitCode::from(1); }
    };
    let per_func = parse_meta(meta);
    let code = Code::fast();

    // Find each LFunction in the unit by name.
    let lfuncs: Vec<&rust_codegen::lir::LFunction> = unit.items.iter().filter_map(|i| {
        if let rust_codegen::lir::LItem::Function(f) = i { Some(f) } else { None }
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
    loop_bounds: std::collections::HashMap<String, i64>,
}

fn split_bundle(text: &str) -> Result<(&str, &str, &str), String> {
    let (meta_start, rest) = text.split_once("===META===\n").ok_or("missing ===META===")?;
    let _ = meta_start;
    let (meta, rest) = rest.split_once("===MIR===\n").ok_or("missing ===MIR===")?;
    let (mir, lir) = rest.split_once("===LIR===\n").ok_or("missing ===LIR===")?;
    Ok((meta, mir, lir))
}

fn parse_meta(meta: &str) -> std::collections::HashMap<String, FunctionMeta> {
    let mut out = std::collections::HashMap::new();
    let mut cur_name: Option<String> = None;
    let mut cur_order: Vec<String> = Vec::new();
    let mut cur_loops: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    let flush = |name: &Option<String>, order: &Vec<String>, loops: &std::collections::HashMap<String, i64>,
                 out: &mut std::collections::HashMap<String, FunctionMeta>| {
        if let Some(n) = name {
            out.insert(n.clone(), FunctionMeta { order: order.clone(), loop_bounds: loops.clone() });
        }
    };
    for line in meta.lines() {
        if let Some(name) = line.strip_prefix("func ") {
            flush(&cur_name, &cur_order, &cur_loops, &mut out);
            cur_name = Some(name.trim().to_string());
            cur_order = Vec::new();
            cur_loops = std::collections::HashMap::new();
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
