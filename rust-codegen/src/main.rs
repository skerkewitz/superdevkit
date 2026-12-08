//! `rust-codegen` CLI: slice-1 ships only the LIR text round-trip entry point.
//!
//! ```text
//! rust-codegen lir-text <file.s>   parse the file as LIR, print it back
//! ```
//!
//! Exit codes mirror the `rust-mir` pattern: `0` success (text on stdout); `2` skip (the file
//! is outside the current slice's handling); `1` hard failure (message on stderr). Slice-1 has
//! no `rom` subcommand yet; the Gradle `rustRomDiff` task sees exit `2` on every exec test.

use std::process::ExitCode;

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
        Some("rom") => {
            // Not implemented in slice-1: no MIR→LIR selection, no RomBuilder yet. Exit 2 so
            // the Gradle rustRomDiff harness reports it as 'both sides skipped' until slice-2+.
            eprintln!("rust-codegen: 'rom' is not implemented in slice-1 (see JOURNAL.md)");
            ExitCode::from(2)
        }
        Some(other) => {
            eprintln!("rust-codegen: unknown subcommand '{other}' (expected 'lir-text' or 'rom')");
            ExitCode::from(1)
        }
        None => {
            eprintln!("usage: rust-codegen <subcommand> [args]");
            eprintln!("  lir-text <file.s>   parse LIR text, print it back");
            eprintln!("  rom <file.c>        (not yet implemented in slice-1)");
            ExitCode::from(1)
        }
    }
}

fn run_lir_text(path: &str) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let unit = rust_codegen::lir::parser::parse(&text)?;
    Ok(rust_codegen::lir::printer::print(&unit))
}
