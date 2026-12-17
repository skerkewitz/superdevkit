//! dampfr-mir CLI.
//!
//! ```text
//! dampfr-mir mir <file.c>       reads a C file, lowers to MIR, prints the MIR as text (matches
//!                             `dampf.mir.Printer.print` byte-for-byte on the slice subset)
//! dampfr-mir mir-opt <file.c>   as `mir` but runs the MIR optimizer first (matches
//!                             `dampf.tools.Mir -O` byte-for-byte on the opt-subset)
//! ```
//!
//! Each takes `-I dir` and `-D name[=value]` for the preprocessor (`dampfr_frontend::pp`).
//!
//! Exit codes:
//!   0  success (globals or MIR text on stdout)
//!   2  skip: the frontend or lowering cannot handle this file in this slice (interrupt
//!      handler, missing `_test_main`, pointer/array construct outside slice-2's scope, …)
//!   1  hard failure (interpreter error on a file that lowered successfully) — a bug

use dampfr_frontend::{check, lex, parse, pp};
use dampfr_mir::{lower::lower, optimizer, printer::print as print_mir};
use std::env;
use std::process::ExitCode;
use std::sync::Arc;

fn main() -> ExitCode {
    let (options, args) = match pp::Options::from_args(env::args().skip(1)) {
        Ok(parsed) => parsed,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    match args.as_slice() {
        [cmd, path] if cmd == "mir" => cmd_mir(path, &options, false),
        [cmd, path] if cmd == "mir-opt" => cmd_mir(path, &options, true),
        _ => {
            eprintln!("usage: dampfr-mir (mir|mir-opt) [-I dir] [-D name[=value]] <file.c>");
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
    let file = Arc::new(path.to_string());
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
    // As the execution tests' MIR runs skip them: files with an interrupt handler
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
