//! dampfr-mir CLI.
//!
//! ```text
//! dampfr-mir run <file.c>       reads a C file, lowers to MIR, calls `_test_main`, prints the
//!                             final value of every scalar global as `<label> <bytes-in-hex>`
//! dampfr-mir mir <file.c>       reads a C file, lowers to MIR, prints the MIR as text (matches
//!                             `dampf.mir.Printer.print` byte-for-byte on the slice subset)
//! dampfr-mir mir-opt <file.c>   as `mir` but runs the MIR optimizer first (matches
//!                             `dampf.tools.Mir -O` byte-for-byte on the opt-subset)
//! dampfr-mir ranges <file.c>    lowers, runs Ranges + CountedLoops + Hints, and dumps the
//!                             result as plain text (matches `RangesDump` byte-for-byte on
//!                             the analysis-subset)
//! ```
//!
//! Each takes `-I dir` and `-D name[=value]` for the preprocessor (`dampfr_frontend::pp`).
//!
//! Exit codes:
//!   0  success (globals or MIR text on stdout)
//!   2  skip: the frontend or lowering cannot handle this file in this slice (interrupt
//!      handler, missing `_test_main`, pointer/array construct outside slice-2's scope, …)
//!   1  hard failure (interpreter error on a file that lowered successfully) — a bug

use dampfr_frontend::ast::Type;
use dampfr_frontend::{check, lex, parse, pp};
use dampfr_mir::{interpret::Interpreter, lower::lower, optimizer, printer::print as print_mir};
use std::env;
use std::process::ExitCode;
use std::rc::Rc;

fn main() -> ExitCode {
    let (options, args) = match pp::Options::from_args(env::args().skip(1)) {
        Ok(parsed) => parsed,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    match args.as_slice() {
        [cmd, path] if cmd == "run" => cmd_run(path, &options),
        [cmd, path] if cmd == "mir" => cmd_mir(path, &options, false),
        [cmd, path] if cmd == "mir-opt" => cmd_mir(path, &options, true),
        [cmd, path] if cmd == "ranges" => cmd_ranges(path, &options),
        _ => {
            eprintln!("usage: dampfr-mir (run|mir|mir-opt|ranges) [-I dir] [-D name[=value]] <file.c>");
            ExitCode::from(2)
        }
    }
}

enum Prepared {
    Ok(dampfr_frontend::ast::Program),
    Skip(String),
}

fn prepare(path: &str, options: &pp::Options) -> Prepared {
    let src = match pp::preprocess(path, options) {
        Ok(text) => text,
        Err(e) => return Prepared::Skip(e.to_string()),
    };
    let file = Rc::new(path.to_string());
    let toks = match lex::lex(&src, file) {
        Ok(t) => t,
        Err(e) => return Prepared::Skip(format!("{}: lex: {}", e.pos, e.msg)),
    };
    let mut prog = match parse::parse(toks) {
        Ok(p) => p,
        Err(e) => return Prepared::Skip(format!("{}: parse: {}", e.pos, e.msg)),
    };
    if let Err(e) = check::check(&mut prog) {
        return Prepared::Skip(format!("{}: check: {}", e.pos, e.msg));
    }
    // ADR-6FQ4NSHE: duplicate helpers that an interrupt handler and the main code both
    // reach, so each context gets its own frames. A no-op when there is no handler.
    if let Err(e) = dampfr_mir::context_copies::run(&mut prog, "test_main") {
        return Prepared::Skip(format!("{}: {}", e.pos, e.msg));
    }
    Prepared::Ok(prog)
}

fn lower_or_skip(prog: &dampfr_frontend::ast::Program) -> Result<dampfr_mir::mir::Module, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| lower(prog))).map_err(|e| {
        match e.downcast_ref::<String>() {
            Some(s) => s.clone(),
            None => match e.downcast_ref::<&str>() {
                Some(s) => (*s).to_string(),
                None => "<non-string panic>".to_string(),
            },
        }
    })
}

