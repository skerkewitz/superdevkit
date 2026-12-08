# rust-codegen journal

The honest log of what took how long and what hurt. Slice-1 opens Track D of the dampf → Rust
port: the LIR, the 65816 instruction selector, the dampf assembler/linker, and the SNES ROM
builder. The full backend is ~15 KLOC of Java across `dampf.lir`, `dampf.backend`,
`dampf.target`, `dampf.asm` and `dampf.snes.RomBuilder`; the full port is estimated at 2–4
focused weeks.

## What slice-1 ships

- **rust-codegen/ crate**, next to `rust/`, `rust-mir/` and `rust-emu/`. No path dependency on
  `rust-mir` yet: slice-1 has no MIR at all, so the dependency lands with the selector.
- **LIR data model.** `LItem` / `LInstr` / `LLabel` / `LDirective` / `LSourceLine` / `LFunction`
  / `LBlock` / `LUnit` in `src/lir/mod.rs`, with a `Builder` that cuts a function body into
  basic blocks the same way `dampf.lir.LFunction.append` does.
- **`lir::printer`**, byte-identical to `dampf.lir.LPrinter` on canonical input.
- **`lir::parser`**, byte-identical to `dampf.lir.LParser` on canonical input. The cycles
  column is preserved as opaque text through parse + print: the Rust side does not compute
  cycles, so the Cycles65816 / MasterCycles cost tables stay in Java for slice-1.
- **Two Gradle diff harnesses** under the `rustMir*Diff` / `rustFrontendDiff` pattern:
  - `rustLirTextDiff` — for every `.s` sample in `rust-codegen/samples/`, runs Java's
    `LParser.parse` + `LPrinter.print` (via `java-side/LirRoundtrip.java`) and Rust's
    `rust-codegen lir-text <file>`, and diffs byte-for-byte. Gated on
    `rust-codegen/known-passing.txt`. Six samples listed as of this slice.
  - `rustRomDiff` — the same shape, iterating over the exec corpus. `rust-codegen rom` exits
    `2` on every test in slice-1 (no MIR→LIR selector, no RomBuilder); no entry in
    `known-passing.txt` matches an exec-test name, so the task passes informationally.
    Slice-2+ only has to flip the gate.
- **Both tasks wired into `check`** so a regression on a known-passing LIR sample fails CI.
- **Cargo tests.** 18 unit tests in `lir::parser` and `lir::printer` exercise column
  alignment, cycle-column preservation, the top-level item kinds, and `.proc` / `.endproc`
  nesting. `cargo test` passes.

## What slice-1 did NOT port (deferred to slice-2+)

- **`dampf.lir`** — the LIR passes (`Peephole`, `LLayout`, `BranchRelax`, `Widths`,
  `LocalLabels`, `ByteStretches`, `ByteLoops`, `HighByteZero`, `RedundantLoads`, `DeadStores`,
  `KnownCarry`, `PlaceCheck`, `RegContents`), the verifier, and `LMark` / `LCopy` (both are
  removed by the Java pipeline before any text is printed, so no round-tripped line maps to
  them). `LOperand`'s typed representation is also deferred: the Rust parser keeps the operand
  as its text (what `LOperand::text()` would produce), which is enough for text round-trip.
- **`dampf.target`** — `Cycles65816` (~350 LOC table), `MasterCycles` (~300 LOC cost model),
  `SnesTarget` and `ContextAreas`.
- **`dampf.backend`** — the whole MIR→LIR selector, ~10,000 Java LOC across `MirCodeGen`,
  `ArithSelection`, `BranchSelection`, `CallSelection`, `FrameLayout`, `RegisterChoice`,
  `Selection`, `SelectionPlan`, `SwitchSelection`, `Timing`, `PlaceColouring`, `Weights`.
- **`dampf.asm`** — `Assembler`, `Linker`, `ObjectFile`, `DbgWriter`, `Expr`, ~2,400 Java LOC.
- **`dampf.snes.RomBuilder`** — ~420 Java LOC. Drives `dampf.asm` to produce the `.sfc`.

