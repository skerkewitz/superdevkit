//! rust-mir CLI.
//!
//! ```text
//! rust-mir run <file.c>       reads a C file, lowers to MIR, calls `_test_main`, prints the
//!                             final value of every scalar global as `<label> <bytes-in-hex>`
//! rust-mir mir <file.c>       reads a C file, lowers to MIR, prints the MIR as text (matches
//!                             `dampf.mir.Printer.print` byte-for-byte on the slice subset)
//! rust-mir mir-opt <file.c>   as `mir` but runs the MIR optimizer first (matches
//!                             `dampf.tools.Mir -O` byte-for-byte on the opt-subset)
//! ```
//!
//! Exit codes:
//!   0  success (globals or MIR text on stdout)
//!   2  skip: the frontend or lowering cannot handle this file in this slice (interrupt
//!      handler, missing `_test_main`, pointer/array construct outside slice-2's scope, …)
//!   1  hard failure (interpreter error on a file that lowered successfully) — a bug

use dampf_rs::ast::Type;
use dampf_rs::{check, lex, parse};
use rust_mir::{interpret::Interpreter, lower::lower, optimizer, printer::print as print_mir};
use std::env;
use std::fs;
use std::process::ExitCode;
use std::rc::Rc;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, path] if cmd == "run" => cmd_run(path),
        [cmd, path] if cmd == "mir" => cmd_mir(path, false),
        [cmd, path] if cmd == "mir-opt" => cmd_mir(path, true),
        _ => {
            eprintln!("usage: rust-mir (run|mir|mir-opt) <file.c>");
            ExitCode::from(2)
        }
    }
}

enum Prepared {
    Ok(dampf_rs::ast::Program),
    Skip(String),
}

fn prepare(path: &str) -> Prepared {
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => return Prepared::Skip(format!("cannot read {path}: {e}")),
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
    Prepared::Ok(prog)
}

fn lower_or_skip(prog: &dampf_rs::ast::Program) -> Result<rust_mir::mir::Module, String> {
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

fn cmd_mir(path: &str, optimize: bool) -> ExitCode {
    let prog = match prepare(path) {
        Prepared::Ok(p) => p,
        Prepared::Skip(m) => {
            eprintln!("skip: {m}");
            return ExitCode::from(2);
        }
    };
    // Mirror MirText.java's skip rules: files with an interrupt handler
    // (`[[dampf::interrupt(...)]]`) exit 2, and files without a defined test_main exit 2.
    if prog.has_interrupt_handler {
        eprintln!("skip: program has an interrupt handler (DAMPF_INTERRUPT)");
        return ExitCode::from(2);
    }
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

fn cmd_run(path: &str) -> ExitCode {
    let prog = match prepare(path) {
        Prepared::Ok(p) => p,
        Prepared::Skip(m) => {
            eprintln!("skip: {m}");
            return ExitCode::from(2);
        }
    };
    if prog.has_interrupt_handler {
        eprintln!("skip: program has an interrupt handler (DAMPF_INTERRUPT)");
        return ExitCode::from(2);
    }
    let module = match lower_or_skip(&prog) {
        Ok(m) => m,
        Err(m) => {
            eprintln!("skip: lower: {m}");
            return ExitCode::from(2);
        }
    };

    // Require a defined `test_main` in the source — matches MirGlobals.java. Lower translates
    // dampf-rs' `_f_test_main` to `_test_main`, same as Java's AstBuilder.
    if !prog.functions.iter().any(|f| f.name == "test_main" && f.body.is_some()) {
        eprintln!("skip: no test_main defined");
        return ExitCode::from(2);
    }
    let entry_label = "_test_main";

    let mut interp = Interpreter::new(&module, 200_000_000);
    interp.call(entry_label, vec![]);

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
        let mir_name = rust_mir::lower::mir_label(&g.label);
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
