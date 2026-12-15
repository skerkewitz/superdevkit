//! `dampfr` CLI.
//!
//! ```text
//! dampfr --version                   the kit's version, as `dampf --version` prints it
//! dampfr build <arguments>            what `dampf build` does, see dampfr_codegen::driver
//! dampfr check <arguments>            what `dampf check` does: the front end over the files
//! dampfr compile <file.c> -o <out>    compile a C file to an SNES ROM (its assembly and timing beside it)
//! dampfr link <file.s>... -o <out>    assemble and link dampf's assembly to an SNES ROM
//! ```
//!
//! `compile` takes `-I dir` and `-D name[=value]` for the preprocessor. What the comparisons with dampf
//! need to see of the steps in between, `dampfr-dump` prints.
//!
//! Exit codes mirror `dampfr-mir`:
//!   0 success
//!   2 skip (file outside this slice's scope)
//!   1 hard failure (message on stderr)

use std::process::ExitCode;

use dampfr_frontend::pp;
use dampfr_codegen::one_file::{CompileError, front_end};
use dampfr_codegen::program::{self, Options};
use dampfr_codegen::rom::Interrupt;

/// The compiler makes and drops millions of small objects. mimalloc is faster at that than the
/// system's allocator (ADR-6H93K8W0).
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 2 && (args[1] == "--version" || args[1] == "version") {
        // (the kit's version, as dampf prints it: compiler/dampfr/Cargo.toml has the one of build.gradle.kts,
        // which the task dampfrVersion checks)
        println!("dampfr {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if args.get(1).is_some_and(|a| a == "build") {
        return dampfr_codegen::driver::build(&args[2..]);
    }
    if args.get(1).is_some_and(|a| a == "check") {
        return dampfr_codegen::driver::check(&args[2..]);
    }
    let (options, args) = match pp::Options::from_args(args) {
        Ok(parsed) => parsed,
        Err(e) => {
            eprintln!("dampfr: {e}");
            return ExitCode::from(1);
        }
    };
    match args.get(1).map(String::as_str) {
        Some("compile") => cmd_compile(&args[2..], &options),
        Some("link") => cmd_link(&args[2..]),
        Some(other) => {
            eprintln!("dampfr: unknown subcommand '{other}'");
            ExitCode::from(1)
        }
        None => {
            eprintln!("usage: dampfr <subcommand> [args]");
            eprintln!("  --version                    the kit's version");
            eprintln!("  build <arguments>            compile a program as `dampf build` does");
            eprintln!("  check <arguments>            the front end over the files, as `dampf check`");
            eprintln!("  compile <file.c> -o <sfc>    compile a C file to an SNES ROM");
            eprintln!("  link <file.s>... -o <sfc>    assemble and link dampf's assembly");
            ExitCode::from(1)
        }
    }
}

/// `dampfr compile <file.c> -o <out.sfc> [--entry name]`. Entry defaults to `test_main`.
fn cmd_compile(args: &[String], options: &pp::Options) -> ExitCode {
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

    match compile(&input, options, &output, &entry) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => e.report(),
    }
}

fn compile(input: &str, options: &pp::Options, output: &str, entry: &str) -> Result<(), CompileError> {
    // the timing report and the assembly next to the ROM, with the names dampf gives them
    let base = output.strip_suffix(".sfc").unwrap_or(output);
    let write_report = |text: &str| {
        let path = format!("{base}.timing.txt");
        std::fs::write(&path, text).map_err(|e| format!("{path}: {e}"))
    };
    let assembly = program::compile(front_end(input, options, entry)?, &Options::new(entry), &str::to_string, &write_report)?;
    for warning in &assembly.warnings {
        eprintln!("{warning}");
    }
    for (i, text) in assembly.modules.iter().enumerate() {
        let path = format!("{}.s", dampfr_codegen::rom::module_name(base, i, assembly.modules.len()));
        std::fs::write(&path, text).map_err(|e| CompileError::Fail(format!("{path}: {e}")))?;
    }
    link(&assembly.modules, output, &assembly.interrupts).map_err(CompileError::Fail)?;
    assembly.check_asm()?;
    eprintln!("wrote {output}");
    Ok(())
}

fn link(modules: &[String], output: &str, interrupts: &[Interrupt]) -> Result<(), String> {
    let rom = dampfr_codegen::rom::build_native(modules, true, interrupts).map_err(|e| format!("rom: {e}"))?;
    std::fs::write(output, &rom).map_err(|e| format!("{output}: {e}"))
}

/// `dampfr link <file.s>... -o <out.sfc>`: the assembly modules of one program, as dampf (or
/// `compile`) wrote them, to a ROM. The interrupts with a handler are those whose handler a module
/// exports for the runtime's entry stubs.
fn cmd_link(args: &[String]) -> ExitCode {
    let [inputs @ .., flag, output] = args else {
        eprintln!("usage: dampfr link <file.s>... -o <out.sfc>");
        return ExitCode::from(1);
    };
    if flag != "-o" || inputs.is_empty() {
        eprintln!("usage: dampfr link <file.s>... -o <out.sfc>");
        return ExitCode::from(1);
    }
    let modules: Result<Vec<String>, String> = inputs.iter()
        .map(|p| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))).collect();
    let linked = modules.and_then(|m| {
        let handles = |label: &str| m.iter().any(|text| text.lines().any(|l| l.starts_with(&format!("{label} = "))));
        let interrupts: Vec<Interrupt> = [(Interrupt::NMI, "dampf_nmi_handler"), (Interrupt::IRQ, "dampf_irq_handler")]
            .into_iter().filter(|(_, label)| handles(label)).map(|(i, _)| i).collect();
        link(&m, output, &interrupts)
    });
    match linked {
        Ok(()) => {
            eprintln!("wrote {output}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}
