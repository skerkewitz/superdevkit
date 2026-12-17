# ADR-6HGKHPAH: dampfr's MIR interpreter checks every access against its object and every value against its range

**Context.** dampf's MIR interpreter checks two things a run of the right values does not show. It stops on a
load or store outside the global or frame slot its address is based on, which C leaves undefined and the code
generator relies on never happening (ADR-6F8NBESR). With `Ranges.checker` it stops on a value outside the range
the analysis gives it, a range the code generator also relies on. The execution and random tests run every
program in it before and after the passes. dampfr's interpreter did neither, so its MIR runs checked less than
dampf's, and once dampf is gone (ADR-6HBNK8N7) nothing would check the range analysis against real values. When
the test port was planned, the user accepted the proposal to port both (open question 3 of
`docs/test-migration.md`, 2026-12-15).

**Decision.** dampfr-mir's interpreter checks every load and store against the object its address is based on,
as Java's `Interpreter.inObject` does, and stops with "an access outside its object". It has an observer that sees
every value and parameter (`interpret::Observer`), and `analysis::ranges::checker` on it stops a value outside
its range. The execution tests run the optimised MIR with the checker, as dampf's MirRunner does, and the random
tests will when they are ported. The known false alarm of the object check, a load that Licm moves out of a loop
that never runs and whose value nobody uses, is told apart by bisecting with the pass limit, as dampf's
`HoistedLoad` does.

**Alternatives.**
- Leave both out and rely on clang: the PC's values show a wrong value only where the program reads it. A range
  that is wrong but not used, or a stray access whose value is not kept, would go unnoticed until a pass or the
  code generator relied on it.

**Consequences.** A wrong range or an access outside its object stops the run with the instruction, its block,
its function and the C line, before the program reaches a ROM. A test that builds MIR by hand has to keep its
accesses inside their objects, as the C front end does (`wrap_semantics.rs` got the cast to `int16_t` its
comment shows).
