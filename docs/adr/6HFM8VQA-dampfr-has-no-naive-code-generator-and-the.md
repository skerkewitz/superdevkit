# ADR-6HFM8VQA: dampfr has no naive code generator, and the execution tests hold its one code generator to clang

**Context.** dampf has two code generators: the naive one, which works on the AST, and the one from MIR. The
naive one stayed as an independent reference that shares none of the other's passes, and every test program
was built with both (ADR-6F0R6FT6). ExecutionTest also builds every program a third time, with the blocks laid
out by an arbitrary profile (`--block-counts`). dampfr, the compiler in Rust, has only the code generator from
MIR; it refuses `--backend` and `--block-counts` by name. Java leaves the kit once its tests are moved to dampfr
(ADR-6HBNK8N7). Porting the naive code generator would mean 1,746 lines of Java (`NaiveCodeGen`) and a second
code generator to keep up with every feature. When the test port was planned, the user accepted the proposal to
drop it (open question 1 of `docs/test-migration.md`, 2026-12-15).

**Decision.** dampfr's execution tests (`codegen/tests/exec.rs`) build each program once, with dampfr's code
generator, run it in dampfr-emu, and compare every global with the PC's value from clang (ADR-6FD2DGP0). There
is no naive ROM and no ROM laid out by a profile. clang is the independent reference for every value. The MIR
interpreter, run against clang as well, separates a fault of the passes from one of the code generator; it comes
with the next batch of the port.

**Alternatives.**
- Port the naive code generator: a second, independent code generator, at the price of 1,746 lines to port and
  every new language feature written twice. clang already checks every value independently of dampfr's code.
- Port the layout by a profile only for the test: dampfr has no use for it otherwise, and the order of blocks is
  checked by the timing bounds and the execution tests of every program.

**Consequences.** A wrong value in an execution test shows as a difference with clang. Where it comes from (the
front end, the passes, the code generator, the emulator) is found by running the MIR interpreter, by the unit
tests of the passes, and by the single-step suites of the emulator, not by a second ROM. ExecutionTest in Java
keeps its naive and layout builds until dampf is deleted. This supersedes ADR-6F0R6FT6 for dampfr.
