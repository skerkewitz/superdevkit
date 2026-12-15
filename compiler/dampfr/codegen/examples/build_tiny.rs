//! Standalone helper: builds a ROM from a user-module `.s` file (as Java dampf would write
//! it), through the Rust pipeline, and writes it to a path. Used for quick byte-identity
//! checks against Java's output.

use dampfr_codegen::rom::build_native;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: build_tiny <in.s> <out.sfc>");
        std::process::exit(2);
    }
    let input = std::fs::read_to_string(&args[1]).unwrap();
    let rom = build_native(&[input], true, &[]).unwrap();
    std::fs::write(&args[2], rom).unwrap();
    eprintln!("wrote {}", args[2]);
}
