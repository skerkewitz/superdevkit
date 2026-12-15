# ADR-6H9CK2D1: Mutation testing of dampfr runs by hand, with cargo-mutants and a test against dampf's files

**Context.** The gates compare dampfr's output with dampf's on hundreds of programs, and dampfr has more than
500 unit tests. Neither says which of dampfr's code no test would miss if it were wrong. Mutation testing
says that: it changes the code in small ways (a `<` for a `<=`, a condition turned around, a match arm
deleted), one change at a time, and runs the tests; a change that no test notices marks a gap, or code
that does nothing. dampfr has about 16,000 such changes, and each needs a build and a test run.

**Decision.** `./gradlew dampfrMutants` runs cargo-mutants (a pinned version, installed by the task into the
build folder, not on the machine) on the lines changed since `origin/develop`, or on a crate or a file
that a property names. It runs the unit tests and one test more, `against_dampf` in codegen, which
compiles 30 programs and compares their ROMs and timing reports with dampf's. The 30 are those that run
the most of dampfr's code in the least time: they run 96 % of the lines that all execution tests and
fixtures run, in a tenth of their time. The test is ignored in the normal runs, and the task is not part
of `check`: it is a report for reading, like `dampfrCoverage`.

**Alternatives.**

- All gates for each change: seven minutes a change, hours for a few dozen.
- Only the unit tests: they miss what is wrong in the code dampfr writes, which is what matters, and most
  of the passes' code has no unit test of its own.
- In CI, for the changed lines of a pull request: a pull request of dampfr often changes hundreds of lines,
  hours of CI; and a missed change asks for a person to judge it, not for a red build.

**Consequences.** A file of a few hundred lines takes a few minutes. A missed change is a test to write or
code to look at: the first run, on the loop pass `licm.rs`, missed 4 of 40, places where a load may be moved
out of a loop past a call or a pointer that could change it. When the programs change, the list in
`codegen/mutants-programs.txt` can be chosen again in the same way.
