//! Random macro programs (`dampf.frontend.pp.RandomMacros`): the generator makes dampf's programs, seed for seed,
//! which `random-macros.txt` holds for the seeds 1 to 300, the programs of every build of RandomMacrosTest
//! (ADR-6HH0NE0Y). The test that runs them through dampfr's preprocessor and clang's comes with batch 6 of the test
//! port.

#[path = "random_macros/generator.rs"]
mod generator;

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
