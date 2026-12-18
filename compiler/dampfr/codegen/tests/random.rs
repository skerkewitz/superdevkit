//! Random programs (test layer 3), `dampf.exec.RandomProgramTest`: each runs on the PC (clang), and all its globals
//! must be the same in dampfr-mir's interpreter before and after the passes (with the verifier after each, the
//! ranges checker and the object check) and on the SNES, built by dampfr and run in dampfr-emu, where every call
//! lies within its static bounds. A failure names its seed, how to run it again, and the program.
//!
//! The generators make dampf's programs for the same seed, which the fixture `random-programs.txt` holds
//! (ADR-6HH0NE0Y). Generator 1 (scalars, expressions, short loops) and generator 3 (small counting loops) run the
//! seeds 1 to 50 and generator 4 (struct copies) 1 to 20, the same programs in every build; generator 2 (arrays,
//! counted loops, helpers, pointers) runs 50 new seeds every day, from the day's number (UTC) times 1,000. In the
//! counting programs, a load outside its object that HoistedLoad recognises (Licm hoisting a load out of a loop
//! that may not run) is reported, not a failure. `DAMPFR_RANDOM=N` runs N programs of each,
//! `DAMPFR_RANDOM_SEED=S` starts at seed S.

mod runner;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use runner::observed::Observed;
use runner::pc::Values;
use runner::random::{Generator, fixture, fnv, jobs, reference};
use runner::{hoisted_load, mir, same, snes, timing};

/// A random program is short by construction, but its bodies may call helpers and divide 32-bit values; one that
/// hangs still fails, after 2,000 frames, as in dampf.
const FRAMES: i64 = 2_000;

#[test]
fn the_generators_make_dampfs_programs() {
    let fixture = fixture();
    for g in Generator::ALL {
        let mut checked = 0;
        for (class, seed, hash) in fixture.iter().filter(|(class, _, _)| class == g.class()) {
            assert_eq!(fnv(&g.program(*seed)), *hash, "{class} seed {seed} is another program than dampf's:\n{}", g.program(*seed));
            checked += 1;
        }
        assert_eq!(checked, 50, "{} has {checked} seeds in the fixture", g.class());
    }
}

/// What differs between the PC and dampfr for one program, or why it could not run. With `known`, a load outside
/// its object in the optimised MIR that HoistedLoad recognises is printed and the other checks go on.
fn check(g: Generator, seed: i64, source: &Path, globals: &[Observed], on_pc: &Values, work: &Path, known: bool) -> Result<(), String> {
    let program = runner::front_end(source)?;
    same(on_pc, &mir::run(&program, globals, false).map_err(|e| format!("MIR interpreter: {e}"))?, "MIR interpreter")?;
    match mir::run(&program, globals, true) {
        Ok(optimised) => same(on_pc, &optimised, "optimised MIR")?,
        Err(e) => match hoisted_load::explain(&e, &program, globals, on_pc).filter(|_| known) {
            Some(pass) => println!("{} seed {seed} KNOWN: a load hoisted out of a loop that does not run, its value unused; {pass}: {e}", g.class()),
            None => return Err(format!("optimised MIR: {e}")),
        },
    }
    let built = snes::build(source, work)?;
    let (on_snes, _) = snes::run_for(&built, globals, FRAMES * snes::FRAME)?;
    same(on_pc, &on_snes, "SNES")?;
    timing::check(&built, &program).map_err(|e| format!("timing: {e}"))
}

/// Every program of the generator against the PC; the failures, each with its seed, how to run it again, and the
/// program. Each failure is also printed as one line when it is found (`dev/random_soak.sh` reads them), and a
/// program that passes leaves no files.
fn failures(g: Generator) -> Vec<String> {
    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("random").join(g.class());
    let _ = std::fs::remove_dir_all(&work);
    let seeds: Vec<i64> = g.seeds().collect();
    let programs = reference(g, &seeds, &work, jobs());
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let workers = jobs().min(seeds.len());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let k = next.fetch_add(1, Ordering::Relaxed);
                let (Some(&seed), Some((text, pc))) = (seeds.get(k), programs.get(k)) else { break };
                let folder = work.join(format!("seed{seed}"));
                std::fs::create_dir_all(&folder).unwrap();
                let source = folder.join(format!("random{seed}.c"));
                std::fs::write(&source, text).unwrap();
                let result = pc.as_ref().map_err(|e| format!("PC: {e}"))
                    .and_then(|(globals, on_pc)| check(g, seed, &source, globals, on_pc, &folder, g == Generator::Counting));
                match result {
                    Ok(()) => {
                        let _ = std::fs::remove_dir_all(&folder);
                    }
                    Err(e) => {
                        println!("{} seed {seed} FAILED: {}", g.class(), e.lines().next().unwrap_or(""));
                        failures.lock().unwrap().push((seed, format!(
                            "seed {seed}: {e}\n(again: DAMPFR_RANDOM_SEED={seed} DAMPFR_RANDOM=1 cargo test -p dampfr-codegen --test random {})\nthe program:\n{text}",
                            test_of(g))));
                    }
                }
            });
        }
    });
    let mut failures = failures.into_inner().unwrap();
    failures.sort();
    println!("{}: {} programs, {} fail", g.class(), seeds.len(), failures.len());
    failures.into_iter().map(|(_, f)| f).collect()
}

fn test_of(g: Generator) -> &'static str {
    match g {
        Generator::Random => "random_programs_match_the_pc",
        Generator::Loop => "loop_programs_match_the_pc",
        Generator::Counting => "counting_programs_match_the_pc",
        Generator::Copy => "copy_programs_match_the_pc",
    }
}

#[test]
fn random_programs_match_the_pc() {
    let failures = failures(Generator::Random);
    assert!(failures.is_empty(), "{} programs fail:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn loop_programs_match_the_pc() {
    let failures = failures(Generator::Loop);
    assert!(failures.is_empty(), "{} programs fail:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn counting_programs_match_the_pc() {
    let failures = failures(Generator::Counting);
    assert!(failures.is_empty(), "{} programs fail:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn copy_programs_match_the_pc() {
    let failures = failures(Generator::Copy);
    assert!(failures.is_empty(), "{} programs fail:\n{}", failures.len(), failures.join("\n"));
}

/// The programs of `dev/dampfr_speed.sh`: `DAMPFR_RANDOM` of each generator (100 if not set), written as
/// `random<S>.c`, `loop<S>.c`, `counting<S>.c` and `copy<S>.c` with S from 1 into the folder `DAMPFR_RANDOM_OUT`.
/// The loop program S has the seed 20,000,000 + S, as in the script's Java side before.
#[test]
#[ignore]
fn write_programs() {
    let out = PathBuf::from(std::env::var("DAMPFR_RANDOM_OUT").expect("DAMPFR_RANDOM_OUT: the folder to write to"));
    let count: i64 = std::env::var("DAMPFR_RANDOM").ok().and_then(|n| n.parse().ok()).unwrap_or(100);
    std::fs::create_dir_all(&out).unwrap();
    for (name, g, base) in [("random", Generator::Random, 0), ("loop", Generator::Loop, 20_000_000),
        ("counting", Generator::Counting, 0), ("copy", Generator::Copy, 0)] {
        for s in 1..=count {
            std::fs::write(out.join(format!("{name}{s}.c")), g.program(base + s)).unwrap();
        }
    }
}
