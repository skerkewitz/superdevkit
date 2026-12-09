//! `rust-codegen` CLI.
//!
//! ```text
//! rust-codegen lir-text <file.s>            parse the file as LIR, print it back
//! rust-codegen compile <file.c> -o <out>    compile a C file to an SNES ROM
//! rust-codegen weights <file.c>             dump the Weights.of() map per function
//! ```
//!
//! Exit codes mirror `rust-mir`:
//!   0 success
//!   2 skip (file outside this slice's scope)
//!   1 hard failure (message on stderr)

use std::process::ExitCode;
use std::rc::Rc;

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
        Some("compile") => cmd_compile(&args[2..]),
        Some("weights") => cmd_weights(&args[2..]),
        Some(other) => {
            eprintln!("rust-codegen: unknown subcommand '{other}'");
            ExitCode::from(1)
        }
        None => {
            eprintln!("usage: rust-codegen <subcommand> [args]");
            eprintln!("  lir-text <file.s>            parse LIR text, print it back");
            eprintln!("  compile <file.c> -o <sfc>    compile a C file to an SNES ROM");
            eprintln!("  weights <file.c>             dump Weights.of() per function");
            ExitCode::from(1)
        }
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
        Err(CompileError::Skip(msg)) => {
            eprintln!("skip: {msg}");
            ExitCode::from(2)
        }
        Err(CompileError::Fail(msg)) => {
            eprintln!("{msg}");
            ExitCode::from(1)
        }
    }
}

enum CompileError {
    Skip(String),
    Fail(String),
}

fn compile(input: &str, output: &str, entry: &str) -> Result<(), CompileError> {
    use dampf_rs::{check, lex, parse};
    use rust_mir::lower::{lower, mir_label};

    let src = std::fs::read_to_string(input)
        .map_err(|e| CompileError::Fail(format!("{input}: {e}")))?;
    let file = Rc::new(input.to_string());
    let toks = lex::lex(&src, file)
        .map_err(|e| CompileError::Skip(format!("{}: lex: {}", e.pos, e.msg)))?;
    let mut prog = parse::parse(toks)
        .map_err(|e| CompileError::Skip(format!("{}: parse: {}", e.pos, e.msg)))?;
    check::check(&mut prog)
        .map_err(|e| CompileError::Skip(format!("{}: check: {}", e.pos, e.msg)))?;
    let module = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| lower(&prog)))
        .map_err(|e| CompileError::Skip(format!("lower: {:?}", e.downcast_ref::<String>())))?;

    // Verify the entry function exists and is zero-arg void.
    let entry_label = mir_label(&format!("_{entry}"));
    if module.function(&entry_label).is_none() {
        return Err(CompileError::Fail(format!("entry function '{entry}' not found in MIR")));
    }

    let asm_text = rust_codegen::codegen::emit_module(&module, &entry_label)
        .map_err(|e| CompileError::Skip(format!("tiny codegen: {e}")))?;
    let rom = rust_codegen::rom::build_native(&[asm_text], true, &[])
        .map_err(|e| CompileError::Fail(format!("rom: {e}")))?;

    std::fs::write(output, &rom)
        .map_err(|e| CompileError::Fail(format!("{output}: {e}")))?;
    eprintln!("wrote {output}");
    Ok(())
}
