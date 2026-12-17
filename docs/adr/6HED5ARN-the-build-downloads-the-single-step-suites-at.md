# ADR-6HED5ARN: The build downloads the single-step suites at fixed commits, and their tests count for the floors

**Context.** dampfr-emu is checked against the SingleStepTests suites of the 65816 and the SPC700
(`emu/tests/single_step.rs`, `emu/tests/spc700_single_step.rs`). The tests read files that only dampf's Java tests
downloaded, from the moving `main` branch of each suite, and only with `-PcpuTests`, which CI does not set. So
`dampfrOwnCoverage` left their two tests out (`..._matches_the_suite`), to count the same on every machine
(ADR-6HBRXJ9A), and emu's floor stood at 61.1 % where the tests reach 94.4 % with the suites. The Java tests go
with dampf (ADR-6HBNK8N7), and their download with them. The files are the first 200,000 bytes of each opcode's
file, 512 files and about 100 MB together.

**Decision.** The build downloads both suites, each at a fixed commit, and dampfr's tests always run them.

- `compiler/dampfr/emu/single-step-suites.txt` names the repository, the commit and the file of an opcode of each
  suite: 65816 at `307c63f5`, SPC700 at `67d15f49`, the heads of their `main` on 2026-12-16. A new commit is a
  change of that file in a pull request.
- The Gradle task `dampfrSingleStepSuites` downloads the files once into
  `~/.cache/dampf/single-step/<suite>-<commit>` and writes `complete` after the last; it deletes the folders of
  other commits. `dampfrTest`, `dampfrOwnCoverage` and `dampfrCoverage` depend on it and set
  `DAMPFR_SINGLE_STEP`, with which a missing suite fails the test instead of skipping it. A `cargo test` of its own
  runs the suites where they were downloaded and skips them otherwise.
- `dampfrOwnCoverage` counts the two tests again, and emu's floor rises to 94.4 %.
- CI keeps the folder in `actions/cache`, keyed on the hash of `single-step-suites.txt`. A pull request can read
  the cache of its base branch but not those of other pull requests, so the workflow `single-step.yml` fills the
  cache of `develop` after each merge when it is not there; when it is, the job only looks (`lookup-only`).

**Alternatives.**
- Keep downloading from `main`: a change upstream could fail a build that changed nothing, and no cache key
  would know that the files changed.
- Put the files into the repository: 100 MB of test data in every clone, for two tests.
- Download in the Rust tests themselves: Cargo's tests would need an HTTP client as a dependency and would reach
  the network, and the files would be fetched again by the coverage run with its own target folder.
- A cache key per pull request only (no job on `develop`): every new pull request would download the suites in
  its first run.

**Consequences.** A build on a machine with Rust needs the network once, or the files in the cache; without
them `dampfrTest` fails and says which task fetches them. A build without Rust downloads nothing. The release
build on a tag downloads the suites (it cannot read `develop`'s cache). The single-step tests now hold dampfr-emu
in every build, so the Java tests and their `-PcpuTests` are no longer needed for it. This amends ADR-6HBRXJ9A,
whose rule left the two tests out until a build downloads the suites.
