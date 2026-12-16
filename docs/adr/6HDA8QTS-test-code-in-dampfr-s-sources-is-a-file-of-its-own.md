# ADR-6HDA8QTS: Test code in dampfr's sources is a file of its own and not counted as code

**Context.** `dampfrOwnCoverage` holds each crate of dampfr to a floor for the share of its lines that its own
tests run, and the floors only rise (ADR-6HBRXJ9A). Its rule leaves out the files of the tests: those in a
`tests/` folder and those named `tests.rs`. But 49 of the 60 test modules in the crates' `src` folders were
blocks inside the source file they test (`#[cfg(test)] mod tests { ... }`), and only 11 were files of their own
(`mod tests;` with the module in `tests.rs`). The lines of those 49 blocks counted as code, and as code that
ran, since a test runs its own lines. So the shares were too high, and a test written inside a source file
raised its crate's share by its own lines as well. This came up while porting Java's tests (ADR-6HBNK8N7); the
port pull requests already put their tests in `tests/` folders.

**Decision.** A test module in a crate's `src` is a file of its own, never a block inside its source.

- The 49 modules move unchanged into `tests.rs` next to their source (`foo.rs` gets `foo/tests.rs`, a `mod.rs`
  the `tests.rs` beside it), as the other 11 already were. Lines of code lose the module's indentation; lines
  inside a string keep theirs, so no test's data changes.
- The Gradle task `dampfrTestsApart`, part of `check`, fails when a source file in `src` has a
  `#[cfg(test)]` module with a body, and names the file and line.
- `dampfrOwnCoverage` keeps its rule as it is: it reads no Rust, it only leaves out files by their names.
- The floors drop once, to what `dampfrOwnCoverage` then measures: asm 88.3 %, codegen 83.2 %, emu 33.0 %,
  frontend 74.4 %, mir 77.8 %. They drop because test lines no longer count as code, not because anything is
  less tested: every test still runs. From then on they only rise again, as ADR-6HBRXJ9A says.
- The aims, the shares the gates' programs reach, are measured again with `dampfrCoverage` under the same rule:
  asm 90.0 %, codegen 95.1 %, emu 96.8 %, frontend 97.6 %, mir 92.7 %, all of dampfr 94.2 % (it was 94.6 % with
  the test lines).

**Alternatives.**
- Leave the files as they are and have the coverage task leave out the lines of the test modules: it would have
  to find them by reading the Rust in the build script, and so would every report that counts lines.
- Keep counting the test lines: the shares stay too high, and a test raises them twice.

**Consequences.** A test inside a source file fails the build; it goes into `tests.rs` or into the crate's
`tests/` folder. The floors and the aims in `compiler/dampfr/coverage-floors.txt`, `docs/test-migration.md` and
`docs/testing.md` are the new ones; the shares in records and pull requests before this one counted the test
lines. This amends ADR-6HBRXJ9A.
