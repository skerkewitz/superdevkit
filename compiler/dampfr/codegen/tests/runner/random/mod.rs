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

/// The PC's side of the programs of these seeds, in batches of [`BATCH`]: for each seed its text and the globals
/// with the PC's values, or why there are none. Each seed has its files in `work/seed<N>`.
pub fn reference(generator: Generator, seeds: &[i64], work: &std::path::Path) -> Vec<(String, Result<(Vec<Observed>, Values), String>)> {
    let mut out = Vec::new();
    for (k, part) in seeds.chunks(BATCH).enumerate() {
        let programs: Vec<(String, String)> = part.iter().map(|&s| (format!("random{s}.c"), generator.program(s))).collect();
        let batch = Batch::run(&programs, &work.join(format!("batch{k}")));
        out.extend(programs.into_iter().map(|(_, text)| text).zip(batch.results));
    }
    out
}