The `rust-codegen rom` CLI stub sits in `src/main.rs` and exits `2` so the `rustRomDiff`
harness treats every exec test as "skipped" until the backend lands.

## Why slice-1 is scoped this narrowly

The slice-1 brief stated the full backend is likely 2–4 weeks of focused work and asked for
one byte-identical `.sfc` to start. A pre-work audit of the Java reference (`dampf.lir`,
`dampf.backend`, `dampf.target`, `dampf.asm`, `dampf.snes.RomBuilder`) put the critical path
to one byte-identical `.sfc` at ~18,500 Java LOC on files that have no trivial empty-main
test — every exec test touches globals, arithmetic and control flow that pull in most of the
selector. Shipping half of that in one session would land a broken crate.

The coordinator chose to split: slice-1 ships the plumbing (data model, byte-identical
LPrinter and LParser, round-trip harness on hand-crafted samples, the `rustRomDiff` placeholder
in the right shape). Slice-2 lands `Cycles65816` + `MasterCycles` and the selector for the
simplest exec tests, and flips the first entry in `known-passing.txt` for `rustRomDiff`.

## Log

### 2026-12-08 — slice-1

- Rebased onto `origin/develop` to pick up `rust/`, `rust-mir/`, `rust-emu/`.
- Audited `dampf.lir`, `dampf.backend`, `dampf.target`, `dampf.asm`, `dampf.snes`: 15 KLOC of
  Java on the critical path. Asked the coordinator to scope slice-1 down to LIR plumbing;
  coordinator chose option A (scaffold + LPrinter + LParser + text round-trip).
- Ported the LIR data model (`src/lir/mod.rs`, ~260 lines). Dropped `LMark`/`LCopy` since
  neither is printed. The function builder tracks an `open_block` flag instead of `LFunction`
  carrying an `open` reference: cleaner in Rust, same semantics as `LFunction.append`.
- Ported `LPrinter` (`src/lir/printer.rs`, ~160 lines with tests). Columns: mnemonic at 8,
  operand at 16, comment at 36, cycles at 92 (right-justified in 5 chars). Cycles are opaque
  text; `cycles_text = None` prints `"?"` (Java's unknown-instruction fallback).
- Ported `LParser` (`src/lir/parser.rs`, ~400 lines with tests). Skipped the Widths/
  follow-edges post-pass: it only adjusts an instruction's `m16` flag along blocks that no
  text order reaches, which the slice-1 printer does not consult. Cycle extraction mirrors
  Java's regex (`(\d+(?:-\d+)?(?:/\d+)?|\?)` anchored at line end, with at least one
  whitespace before it) as a manual backward walk through the byte string — faster than
  pulling in the `regex` crate and avoids a dependency.
- Wrote `java-side/LirRoundtrip.java`: tiny driver that reads a `.s`, parses with
  `dampf.lir.LParser`, prints with `dampf.lir.LPrinter`, writes stdout. Compiled against
  `compiler/build/classes/java/main`.
- Hand-crafted six samples in `samples/`: `tiny_return` (minimal `.proc` + `rts`), `branches`
  (labels and conditional branches), `data` (`.byte`/`.word`/`.res` segments), `widths`
  (`rep`/`sep` + widths), `source_lines` (`; file:line` headers), and `equates_and_imports`
  (top-level equates, imports, multi-function). First pass was raw ca65, piped through
  `LirRoundtrip` once to produce the canonical form, then checked in. On the second pass
  both sides produced byte-identical text on every sample.
- Wired `rustLirTextDiff` and `rustRomDiff` in `build.gradle.kts`. The `rustRomDiff` task
  reads `known-passing.txt` but only treats entries whose names appear in the exec corpus
  as its gate; sample names (for the text-diff harness) and exec-test names share one
  known-passing file with disjoint namespaces.
- `./gradlew build` passes; `cargo test` in `rust-codegen/` passes; both harnesses run and
  report the expected counts.
