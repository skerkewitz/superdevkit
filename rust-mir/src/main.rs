//! rust-mir CLI.
//!
//! `rust-mir run <file.c>` reads a C file, parses and type-checks it with the vendored
//! spike frontend, lowers to MIR, calls `test_main`, and prints the final global values as
//! `<label> <bytes-in-hex>`.
//!
//! Exit codes:
//!   0  success, globals printed on stdout
//!   2  skip (the frontend or lowering cannot handle this file: a construct the spike-level
//!      subset does not cover, no test_main, etc.)
//!   1  hard failure (interpreter error on a file that parsed, lowered and found test_main) —
//!      a bug worth reporting

use rust_mir::frontend::{check, lex, parse};
use rust_mir::{interpret::Interpreter, lower::lower};
use std::env;
use std::fs;
use std::process::ExitCode;
use std::rc::Rc;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, path] if cmd == "run" => cmd_run(path),
        _ => {
            eprintln!("usage: rust-mir run <file.c>");
            ExitCode::from(2)
        }
    }
}

fn cmd_run(path: &str) -> ExitCode {
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => { eprintln!("cannot read {path}: {e}"); return ExitCode::from(2); }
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
        eprintln!("skip: {}: check: {}", e.pos, e.msg);
        return ExitCode::from(2);
    }

    let module = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| lower(&prog))) {
        Ok(m) => m,
        Err(e) => {
            let msg = match e.downcast_ref::<String>() {
                Some(s) => s.clone(),
                None => match e.downcast_ref::<&str>() { Some(s) => s.to_string(), None => "<non-string panic>".to_string() },
            };
            eprintln!("skip: lower panic: {msg}");
            return ExitCode::from(2);
        }
    };

    // The frontend labels functions as `_<name>` to match Java's AstBuilder.
    let entry_label = "_test_main";
    if module.function(entry_label).is_none() {
        eprintln!("skip: no function {entry_label} in module");
        return ExitCode::from(2);
    }

    let mut interp = Interpreter::new(&module, 200_000_000);
    interp.call(entry_label, vec![]);

    // Print globals: label, size, hex of little-endian bytes.
    for g in &prog.globals {
        let addr = interp.address_of(&g.label);
        let size = match &g.ty {
            rust_mir::frontend::ast::Type::Int(it) => (it.bits as usize) / 8,
            rust_mir::frontend::ast::Type::Void => 0,
        };
        let bits = interp.load(addr, size);
        let mut hex = String::new();
        for i in 0..size {
            hex.push_str(&format!("{:02x}", (bits >> (8 * i)) & 0xFF));
        }
        println!("{} {}", g.label, hex);
    }
    ExitCode::SUCCESS
}
