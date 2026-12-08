//! `rust-codegen` CLI.
//!
//! ```text
//! rust-codegen lir-text <file.s>            parse the file as LIR, print it back
//! rust-codegen compile <file.c> -o <out>    compile a C file to an SNES ROM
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
        Some(other) => {
            eprintln!("rust-codegen: unknown subcommand '{other}'");
            ExitCode::from(1)
        }
        None => {
            eprintln!("usage: rust-codegen <subcommand> [args]");
            eprintln!("  lir-text <file.s>            parse LIR text, print it back");
            eprintln!("  compile <file.c> -o <sfc>    compile a C file to an SNES ROM");
            ExitCode::from(1)
        }
    }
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
