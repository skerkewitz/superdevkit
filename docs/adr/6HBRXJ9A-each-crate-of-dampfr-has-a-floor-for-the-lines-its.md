# ADR-6HBRXJ9A: Each crate of dampfr has a floor for the lines its own tests run, and the floors only rise

**Context.** dampf goes once its tests are moved to dampfr (ADR-6HBNK8N7). dampfr's own tests, `cargo test`
without the programs of the `dampfr...Diff` tasks, ran 78.9 % of its lines on 2026-12-15: asm 89.2 %, codegen
86.2 %, emu 84.0 %, frontend 75.3 %, mir 64.1 %, on a machine that had the single-step suites of the 65816 and
the SPC700 in its cache. No build downloads them, and without them emu is at 31.2 %, all of dampfr at 76.0 %.
With the gates' programs it is 94.6 %, but those programs are checked only by comparing with dampf, and the
comparison goes with it. The user found 78.9 % too low. The report that measures coverage, `dampfrCoverage`,
runs by hand and counts the gates' programs too, so nothing stops the share from falling.

**Decision.** The Gradle task `dampfrOwnCoverage`, part of `check` and so of every build, measures the share of
each crate's lines that dampfr's own tests run, without the gates' programs. It fails when a crate falls below
its floor in `compiler/dampfr/coverage-floors.txt`.

- The share counts lines, as `llvm-cov` does, with the files of the tests themselves left out (the same rule as
  `dampfrCoverage`), and is rounded down to a tenth of a per cent. The counts are the same from run to run.
- Tests that need files no build downloads are left out, so that the counts are the same on every machine and
  in CI: the two of the single-step suites (`..._matches_the_suite`). They come back when the build downloads
  the suites.
- The floors started at the shares of 2026-12-15. A pull request that adds tests raises the floor of its crate
  to what it reached; the task prints where a share lies above its floor. No pull request lowers a floor.
- The aim is at least the share the gates' programs reach today, crate by crate: frontend 97.8 %, mir 92.5 %,
  asm 90.9 %, codegen 96.1 %, emu 96.6 %.
- It needs `llvm-profdata` and `llvm-cov`: rustup's component `llvm-tools`, which CI installs, or the system's
  LLVM. Without them the task is skipped, except in CI.

**Alternatives.**
- One floor for all of dampfr: simpler, but a crate could fall while another rises, and mir, the lowest, is
  the one that most needs the work.
- Report the share and fail nothing: the report exists (`dampfrCoverage`), and the share still fell unseen.
- Count regions or branches instead of lines: finer, but lines are what the reports have shown so far and
  what the aim is written in.

**Consequences.** Code without tests can no longer come in where it lowers a crate's share. A pull request that
adds tests ends with a change to `coverage-floors.txt`. A build runs dampfr's tests twice, once in
`dampfrTest` and once with counters in a target folder of its own: about 25 seconds more from nothing, 10 with
the build there. CI installs `llvm-tools` for the pinned Rust. This amends ADR-6HBNK8N7: its port pull
requests are now also measured by the floors.