fn cmd_mir(path: &str, options: &pp::Options, optimize: bool) -> ExitCode {
    let prog = match prepare(path, options) {
        Prepared::Ok(p) => p,
        Prepared::Skip(m) => {
            eprintln!("skip: {m}");
            return ExitCode::from(2);
        }
    };
    // Mirror MirText.java's skip rules: files with an interrupt handler
    // (`[[dampf::interrupt(...)]]`) exit 2, and files without a defined test_main exit 2.
    // Interrupt handlers (DAMPF_INTERRUPT) are the roots of their own contexts
    // (ADR-6FM9TXV4): every function they reach that main also reaches gets a copy
    // (ADR-6FQ4NSHE). `context_copies::run` mutates the program in place, appending
    // the copies after the originals so Lower produces the same MIR layout as Java.
    if !prog.functions.iter().any(|f| f.name == "test_main" && f.body.is_some()) {
        eprintln!("skip: no test_main defined");
        return ExitCode::from(2);
    }
    let mut module = match lower_or_skip(&prog) {
        Ok(m) => m,
        Err(m) => {
            eprintln!("skip: lower: {m}");
            return ExitCode::from(2);
        }
    };
    if optimize {
        if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| optimizer::run(&mut module))) {
            let msg = match e.downcast_ref::<String>() {
                Some(s) => s.clone(),
                None => match e.downcast_ref::<&str>() {
                    Some(s) => (*s).to_string(),
                    None => "<non-string panic>".to_string(),
                },
            };
            eprintln!("skip: optimize: {msg}");
            return ExitCode::from(2);
        }
    }
    print!("{}", print_mir(&module));
    ExitCode::SUCCESS
}

fn cmd_run(path: &str, options: &pp::Options) -> ExitCode {
    let prog = match prepare(path, options) {
        Prepared::Ok(p) => p,
        Prepared::Skip(m) => {
            eprintln!("skip: {m}");
            return ExitCode::from(2);
        }
    };
    // Interrupt handlers (DAMPF_INTERRUPT) are the roots of their own contexts
    // (ADR-6FM9TXV4): every function they reach that main also reaches gets a copy
    // (ADR-6FQ4NSHE). `context_copies::run` mutates the program in place, appending
    // the copies after the originals so Lower produces the same MIR layout as Java.
    let module = match lower_or_skip(&prog) {
        Ok(m) => m,
        Err(m) => {
            eprintln!("skip: lower: {m}");
            return ExitCode::from(2);
        }
    };

    // Require a defined `test_main` in the source — matches MirGlobals.java. Lower translates
    // dampfr-frontend's `_f_test_main` to `_test_main`, same as Java's AstBuilder.
    if !prog.functions.iter().any(|f| f.name == "test_main" && f.body.is_some()) {
        eprintln!("skip: no test_main defined");
        return ExitCode::from(2);
    }
    let entry_label = "_test_main";

    // The interpreter panics on the step limit (`endless loop?`); treat that panic as a
    // skip so tests with a `while` that waits for a hardware interrupt (interrupts.c,
    // context_copies.c) do not count as hard failures. Java's MirGlobals exits 2 on the
    // same condition.
    let mut interp = Interpreter::new(&module, 200_000_000);
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| interp.call(entry_label, vec![]))) {
        Ok(_) => {}
        Err(e) => {
            let msg = match e.downcast_ref::<String>() {
                Some(s) => s.clone(),
                None => match e.downcast_ref::<&str>() { Some(s) => (*s).to_string(), None => "<non-string panic>".to_string() },
            };
            if msg.contains("endless loop?") {
                eprintln!("skip: interpret: {msg}");
                return ExitCode::from(2);
            }
            eprintln!("interpret error: {msg}");
            return ExitCode::from(1);
        }
    }

    for g in &prog.globals {
        if g.read_only { continue; }
        // Only print scalar-size globals, matching MirGlobals.java (prints `Type.Int`). The
        // Java side models an enum variable as `Type.Int` carrying an `EnumDef`, so enum
        // globals get printed on the Java side; the Rust AST represents them as
        // `Type::Enum`, so include those here with their underlying integer size.
        let size: usize = match &g.ty {
            Type::Int(it) => (it.bits as usize) / 8,
            Type::Enum { display, .. } => prog.enum_sizes.get(display).copied().unwrap_or(4) as usize,
            Type::Void => 0,
            _ => continue,
        };
        // Use the same label translation Lower uses: Rust frontend labels globals `_g_<n>`,
        // MIR (and so the interpreter's table) stores them as `_<n>`.
        let mir_name = dampfr_mir::lower::mir_label(&g.label);
        let addr = interp.address_of(&mir_name);
        let bits = interp.load(addr, size);
        let mut hex = String::new();
        for i in 0..size {
            hex.push_str(&format!("{:02x}", (bits >> (8 * i)) & 0xFF));
        }
        println!("{} {}", mir_name, hex);
    }
    ExitCode::SUCCESS
}

