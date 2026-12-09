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

### 2026-12-08 — slice-2

Coordinator picked **Option X** after I sent the audit numbers: port the asm/linker/rombuilder
side and a hand-crafted tiny MirCodeGen that only handles `store const to global` + `ret`,
deliver one byte-identical `.sfc` for a tiny C fixture, leave the real selector for slice-3.
Rationale: the asm/link/rom pipeline is the longest pole and every slice-3 test needs it;
getting it byte-identical in isolation makes the selector-only slice-3 PR a focused review.

What shipped:

- **`asm::expr`** — Expr tree + parser + eval, ported from `dampf.asm.Expr`. Supports hex/binary/
  decimal/char numbers, `::` scopes, cheap-local `@x`, unnamed `:+`/`:-`, binary `+ - * / & | ^
  << >>`, unary `- < > ^ ~`, and the functions `.loword .hiword .bankbyte .lobyte .hibyte`.
- **`asm::obj`** — `ObjectFile` with sections, fixups, symbols, imports/exports and `.proc`
  entries. Order-preserving maps are `Vec<T>` + `HashMap<String, usize>` lookup (matches how
  `rust-mir::mir::Module` tracks functions), no new dep.
- **`asm::opcodes`** — the 256-entry `(mnemonic, mode) → opcode` table from
  `dampf.target.Cycles65816`. Cycle counts are skipped (bytes don't need them). A unit test
  verifies all 256 opcodes are present and unique.
- **`asm::assembler`** — ca65-subset one-pass assembler. Handles `.p816 .smart off`,
  `.a8/.a16/.i8/.i16`, segments, `.proc`/`.endproc` with scopes, `.import/.export/.importzp/
  .exportzp/.global`, `.byte/.word/.res`, `.if/.else/.endif` on `-D` symbols, `.dbg` (consumed,
  doesn't affect bytes), and the full 65816 addressing-mode selection logic with `z:/a:/f:`
  prefixes. Smoke test: assembles the full `runtime.s` (603 LOC of ca65) without errors.
- **`asm::linker`** — LoROM linker. Bank $80 holds STARTUP/DAMPF_CODE/DATA(/DATA7F), banked
  segments fill the rest; ZEROPAGE at $0000, BSS at $2000; ld65-compatible symbols
  `__BSS_RUN__/__BSS_SIZE__/__DATA_LOAD__/...` defined as Java does. Padded to power-of-two
  banks.
- **`rom`** — `build_native` drives Assembler + Linker + fixHeader. Runtime bundled via
  `include_str!` so no filesystem lookup at runtime. Pack() uses largest-first first-fit as
  Java does, bank 0 pre-reserves the fixed segments and HEADER+VECTORS space.
- **`codegen`** — the tiny MirCodeGen. Emits the ca65 text directly (no LIR structure dance);
  handles globals of size 1 or 2 (BSS for zero-init, DATA for byte/word init) and a
  single-block function whose only instructions are `store i8/i16 const to global` + `ret`.
  Anything else: error. Output text is not byte-identical to Java's `.s` (no cycle columns,
  no `.dbg line`, no MIR source comments — none of those affect ROM bytes), but the ROM
  `.sfc` built from it matches Java's.
- **CLI `rust-codegen compile <file.c> -o <sfc>`** — wires the full pipeline (dampf-rs lex →
  parse → check → rust-mir lower → tiny codegen → asm → link → rombuilder). Exit 0 success,
  2 skip (outside the tiny-codegen scope), 1 hard failure.
- **`rust-codegen/fixtures/tiny.c`** — the first byte-identical test case:
  `uint8_t g; void test_main(void) { g = 42; }`. Added to `known-passing.txt`.
- **`rustRomDiff` rewrite** — now runs both pipelines (Rust + Java) and diffs the `.sfc` bytes.
  Iterates over the exec corpus *and* `rust-codegen/fixtures/`. As of slice-2: `tiny` passes
  (1 of 1 known-passing green), 91 exec tests skipped by the tiny codegen (as expected), 1
  informational mismatch (`c23_static_assert`: the tiny codegen happens to accept its MIR shape
  but Java's real MirCodeGen is smarter about keeping A8 state across stores). The build
  passes.

What slice-2 did **not** port (deferred to slice-3):

- **The real `dampf.backend` selector** — `MirCodeGen` (1599), `ArithSelection` (587),
  `BranchSelection` (341), `CallSelection` (44), `MemorySelection` (249), `FrameLayout` (653),
  `RegisterChoice` (1673), `Selection` (609), `SelectionPlan` (592), `PlaceColouring` (546),
  `Weights` (231), `Timing` (536), `SwitchSelection` (299) — ~8.9 KLOC on the critical path.
- **`dampf.target`** — `Cycles65816` cycle counts, `MasterCycles` cost model, `ContextAreas`.
  Only the opcode table was ported (`asm::opcodes`).
- **`dampf.lir` passes** — Peephole, LLayout, BranchRelax, ByteStretches, KnownCarry,
  DeadStores, RedundantLoads, HighByteZero, ByteLoops, PlaceCheck, Widths. For the tiny test
  the selector's first emission is already its final emission, so no pass is needed.
- **`dampf.asm.AsmFunction`** — DAMPF_ASM hand-written functions. Not needed for the tiny
  test; needed for slice-3+ when exec tests use inline asm.
- **`dampf.asm.DbgWriter`** — the `.dbg` file. Not needed for `.sfc` byte-identity.

Measurements (Java LOC → Rust LOC):

- `Expr.java` (296) → `asm/expr.rs` (~290)
- `ObjectFile.java` (101) → `asm/obj.rs` (~130)
- `Assembler.java` (584) → `asm/assembler.rs` (~550)
- `Linker.java` (265) → `asm/linker.rs` (~280)
- `RomBuilder.java` (422, buildNative path) → `rom/mod.rs` (~160, excluding config-file
  generation for the ca65 path which stays in Java)
- `Cycles65816.java` (352, opcode table only) → `asm/opcodes.rs` (~140)
- tiny codegen (not in Java) → `codegen/mod.rs` (~170)

Total: ~1.7 KLOC of Rust for the asm/link/rom pipeline + the tiny codegen. The pipeline is
surprisingly clean once Expr and ObjectFile are in place; the Assembler's instruction-mode
selection is the only non-trivial machinery.

Log:

- Audited the critical path again with fresh numbers; sent a three-option report to the
  coordinator (A: go for wrap8 across multiple PRs, X: brief's own fallback, Y: feed Java's `.s`
  through a Rust assembler). Coordinator picked X.
- Ported Expr and ObjectFile. Unit tests covered the expression operators and the symbol-table
  shape.
- Ported the opcode table from `Cycles65816`. The table-is-complete test caught two typos.
- Ported the Assembler. The scope-prefix order (Vec-push appends to back vs Java's
  ArrayDeque.push at the front, iterated reversed) tripped me up once; otherwise the port is
  line-by-line.
- Smoke-tested against `runtime.s` (603 LOC, 50 distinct mnemonics, `.if`-conditional
  sections): assembles clean.
- Ported the Linker. Equate-value resolution is lazy-on-demand through `value()`; labels get
  their addresses up front after placing.
- Ported RomBuilder. The runtime.s is bundled via `include_str!`. `pack()` and `fix_header()`
  are line-for-line ports.
- Wrote `examples/build_tiny.rs` — a standalone helper that reads Java's `tiny.s` and runs
  only the asm/link/rom pipeline. First run matched Java's `.sfc` byte-for-byte on the first
  try. That's the longest pole done.
- Added rust-mir and dampf-rs as `path` deps. Wrote the tiny codegen. First end-to-end run
  through the CLI matched Java byte-for-byte after fixing the Store-type lookup (the MIR puts
  the stored value's type on `ops[1]`, not on `ins.ty`, which is void for stores).
- Added `rust-codegen/fixtures/tiny.c` and the `tiny` entry to `known-passing.txt`.
- Rewrote `rustRomDiff` to actually diff `.sfc` bytes. Iterates both the exec corpus and
  `fixtures/`. First run: `tiny` passes as known-passing, exec tests skip, build green.
- Fixed `rustLirTextDiff` to filter the known-passing set by sample-name membership, matching
  the "disjoint namespace" pattern `rustRomDiff` already had. Otherwise adding `tiny` (a C
  fixture) would make the LIR task chase a non-existent `.s` sample.
