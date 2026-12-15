# ADR-6HBNK8N7: Java leaves the kit, and dampf goes only once its tests are moved to dampfr

**Context.** dampfr builds every example and every execution test to dampf's ROMs, byte for byte, and a
project may build with it (ADR-6HB5FPXW). The studio's server is Rust (ADR-6HB88C5F), and so is its sound
converter (ADR-6HBDC88Z). Both records name the move away from Java as a reason, but no record decides it.
Java is left in dampf, in the `superdevkit` command, and in the tests of both.

dampfr is safe today mostly because of dampf. Its own 584 tests run 78.9 % of its lines (64.1 % of the MIR
crate's). The programs of the 18 `dampfr...Diff` tasks raise that to 94.6 %, but what they add is checked
only by comparing with dampf. Most of the 1,601 runs of dampf's Java tests check things dampfr has no test
of its own for. Deleting dampf would delete the reference and those tests at once.

**Decision.** Java leaves the kit: dampf, the `superdevkit` command and their tests are replaced by Rust.
The compiler goes first. The command moves with its own rewrite.

- dampf is deleted only when every one of its test classes has been dealt with as `docs/test-migration.md`
  decides: covered (by a named Rust test that does not compare with dampf), ported, recorded as a reference,
  dropped as obsolete, or left to the command's rewrite. The list names every class. A pull request that
  ports a class updates its row.
- Where a check needs dampf's answer (an error message, the exact code), that answer is recorded as a file
  while dampf is still there, and dampfr must keep matching it. Where the answer comes from elsewhere
  (clang on the PC, the expected values in the test, the data sheet), the test is ported and nothing is
  recorded.
- A `dampfr...Diff` task is removed in the pull request that replaces it, not before. Until dampf is
  deleted, every build still compares the two compilers (ADR-6H7WYDFK).
- What dampfr reads from dampf's folder (its headers, its runtime, the test programs and their files) moves
  before the folder is deleted.

**Alternatives.**
- Delete dampf now, since dampfr gives the same ROMs: the quickest way off Java, but every comparison and
  most of the tests would go on the same day, and nothing would check dampfr's MIR passes one by one.
- Keep dampf as a reference for good, with Java in the tests only: the strongest check stays, but building
  the kit keeps needing a JDK and every change to the compiler has to be made twice.
- Record the output of every gate once and hold dampfr to it, without porting tests: little work, but a
  stored output only says that nothing changed, not that the result is right, and every intended change to
  the code would rewrite large files. It is used only where the answer can come from dampf alone.

**Consequences.** `docs/test-migration.md` is the work list: 140 Java classes, 7 covered, 99 to port, 1
reference, 1 obsolete, 32 for the command's rewrite, and the order of the port's pull requests. dampfr-emu
needs a hook before every instruction, ExampleCheck and SoundLog. dampfr-mir needs a run of the optimised
MIR and the interpreter's checks. The tests need a runner with clang as the PC reference. The open
questions there are decided in records of their own, first whether the naive code generator
(ADR-6F0R6FT6) is ported or dropped. ADR-6F0R624X (Java 25 and ANTLR) and ADR-6H7WYDFK (both compilers in
`compiler/`, compared in every build) end when dampf is deleted, and ADR-6F60Z9QJ's zip loses its Java
runtime when the command is Rust. Until then both compilers are kept in step, as they are now.
