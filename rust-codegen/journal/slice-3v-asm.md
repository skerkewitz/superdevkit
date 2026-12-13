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

`compile` runs all of this, so a wrong file is an error with dampf's message. A program
whose files are right is still skipped (exit code 2) until part 2.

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

### What is not as in Java

- `--replace f=file.s` of the command line.
- `an escape \q is not supported` in the file's name: Rust's lexer has already read the escapes.
- The attribute inside a function, in front of a statement: Java names it, Rust's parser reports
  an unexpected token.
- A struct as a parameter or result is refused by `AsmFunctions`; Java's front end refuses it
  earlier, for every function. Rust's front end does not have that rule.
