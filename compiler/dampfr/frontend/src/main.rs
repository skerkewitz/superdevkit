//! Thin CLI: `dampfr-frontend <subcommand> [-I dir] [-D name[=value]] [--headers-dir dir] <file.c>`.
//!
//! `preprocess` prints the preprocessed text ([`dampfr_frontend::pp`]).
//! `tokens` prints the token stream (debug).
//! `ast-dump` prints the typed AST in the dump format for diffing against Java.

use dampfr_frontend::pp::{self, Options};
use std::env;
use std::process::ExitCode;
use std::sync::Arc;

fn main() -> ExitCode {
    let (options, args) = match Options::from_args(env::args().skip(1)) {
        Ok(parsed) => parsed,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let [cmd, path] = args.as_slice() else { return usage() };
    let run = match cmd.as_str() {
        "preprocess" => |text: String, _: &str| Ok(text),
        "tokens" => tokens,
        "ast-dump" => ast_dump,
        _ => return usage(),
    };
    match pp::preprocess(path, &options).map_err(|e| e.to_string()).and_then(|text| run(text, path)) {
        Ok(out) => {
            print!("{out}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}

fn usage() -> ExitCode {
    eprintln!("usage: dampfr-frontend <preprocess|tokens|ast-dump> [-I dir] [-D name[=value]] [--headers-dir dir] <file.c>");
    ExitCode::from(2)
}

fn tokens(text: String, path: &str) -> Result<String, String> {
    let toks = dampfr_frontend::lex::lex(&text, Arc::new(path.to_string())).map_err(|e| format!("{}: lex error: {}", e.pos, e.msg))?;
    Ok(toks.iter().map(|t| format!("{} {:?}\n", t.pos, t.kind)).collect())
}

fn ast_dump(text: String, path: &str) -> Result<String, String> {
    let toks = dampfr_frontend::lex::lex(&text, Arc::new(path.to_string())).map_err(|e| format!("{}: lex error: {}", e.pos, e.msg))?;
    let mut prog = dampfr_frontend::parse::parse(toks).map_err(|e| format!("{}: parse error: {}", e.pos, e.msg))?;
    dampfr_frontend::check::check(&mut prog).map_err(|e| format!("{}: check error: {}", e.pos, e.msg))?;
    Ok(dampfr_frontend::dump::dump(&prog))
}

#[allow(dead_code)]
fn map_base_to_type(base: &str) -> Option<dampfr_frontend::ast::Type> {
    use dampfr_frontend::ast::{Type, I8, U8, I16, U16, I32, U32};
    let it = match base {
        "uint8_t" => U8, "int8_t" => I8,
        "uint16_t" => U16, "int16_t" => I16,
        "uint32_t" => U32, "int32_t" => I32,
        "bool" | "_Bool" => U8,
        _ => return None,
    };
    Some(Type::Int(it))
}
