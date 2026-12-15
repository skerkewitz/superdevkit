# ADR-6H7WYDFK: The Rust compiler is dampfr, and both compilers live in compiler/

**Context.** dampf is being rewritten in Rust. The parts of the rewrite lay in five folders at the
repository's top (`rust/`, `rust-mir/`, `rust-codegen/`, `rust-emu/` and the first experiment,
`rust-spike/`), and its command was called `rust-codegen`, after the part that had grown into a whole
compiler. It builds all examples to dampf's ROMs now, so it needs a name of its own, and "the Rust
compiler" reads like rustc.

Both compilers are one compiler written twice. The Rust one builds dampf's headers and its SNES
runtime into its program, from dampf's sources, and every build compares the two on dampf's tests.

**Decision.** The compiler written in Rust is called **dampfr**; **dampf** stays the name of the one
written in Java. Both live in `compiler/`:

```
compiler/dampf/             dampf, the Gradle project :dampf
compiler/dampfr/            dampfr, one Cargo workspace with one Cargo.lock and one target/
compiler/dampfr/frontend/   the preprocessor, the parser and the checks (crate dampfr-frontend)
compiler/dampfr/mir/        MIR, its passes and its interpreter (dampfr-mir)
compiler/dampfr/codegen/    LIR, the code generator, the ROM; the command dampfr (dampfr-codegen)
compiler/dampfr/emu/        the emulator (dampfr-emu)
```

The Gradle tasks that compare the two are called `dampfr...Diff`. `rust-spike/` is deleted.

**Alternatives.**

- A folder `dampfr/` at the top, beside `compiler/`: less to move, but then `compiler/` would hold one
  of the two compilers and its name would not say which.
- The folders as they were: nothing to move, but four folders at the top for one program, none of
  which carries its name.

**Consequences.** Nothing changes for a game: the distribution and the release zips hold the same
files, and they bring dampf only. Paths that began with `compiler/src` begin with
`compiler/dampf/src`, in the specs of the book too; the book's pages keep the old paths until they
are generated again. Older records, the journals of the rewrite and the archive name the old folders
and tasks, and stay as they are. ADR-6F3CJX8T and ADR-6F60Z9QJ are amended: `compiler/` holds two
compilers instead of dampf alone.
