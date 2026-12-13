# Slice-3v-asm: functions written in assembly (DAMPF_ASM)

`uint16_t f(uint16_t x) DAMPF_ASM("f.s") { ... }` has its code in `f.s`; the C body is for the PC and
for dampf's check of the assembly. The slice comes in two parts: reading and checking the assembly,
then generating the code around it.

## Part 1: reading and checking

- **The attribute** (`rust/src/parse.rs`): `Function.asm_file` is the file's name. A prototype with
  it, the attribute in another place and a missing or empty name are errors with Java's messages and
  positions. `definition_pos` is new as well: Java reports at the definition's name, and the file
  is relative to the C file of the definition.
- **`src/asm_functions.rs`** is `AsmFunctions`: the file, what cannot be written in assembly (the
  entry, a parameter named `locals`), and the rule that no interrupt handler may reach such
  a function (`Compiler.checkAsmInInterrupts`). `context_copies::reached_from` says what a handler
  reaches.
- **`src/asm/asm_function.rs`** is `AsmFunction`: it assembles the file, follows every way through
  the function with the register widths, the stack and the direct page, checks every access, and
  counts the cycles of the best and worst case with the bounds of the `; dampf: at most N` comments.
- **The assembler gives errors instead of panicking.** Until now it only read dampf's own text.
  `expr::parse`, `Section::emit` and the directives return the message, and `Assembler::run` puts
  `file:line: ` in front of it once.

`compile` runs all of this, so a wrong file is an error with dampf's message.

### How it was compared with Java

Besides the unit tests (the cases of `AsmFunctionTest` and `AsmDeclarationTest`), both sides analysed
the same 7,500 files: the assembly of `exec/asm_functions.c` with one to six lines added, removed,
swapped or changed. Three functions each make 22,500 analyses.

| Files | Analyses | Java refuses | Rust differs |
|---|---|---|---|
| any line changed, also to what is not assembly | 4,500 | 1,212 | wording of 84 messages, see below |
| only instructions changed, to others that assemble | 18,000 | 3,650 | none |

Equal means the same bytes of locals and the same best and worst case, or the same message at the
same line. The messages that differ are Java's own exceptions reaching the user: `Cannot load from
byte/boolean array because "c" is null` for an `.else` or `.endif` without `.if`, where Rust says
so, and `/ by zero`, for which the JVM gives `null` once it has thrown it often enough. At first
Rust took `lda 1/0` for an expression without a value yet and accepted the file; that is fixed.

### What is not as in Java, on this side

- `--replace f=file.s` of the command line.
- `an escape \q is not supported` in the file's name: Rust's lexer has already read the escapes.
- The attribute inside a function, in front of a statement: Rust names it, Java's parser reports
  a token it did not expect.

## Part 2: the code around it

### In the MIR

`lower_with_assembly` puts a stand-in into the module for each assembly function: its parameters, a
slot for its locals and a return, with `is_asm` set. No pass looks into it or inlines it, `Gvn`
takes it that it writes any memory. Before, a function without blocks counted as assembly, and the
front end never made one.

**The C body is compiled as well**, as `_dampf_check_<f>`, although the check that needs it is not
ported and the body is not in the ROM. It still decides what is in the ROM: what only the body calls
is reachable and gets code, and its calls count where `Inline` asks how often a function is called.

### In the code

- The parameters lie at fixed places from `dampf_frame`, 2 bytes for 8 and 16 bits, 4 for the rest,
  then the locals. An assembly function calls nothing, so its frame starts at 0 and the frames of
  its callers go above it. `codegen/asm_frames.rs` writes the places as equates for the assembly, and
  `emit_placed` asserts that the layout, which the call sites use, has the same ones.
- A call that returns an `i8` masks the high byte, which the assembly may leave as it likes.
- Every C symbol an assembly file names is a root of `Reachable` and stays in bank $7E, where a
  16-bit address reaches it.
- The generated module exports its symbols also when it is the only one. Each assembly file is one more
  module for the linker, once, however many functions it has.

- The best and worst case of the assembly are the callee's bounds for `Timing`. Since #235 they
  decide whether a caller keeps what `Widths` made of it. Without them the ROMs of three programs
  below differed (`bitops`, `enums`, `enum_objects`).

### The gates

`java-side/LirDump.java` lowered the C body in place of the assembly, and so did `lir-dump`. The gates
therefore compared code that is in no ROM. Both now do what `Compiler` does (`AsmPrograms.java`),
and print the `_dampf_check_` bodies after the other functions. `rustLirRunDiff` links the assembly
with the exchanged functions and leaves the bodies out, so `asm_functions` runs the assembly there
for the first time.

`fixtures/rom/asm_variables.c` is new, for `rustRomDiff`. It has what `asm_functions` has not: a
variable that is kept in $7E because the assembly names it while a smaller one goes to $7F, a variable
and a table only the assembly reads, a function only the C body calls, locals, a second file, and a
caller whose code depends on the bounds of the assembly.

By hand, after #235: 88 exec tests with a call of an assembly function put at the start of
`test_main`. 78 ROMs are dampf's. The other 10 are the tests that differ without the call as well
(the nine of the register choice and `regress_phi_overlap`).

### Counts

The first two columns are on `develop` at cb0fa28 (#236, #237), both measured. The last is with #235
merged (2c04849).

| Gate | Pipeline | Before | With the slice | With #235 |
|---|---|---|---|---|
| `rustRomDiff`, identical ROMs | optimised MIR | 71 of 97, 4 skipped | 73 of 98, 3 skipped | **85 of 98**, 3 skipped |
| `rustLirDiff`, identical | optimised MIR | 65 of 94 | 65 of 94 | 80 of 94 |
| `rustLirRawMirDiff`, identical | raw MIR | 83 of 94 | 83 of 94 | 89 of 94 |
| `rustLirRunDiff`, right | optimised MIR | 86 of 90, 4 wrong | 86 of 90, 4 wrong | 90 of 90 |

The slice's own two ROMs are `asm_functions`, skipped before, and the new fixture; the 12 others came
with #235. `asm_functions` was already in the lists of the other three, with its C bodies in place of
the assembly. It stays identical and right with the assembly. The 3 programs still skipped have
interrupt handlers. `known-passing.txt` gets only the two programs of this slice; slice
3u-regchoice adds the other ROMs that are identical.

### With the new preprocessor and parser (#243, #244)

`rust/src/parse.rs` was rewritten in #244, so the attribute went into the new parser by hand. It no longer
needs a list of functions written in assembly: the attribute is refused on a prototype, so such a
function always has a body.

- Headers come through the preprocessor now, and a definition's position names the header it is in.
  The assembly file is looked for next to that header, never in the folders of `-I`; a test has both.
- The new parser read over the attribute in front of a statement and accepted the program. It is
  an error.
- A file name with a letter outside ASCII was not found: the lexer has a string's bytes, one in
  each `char`. They are put together again for the name.
- Structs by value are refused by the front end now, in Java's words.

By hand, 19 small programs through both compilers (the attribute in each place, in a header, its
name from a macro): the same ROM where dampf builds one, and the same first message elsewhere, except
for the escape and the statement under "What is not as in Java". The gates' counts on this state are
in pull request #239.

### For the next slices

- `weights`, `frame-layout` and `timing` still lower the C body in place, on both sides.
