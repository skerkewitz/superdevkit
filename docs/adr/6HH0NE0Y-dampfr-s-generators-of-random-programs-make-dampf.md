# ADR-6HH0NE0Y: dampfr's generators of random programs make dampf's programs, held to a fixture of their hashes

**Context.** RandomProgramTest checks dampf with programs that four generators draw from `java.util.Random`, a
seed for each program. A failure names its seed, and the seed is how a program is found again, in a bug report or
in `dev/random_soak.sh`'s log. The test port moves the generators to Rust (batch 5 of `docs/test-migration.md`),
with a copy of `java.util.Random` that gives Java's numbers (`dampfr_frontend::java_random`). A port that draws
one number in another order, or writes one character differently, makes other programs from the same seeds, and
nothing would notice: the programs would still be valid and still pass. Once dampf is gone (ADR-6HBNK8N7) there
is no Java generator left to compare with. When the plan of batch 5 was approved, the user accepted the proposal
to hold the generators to a fixture written from dampf (2026-12-17).

**Decision.** `compiler/dampfr/codegen/tests/random-programs.txt` holds, for each of the four generators and the
seeds 1 to 50, the FNV-1a (64 bits) of the program's text as RandomProgramTest makes it, with LF line ends. It is
written once from dampf by `codegen/java-side/RandomHashes.java` and never edited by hand. A test of
`codegen/tests/random.rs` makes the same programs with dampfr's generators and fails on the first hash that
differs, naming the generator and the seed.

**Alternatives.**
- The programs' text as the fixture: 200 programs, several hundred kilobytes, for what a hash says as well.
- A gate that compares the two generators while dampf exists: it would go with dampf, and after that the seeds
  could drift unnoticed.
- No fixture, the generators only reviewed against Java: a wrong order of draws is easy to miss and gives valid
  programs.

**Consequences.** A seed names the same program in dampf and in dampfr, before and after dampf is gone. A
generator can still change, but only on purpose: the change rewrites the fixture's lines of that generator, from
the new generator, in the same pull request, and says why. FNV-1a is no protection against a deliberate collision,
which nobody has a reason to make here.
