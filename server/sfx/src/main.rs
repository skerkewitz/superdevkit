//! `superdevkit-sfx assets/sfx/sfx.json NAME out_dir`: what `superdevkit sfx` does, in Rust. It writes
//! `out_dir/NAME.c` and `NAME.h` and prints the same lines; on an error it prints each message after
//! "error: " and ends with 1.

use std::path::Path;
use std::process::ExitCode;

use superdevkit_sfx::bank::{self, Room};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 3 {
        eprintln!("usage: superdevkit-sfx assets/sfx/sfx.json NAME out_dir");
        return ExitCode::from(2);
    }
    let (json, name, out) = (Path::new(&args[0]), &args[1], Path::new(&args[2]));
    let built = match bank::build(json, name, &Room::alone()) {
        Ok(b) => b,
        Err(bank::Failure(messages)) => {
            for m in messages {
                eprintln!("error: {m}");
            }
            return ExitCode::FAILURE;
        }
    };
    let written = std::fs::create_dir_all(out)
        .and_then(|()| write_atomically(&out.join(format!("{name}.h")), &built.header))
        .and_then(|()| write_atomically(&out.join(format!("{name}.c")), &built.source));
    if let Err(e) = written {
        eprintln!("error: {e}");
        return ExitCode::FAILURE;
    }
    println!("superdevkit sfx: {}/{name}.c and .h", args[2]);
    for line in built.lines {
        println!("  {line}");
    }
    ExitCode::SUCCESS
}

/// Writes a file beside it and renames it over, so that a build never reads half of it.
fn write_atomically(path: &Path, text: &str) -> std::io::Result<()> {
    let temp = path.with_extension("tmp-sfx");
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, path)
}
