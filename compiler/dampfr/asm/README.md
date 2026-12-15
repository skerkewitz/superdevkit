# dampfr-asm

The last part of dampfr, the Rust port of dampf: from a list of instructions to the SNES ROM. It knows nothing
of C or of the code generator, which is in `compiler/dampfr/codegen/` and depends on it (ADR-6H97WQEH).

| dampf | here |
|---|---|
| `dampf.lir` without its passes | `src/lir/`: the list of instructions, its parser and its printer |
| `dampf.asm` | `src/asm/`: assembler, linker, debug file, functions written in assembly |
| `dampf.snes.RomBuilder` | `src/rom/`: the ROM with its header and dampf's runtime |
| `dampf.target` | `src/target/`, `src/snes.rs`: the cycles of the 65816, the memory of the SNES |

`cargo test` runs its unit tests. The Gradle tasks that compare it with dampf, such as `dampfrLirTextDiff` and
`dampfrRomDiff`, are in the README of `compiler/dampfr/codegen/`, as is the command `dampfr`.
