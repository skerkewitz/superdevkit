//! Thin CLI: `dampf-rs <subcommand> <file.c>`.
//!
//! `tokens <file.c>` prints the token stream (debug).
//! `ast-dump <file.c>` prints the typed AST in the dump format for diffing against Java.

use std::env;
use std::fs;
use std::process::ExitCode;
use std::rc::Rc;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, path] if cmd == "tokens" => cmd_tokens(path),
        [cmd, path] if cmd == "ast-dump" => cmd_ast_dump(path),
        _ => {
            eprintln!("usage: dampf-rs <tokens|ast-dump> <file.c>");
            ExitCode::from(2)
        }
    }
}

fn read(path: &str) -> Option<(String, Rc<String>)> {
    match fs::read_to_string(path) {
        Ok(s) => Some((s, Rc::new(path.to_string()))),
        Err(e) => { eprintln!("cannot read {path}: {e}"); None }
    }
}

fn cmd_tokens(path: &str) -> ExitCode {
    let Some((src, file)) = read(path) else { return ExitCode::from(1) };
    match dampf_rs::lex::lex(&src, file) {
        Ok(toks) => {
            for t in &toks { println!("{} {:?}", t.pos, t.kind); }
            ExitCode::SUCCESS
        }
        Err(e) => { eprintln!("{}: lex error: {}", e.pos, e.msg); ExitCode::from(1) }
    }
}

fn cmd_ast_dump(path: &str) -> ExitCode {
    let Some((src, file)) = read(path) else { return ExitCode::from(1) };
    let toks = match dampf_rs::lex::lex(&src, (*file).clone().into()) {
        Ok(t) => t,
        Err(e) => { eprintln!("{}: lex error: {}", e.pos, e.msg); return ExitCode::from(1); }
    };
    let mut prog = match dampf_rs::parse::parse(toks) {
        Ok(p) => p,
        Err(e) => { eprintln!("{}: parse error: {}", e.pos, e.msg); return ExitCode::from(1); }
    };
    if let Err(e) = dampf_rs::check::check(&mut prog) {
        eprintln!("{}: check error: {}", e.pos, e.msg);
        return ExitCode::from(1);
    }
    print!("{}", dampf_rs::dump::dump(&prog));
    ExitCode::SUCCESS
}

#[allow(dead_code)]
fn map_base_to_type(base: &str) -> Option<dampf_rs::ast::Type> {
    use dampf_rs::ast::{Type, I8, U8, I16, U16, I32, U32};
    let it = match base {
        "uint8_t" => U8, "int8_t" => I8,
        "uint16_t" => U16, "int16_t" => I16,
        "uint32_t" => U32, "int32_t" => I32,
        "bool" | "_Bool" => U8,
        _ => return None,
    };
    Some(Type::Int(it))
}