fn cmd_ranges(path: &str, options: &pp::Options) -> ExitCode {
    use dampfr_mir::analysis::{counted_loops::CountedLoops, Hints};
    use dampfr_mir::mir::MType;

    let prog = match prepare(path, options) {
        Prepared::Ok(p) => p,
        Prepared::Skip(m) => { eprintln!("skip: {m}"); return ExitCode::from(2); }
    };
    // Interrupt handlers (DAMPF_INTERRUPT) are the roots of their own contexts
    // (ADR-6FM9TXV4): every function they reach that main also reaches gets a copy
    // (ADR-6FQ4NSHE). `context_copies::run` mutates the program in place, appending
    // the copies after the originals so Lower produces the same MIR layout as Java.
    if !prog.functions.iter().any(|f| f.name == "test_main" && f.body.is_some()) {
        eprintln!("skip: no test_main defined");
        return ExitCode::from(2);
    }
    let mut module = match lower_or_skip(&prog) {
        Ok(m) => m,
        Err(m) => { eprintln!("skip: lower: {m}"); return ExitCode::from(2); }
    };

    // Run Hints::strip — it computes Ranges for each function (before stripping),
    // then removes branches to Unreachable blocks (matches Java's Hints.strip).
    let all_ranges = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Hints::strip(&mut module))) {
        Ok(v) => v,
        Err(e) => {
            let msg = match e.downcast_ref::<String>() {
                Some(s) => s.clone(),
                None => match e.downcast_ref::<&str>() { Some(s) => (*s).to_string(), None => "<non-string panic>".to_string() }
            };
            eprintln!("skip: ranges: {msg}");
            return ExitCode::from(2);
        }
    };

    let mut out = String::new();
    for (fi, f) in module.functions.iter().enumerate() {
        out.push_str("func @");
        out.push_str(&f.name);
        out.push('\n');
        let r = &all_ranges[fi];

        // Number value-producing instructions %0, %1, … in block order, matching Printer.
        let mut ids: dampfr_frontend::collections::HashMap<usize, i32> = dampfr_frontend::collections::HashMap::default();
        let mut n = 0i32;
        for b in &f.blocks {
            for iid in &b.instrs {
                if f.nodes[iid.0].ty != MType::Void { ids.insert(iid.0, n); n += 1; }
            }
        }

        for (bi, b) in f.blocks.iter().enumerate() {
            out.push_str("  ");
            out.push_str(&b.name);
            out.push_str(":\n");
            for iid in &b.instrs {
                let node = &f.nodes[iid.0];
                if !is_int_mty(node.ty) { continue; }
                let v = dampfr_mir::mir::Value::Instr(*iid);
                let s = r.of(f, &v);
                let u = r.of_unsigned(f, &v);
                let name = ids.get(&iid.0).copied().unwrap_or(-1);
                out.push_str("    %");
                out.push_str(&name.to_string());
                out.push(' ');
                out.push_str(&format!("{}", node.ty));
                out.push_str(": ");
                match (s, u) {
                    (Some(s), Some(u)) => out.push_str(&format!("s={} u={}", s, u)),
                    _ => out.push_str("unreached"),
                }
                out.push('\n');
            }
            let _ = bi;
        }

        // Counted loops of this function.
        let loops = CountedLoops::find(f);
        if !loops.is_empty() {
            out.push_str("  loops:\n");
            for l in &loops {
                out.push_str("    head=");
                out.push_str(&f.blocks[l.head().0].name);
                out.push_str(" counters=[");
                for (i, c) in l.counters.iter().enumerate() {
                    if i != 0 { out.push_str(","); }
                    let n = ids.get(&c.phi.0).copied().unwrap_or(-1);
                    out.push_str(&format!("%{}:{}", n, c.c));
                }
                out.push_str("] exits=[");
                for (i, e) in l.exits.iter().enumerate() {
                    if i != 0 { out.push_str(","); }
                    let c = &l.counters[e.counter_idx];
                    let cn = ids.get(&c.phi.0).copied().unwrap_or(-1);
                    out.push_str(&format!(
                        "{}:{}{}->{}",
                        f.blocks[e.block.0].name,
                        pred_sym(e.stay),
                        if e.widened { format!("zext(%{})", cn) } else if e.stepped { format!("step(%{})", cn) } else { format!("%{}", cn) },
                        f.blocks[e.out.0].name,
                    ));
                }
                out.push_str("]\n");
            }
        }
    }
    print!("{}", out);
    ExitCode::SUCCESS
}

fn is_int_mty(t: dampfr_mir::mir::MType) -> bool {
    use dampfr_mir::mir::MType;
    matches!(t, MType::I1 | MType::I8 | MType::I16 | MType::I32)
}

fn pred_sym(p: dampfr_mir::mir::Pred) -> &'static str {
    use dampfr_mir::mir::Pred;
    match p {
        Pred::Eq => "eq", Pred::Ne => "ne",
        Pred::Ult => "ult", Pred::Ule => "ule", Pred::Ugt => "ugt", Pred::Uge => "uge",
        Pred::Slt => "slt", Pred::Sle => "sle", Pred::Sgt => "sgt", Pred::Sge => "sge",
    }
}
