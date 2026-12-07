//! Thin CLI: `dampf-rs <subcommand> <file.c>`.
//!
//! `tokens <file.c>` prints the token stream (debug).
//! `ast-dump <file.c>` prints the typed AST (not yet wired).

use std::env;
use std::fs;
use std::process::ExitCode;
use std::rc::Rc;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, path] if cmd == "tokens" => cmd_tokens(path),
        [cmd, path] if cmd == "ast-dump" => {
            eprintln!("ast-dump: not yet implemented (lexer only so far)");
            let _ = path;
            ExitCode::from(2)
        }
        _ => {
            eprintln!("usage: dampf-rs <tokens|ast-dump> <file.c>");
            ExitCode::from(2)
        }
    }
}

fn cmd_tokens(path: &str) -> ExitCode {
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read {path}: {e}");
            return ExitCode::from(1);
        }
    };
    let file = Rc::new(path.to_string());
    match dampf_rs::lex::lex(&src, file) {
        Ok(toks) => {
            for t in &toks {
                println!("{} {:?}", t.pos, t.kind);
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{}: lex error: {}", e.pos, e.msg);
            ExitCode::from(1)
        }
    }
}
