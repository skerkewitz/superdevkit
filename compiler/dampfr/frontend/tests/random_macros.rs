//! Random macro programs (`dampf.frontend.pp.RandomMacros`): the generator makes dampf's programs, seed for seed,
//! which `random-macros.txt` holds for the seeds 1 to 300 (ADR-6HH0NE0Y), and dampfr's preprocessor gives clang's
//! tokens on them (`dampf.frontend.pp.RandomMacrosTest`).

#[path = "random_macros/generator.rs"]
mod generator;
mod support;

use std::path::Path;
use std::process::Command;

use dampfr_frontend::pp;
use generator::RandomMacros;

/// FNV-1a, 64 bits, of the text's UTF-8 bytes: what the fixture holds of a program.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xCBF2_9CE4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01B3))
}

#[test]
fn the_generator_makes_dampfs_programs() {
    let fixture = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/random-macros.txt")).unwrap();
    let mut checked = 0;
    for line in fixture.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let (seed, hash) = line.split_once(' ').unwrap();
        let seed: i64 = seed.parse().unwrap();
        let program = RandomMacros::new(seed).generate();
        assert_eq!(format!("{:016x}", fnv(&program)), hash, "seed {seed} is another program than dampf's:\n{program}");
        checked += 1;
    }
    assert_eq!(checked, 300);
}

/// The seeds of a run: 1 to 300, or `DAMPFR_PP_RANDOM` programs from the seed `DAMPFR_PP_SEED`.
fn seeds() -> std::ops::Range<i64> {
    let number = |name: &str, default: i64| std::env::var(name).map_or(default, |v| v.parse().unwrap_or_else(|_| panic!("{name}={v} is no number")));
    let first = number("DAMPFR_PP_SEED", 1);
    first..first + number("DAMPFR_PP_RANDOM", 300)
}

/// What is wrong with the program of this seed, if anything: the first line says what, the rest is the program
/// and both texts.
fn check(folder: &Path, seed: i64) -> Result<(), String> {
    let program = RandomMacros::new(seed).generate();
    let path = support::write(folder, &format!("macros{seed}.c"), &program);
    let clang = Command::new("clang").args(["-E", "-std=c99", "-nostdinc", "-undef", "-D__DAMPF__=1", "-w", &path]).output()
        .map_err(|e| format!("clang does not run ({e}); the test needs it"))?;
    let ours = match pp::preprocess(&path, &pp::Options::default()) {
        Ok(text) => text,
        Err(e) if clang.status.success() => return Err(format!("dampfr failed where clang did not: {e}\n{program}")),
        Err(_) => return Ok(()),
    };
    if !clang.status.success() {
        return Err(format!("clang failed where dampfr did not: {}\n{program}", String::from_utf8_lossy(&clang.stderr)));
    }
    let theirs = String::from_utf8(clang.stdout).unwrap();
    let context = format!("\n{program}\n--- clang:\n{theirs}\n--- dampfr:\n{ours}");
    let a = support::placed(&theirs, &path).map_err(|e| format!("clang's text: {e}{context}"))?;
    let b = support::placed(&ours, &path).map_err(|e| format!("dampfr's text: {e}{context}"))?;
    let line = |at: &str| at.rsplit(':').next().unwrap().parse::<u32>().unwrap();
    for (k, (x, y)) in a.iter().zip(&b).enumerate() {
        let ((x_at, x), (y_at, y)) = (x.split_once(' ').unwrap(), y.split_once(' ').unwrap());
        if x != y {
            return Err(format!("token {k}: clang {x}, dampfr {y}{context}"));
        }
        // at the same line, or later where clang keeps a token on the line of the invocation or comment over
        // several lines before it, which gcc and dampf do not (oracle.rs compares the lines of real code exactly)
        if line(y_at) < line(x_at) {
            return Err(format!("token {k} {x}: line {}, clang's {}{context}", line(y_at), line(x_at)));
        }
    }
    if a.len() != b.len() {
        return Err(format!("clang gives {} tokens, dampfr {}{context}", a.len(), b.len()));
    }
    Ok(())
}

#[test]
fn dampfrs_preprocessor_gives_clangs_tokens() {
    let folder = support::folder("random_macros");
    let seeds: Vec<i64> = seeds().collect();
    let problems = support::in_parallel(&seeds, |&seed| check(&folder, seed));
    // (every failing seed in a line, the first three with their programs)
    let list: Vec<String> = problems.iter().map(|(k, p)| format!("seed {}: {}", seeds[*k], p.lines().next().unwrap())).collect();
    let shown: Vec<String> = problems.iter().take(3).map(|(k, p)| format!("--- seed {}: {p}", seeds[*k])).collect();
    assert!(problems.is_empty(), "{} of {} seeds differ from clang (DAMPFR_PP_SEED=S DAMPFR_PP_RANDOM=1 runs one):\n{}\n\n{}",
        problems.len(), seeds.len(), list.join("\n"), shown.join("\n"));
}
