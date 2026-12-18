//! The generators of random programs (`dampf.exec.RandomProgramTest`'s four) and their programs on the PC in
//! batches (`dampf.exec.RandomReference`). A seed gives the program it gives in dampf: `random-programs.txt` holds
//! the hash of each generator's programs for the seeds 1 to 50, written once from dampf (ADR-6HH0NE0Y).

pub mod copy_program;
pub mod counting_program;
pub mod loop_program;
pub mod program;

use super::observed::Observed;
use super::pc::{Batch, Values};

/// A generator, by the test of RandomProgramTest that uses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Generator {
    /// Version 1: scalars, expressions, short loops (`randomProgramsMatchGcc`).
    Random,
    /// Version 2: arrays, counted loops, helpers, pointers: the optimizer's loop passes (`loopProgramsMatchGcc`).
    Loop,
    /// Version 3: many small counting loops, each called with several starts and bounds (`countingProgramsMatchGcc`).
    Counting,
    /// Version 4: struct copies (`copyProgramsMatchGcc`).
    Copy,
}

impl Generator {
    pub const ALL: [Generator; 4] = [Generator::Random, Generator::Loop, Generator::Counting, Generator::Copy];

    /// The name of dampf's class, as the fixture has it.
    pub fn class(self) -> &'static str {
        match self {
            Generator::Random => "RandomProgram",
            Generator::Loop => "RandomLoopProgram",
            Generator::Counting => "RandomCountingProgram",
            Generator::Copy => "RandomCopyProgram",
        }
    }

    /// The program of a seed, as RandomProgramTest makes it.
    pub fn program(self, seed: i64) -> String {
        match self {
            Generator::Random => program::RandomProgram::new(seed).generate(10, 30),
            Generator::Loop => loop_program::RandomLoopProgram::new(seed).generate(),
            Generator::Counting => counting_program::RandomCountingProgram::new(seed).generate(),
            Generator::Copy => copy_program::RandomCopyProgram::new(seed).generate(),
        }
    }

    /// The seeds of a build: 1 to 50, the copy programs 1 to 20, the loop programs 50 new ones a day from the day's
    /// number times 1,000 (Java's `LocalDate.now().toEpochDay() * 1000`, here the day in UTC). `DAMPFR_RANDOM=N`
    /// runs N programs, `DAMPFR_RANDOM_SEED=S` starts at seed S (Java's `-Prandom` and `-PrandomSeed`).
    pub fn seeds(self) -> std::ops::Range<i64> {
        let count = std::env::var("DAMPFR_RANDOM").ok().and_then(|n| n.parse().ok())
            .unwrap_or(if self == Generator::Copy { 20 } else { 50 });
        let first = std::env::var("DAMPFR_RANDOM_SEED").ok().and_then(|n| n.parse().ok())
            .unwrap_or(if self == Generator::Loop { today() * 1000 } else { 1 });
        first..first + count
    }
}

/// The days since 1970-01-01, in UTC.
pub fn today() -> i64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
    (now.as_secs() / 86_400) as i64
}

/// FNV-1a, 64 bits, of the text's UTF-8 bytes: what the fixture holds of a program.
pub fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xCBF2_9CE4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01B3))
}

/// The fixture: generator (its class), seed, hash.
pub fn fixture() -> Vec<(String, i64, u64)> {
    let path = super::top().join("compiler/dampfr/codegen/tests/random-programs.txt");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let parts: Vec<&str> = l.split_whitespace().collect();
            (parts[0].to_string(), parts[1].parse().unwrap(), u64::from_str_radix(parts[2], 16).unwrap())
        })
        .collect()
}

/// Programs in one build of the PC: more save little, and after a failure all of them run alone.
pub const BATCH: usize = 25;

/// The PC's side of the programs of these seeds, in batches of [`BATCH`], `jobs` batches at once: for each seed its
/// text and the globals with the PC's values, or why there are none. A batch has its files in `work/batch<K>`, kept
/// only if one of its programs failed.
pub fn reference(generator: Generator, seeds: &[i64], work: &std::path::Path, jobs: usize) -> Vec<(String, Result<(Vec<Observed>, Values), String>)> {
    let parts: Vec<&[i64]> = seeds.chunks(BATCH).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs.clamp(1, parts.len().max(1)) {
            scope.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(part) = parts.get(k) else { break };
                let programs: Vec<(String, String)> = part.iter().map(|&s| (format!("random{s}.c"), generator.program(s))).collect();
                let folder = work.join(format!("batch{k}"));
                let batch = Batch::run(&programs, &folder);
                if batch.results.iter().all(Result::is_ok) {
                    let _ = std::fs::remove_dir_all(&folder);
                }
                let texts = programs.into_iter().map(|(_, text)| text);
                done.lock().unwrap().push((k, texts.zip(batch.results).collect::<Vec<_>>()));
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|(k, _)| *k);
    done.into_iter().flat_map(|(_, results)| results).collect()
}

/// Threads for the programs: `DAMPFR_RANDOM_JOBS`, or as many as the machine has.
pub fn jobs() -> usize {
    std::env::var("DAMPFR_RANDOM_JOBS").ok().and_then(|n| n.parse().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get()))
}
