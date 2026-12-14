# ADR-6H97WQEH: The assembler, linker and ROM builder of dampfr are a crate of their own

**Context.** The crate `dampfr-codegen` held everything from MIR to the finished ROM, 32,000 lines, more than
the other three crates of dampfr together. Its last part, the assembler, the linker and the ROM builder, needs
nothing of the code generator: it starts from a list of instructions. Nothing kept it so, though, and every
change anywhere in the crate compiled all of it again.

**Decision.** `compiler/dampfr/asm/` (crate `dampfr-asm`) holds the assembler, the linker, the debug file and
the ROM builder, with what they stand on: the list of instructions (LIR) and its text form, the cycles of the
65816 and the memory of the SNES. It depends on `dampfr-frontend` alone, and `dampfr-codegen` depends on it.
The passes that improve the LIR stay in `dampfr-codegen`. Gradle's tasks that compare the two compilers take
all crates as their inputs, through one function.

**Alternatives.**

- The assembler without the LIR: it reads its lines with the LIR's parser, as dampf's does. It would need a
  second parser, or a third crate for the LIR alone.
- The LIR's passes in the new crate too: they belong to the code generator and take its weights.
- One crate, as it was: nothing to move, but the order of the parts stays a habit that nobody checks.

**Consequences.** The compiler refuses a step back from the assembler into the code generator. Inside
`dampfr-codegen` the old names still work (`crate::asm`, `crate::lir`, `crate::rom`). The code dampfr writes
does not change. ADR-6H7WYDFK is amended: its list of crates has one more.
