//! The execution tests: every program of `compiler/dampf/src/test/resources/exec` runs on the PC, built by clang,
//! and all its globals after `test_main` are the reference (ADR-6FD2DGP0). They must be the same in dampfr-mir's
//! interpreter, before and after the passes (`runner::mir`; not for a program with interrupt handlers), and on the
//! SNES, built by dampfr and run in dampfr-emu. There every call must lie within the static bounds of the timing
//! report and its DAMPF_BUDGET, measured in the emulator, and a program with interrupt handlers runs again under
//! the check of what an interrupt may touch (`runner::interrupts`). `dampf.exec.ExecutionTest`; the program is
//! built once, with dampfr's only code generator, the one from MIR (ADR-6HFM8VQA). `DAMPFR_EXEC=name` runs only
//! that program.

mod runner;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use runner::{interrupts, mir, observed, pc, snes, timing};

fn programs() -> Vec<PathBuf> {
    let only = std::env::var("DAMPFR_EXEC").ok();
    let dir = runner::top().join("compiler/dampf/src/test/resources/exec");
    let mut programs: Vec<PathBuf> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "c"))
        .filter(|p| only.as_ref().is_none_or(|o| p.file_stem().unwrap() == o.as_str()))
        .collect();
    programs.sort();
    programs
}

/// What differs between the PC and the SNES for one program, or why it could not run.
fn check(source: &Path, work: &Path) -> Result<(), String> {
    std::fs::create_dir_all(work).unwrap();
    let program = runner::front_end(source)?;
    let globals = observed::of(&program);
    let built = snes::build(source, work)?;
    let on_pc = pc::wrap(&pc::run(source, "test_main", &globals, work)?, &globals);
    // the MIR interpreter has no interrupts and no hardware registers
    if program.functions.iter().all(|f| f.interrupt.is_none()) {
        same(&on_pc, &mir::run(&program, &globals, false).map_err(|e| format!("MIR interpreter: {e}"))?, "MIR interpreter")?;
        same(&on_pc, &mir::run(&program, &globals, true).map_err(|e| format!("optimised MIR: {e}"))?, "optimised MIR")?;
    }
    let (on_snes, _) = snes::run(&built, &globals)?;
    same(&on_pc, &on_snes, "SNES")?;
    timing::check(&built, &program).map_err(|e| format!("timing: {e}"))?;
    if program.functions.iter().any(|f| f.interrupt.is_some()) {
        if let Some(wrong) = interrupts::run(&built, interrupts::Mode::Hardware)?.wrong {
            return Err(format!("interrupts: {wrong}"));
        }
    }
    Ok(())
}

/// Whether the values of `what` are the PC's; the first that are not, if any.
fn same(on_pc: &pc::Values, got: &pc::Values, what: &str) -> Result<(), String> {
    let differ: Vec<String> = on_pc.iter().zip(got).filter(|(a, b)| a != b)
        .map(|((path, pc), (_, other))| format!("{path}: PC {pc}, {what} {other}")).collect();
    if differ.is_empty() {
        return Ok(());
    }
    Err(format!("{} of {} values differ on the {what}: {}", differ.len(), on_pc.len(), differ.iter().take(8).cloned().collect::<Vec<_>>().join("; ")))
}

#[test]
fn every_program_has_the_same_globals_on_the_pc_and_the_snes() {
    let programs = programs();
    assert!(!programs.is_empty(), "no programs");
    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("exec");
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).min(programs.len());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let Some(source) = programs.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                let name = source.file_stem().unwrap().to_string_lossy().to_string();
                if let Err(e) = check(source, &work.join(&name)) {
                    failures.lock().unwrap().push(format!("{name}: {e}"));
                }
            });
        }
    });
    let mut failures = failures.into_inner().unwrap();
    failures.sort();
    println!("{} programs, {} fail", programs.len(), failures.len());
    assert!(failures.is_empty(), "{} of {} programs fail:\n{}", failures.len(), programs.len(), failures.join("\n"));
}
