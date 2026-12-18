//! `superdevkit-gfx tiles|tiles2|tiles8|palette|mode7 picture.png NAME out_dir [FIRST]`: what `superdevkit png`
//! does, in Rust. It writes `out_dir/NAME.h` and `out_dir/NAME.c`; on a picture it cannot take it prints the
//! message after "error: " and ends with 1, on wrong arguments with 2.

use std::path::Path;
use std::process::ExitCode;

use superdevkit_gfx::{Mode, convert};

const ARGUMENTS: &str = "tiles|tiles2|tiles8|palette|mode7 picture.png NAME out_dir [FIRST]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 4 && args.len() != 5 {
        eprintln!("usage: superdevkit-gfx {ARGUMENTS}");
        return ExitCode::from(2);
    }
    // the order of the Java's checks: the mode, the number, then whether the mode takes one
    let wrong = |why: String| {
        eprintln!("error: png {ARGUMENTS}: {why}");
        ExitCode::from(2)
    };
    let Some(mode) = Mode::parse(&args[0]) else {
        return wrong(format!("no mode '{}'", args[0]));
    };
    let first = match args.get(4).map(|f| f.parse::<i32>()) {
        None => 1,
        Some(Ok(first)) => first,
        Some(Err(_)) => return wrong(format!("FIRST is a number, not '{}'", args[4])),
    };
    if args.len() == 5 && mode != Mode::Mode7 {
        return wrong("only mode7 takes a first colour".to_string());
    }
    match convert(mode, Path::new(&args[1]), &args[2], Path::new(&args[3]), i64::from(first)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
