# rust-codegen journal

The honest log of what took how long and what hurt. Slice-1 opens Track D of the dampf → Rust
port: the LIR, the 65816 instruction selector, the dampf assembler/linker, and the SNES ROM
builder. The full backend is ~15 KLOC of Java across `dampf.lir`, `dampf.backend`,
`dampf.target`, `dampf.asm` and `dampf.snes.RomBuilder`; the full port is estimated at 2–4
focused weeks.

> **Correction (slice 3s): every `rustLirDiff` count up to slice 3r, from 1 to 47 of 93, and
> the 61 of slice 3s-frames were measured on RAW MIR.** Both dump programs left out the MIR optimizer and the MIR steps just
> before selection, so they compared code dampf never generates. Java's dump also laid the
> blocks out as with an empty profile. On the pipeline dampf compiles with, the first count is
> **34 of 93** (slice 3s). The raw comparison goes on as `rustLirRawMirDiff`; `rustLirDiff` is
> the optimised one from now on. The old sections are left as they were written, with "(raw
> MIR)" put after the task's name where they give a count.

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

### 2026-12-09 — slice-3a

Coordinator dispatched this slice as "port the real backend + selection + register choice so
byte-identical `.sfc` for exec tests." Pre-work audit changed the brief twice:

- First pass: measured the Java backend at ~16 KLOC across `dampf.backend`, `dampf.target`,
  `dampf.lir`, for ~4-5 KLOC of Rust just to hit `wrap8.c` on its own. Too big for one PR —
  asked coordinator about splitting; coordinator approved option C: allocation-only PR
  (FrameLayout + PlaceColouring + Weights + Timing + Cycles65816 + MasterCycles).
- Second pass: FrameLayout needs `dampf.mir.Ranges` (742 LOC, not in rust-mir — the MIR
  passes `Simplify`, `Narrow`, `RangeNarrow`, `ByteLoads`, `ConstLoads`, `DeadCode`,
  `Collapse` are also missing). PlaceColouring runs on **post-selection** LIR, which no
  Rust pipeline produces yet. `Timing.of()` needs `Ranges` + `CountedLoops`. So the only
  pieces of the Java backend that stand alone are the cycle tables, the `LInstr.master` cost,
  and `Weights`. Reported to the coordinator; coordinator approved the tighter scope and
  scheduled the MIR optimizer-pipeline slice (incl. Ranges + Narrow) as a separate worker.

What slice-3a ships

- **`target::cycles65816`**, port of `dampf.target.Cycles65816`: 256-opcode table with cycles,
  flags (M/RMW/X/IDX/BR), name, length, mode. Nine unit tests exercise the flag combinations,
  immediate-width, length rules, mode recognition and the conditional-branch set. Folds the
  slice-2 `asm::opcodes` into a thin forwarder on top (one source of truth).
- **`target::master_cycles`**, port of `dampf.target.MasterCycles`: speed/speeds, accesses,
  cost, of, `Range`, `Accesses`, `Code` (fast/slow ROM + bank-$7F variables). Ten unit tests
  cover the memory map, edge-crossing ranges, the accesses-add-up-to-cycles invariant,
  FastROM vs SlowROM on `rts`, bne taken/not-taken, and long-operand symbol/ RAM behaviour.
- **`target::snes_target`**, the four constants the cost model needs (DATA_BANK, WRMPYA,
  WRMPYB, RDMPY). The rest of `SnesTarget` (Reach, inDirectPage, variableBytes, …) lands
  with the selector.
- **`LInstr` extensions**: `opcode()`, `mode()`, `known()`, `is_conditional_branch()`,
  `master(code)`, `master_taken(code)`. Mirrors `dampf.lir.LInstr`. The `x16` flag defaults to
  `true` (dampf's code runs with 16-bit index regs; the LParser does not flip it either).
- **`LPrinter` extensions**: `print_with(unit, code)` and `instr_line_with(ins, code)` for
  SlowROM / bank-$7F cases; the one-arg entry points default to `Code::fast()` and match
  Java's one-arg `LPrinter.print(unit)`. The cycle column is **computed from the opcode**,
  not passed through — the slice-1 `cycles_text` opaque pass-through is gone. A conditional
  branch prints `not-taken/taken`; an unknown mnemonic prints `?`.
- **`weights`**, port of `dampf.backend.Weights`: `of`, `estimated`, `estimate`. Seven unit
  tests cover the single-block case, a simple loop, profile-count override, straight-line
  estimate, a branch sharing entry weight equally, a loop head running TRIPS times, and
  nested regions. The LIR-block side of Weights (`for_lir_blocks`, `lir_loops`) is deferred
  until the selector lands and actually produces LIR to weigh.
- **`rust-codegen weights <file.c>`** CLI subcommand: lowers to MIR (no passes) and prints
  `func <name>` + `  <block-name> <weight>` per block. Weights formatted as `%.6f` so Java's
  `Double.toString` quirks (1.0 vs 1) don't matter.
- **`java-side/WeightsDump.java`**: same output shape, in `dampf.backend` package so it can
  call `Weights.of` (package-private).
- **`rustWeightsDiff`** Gradle task: for every exec test, dumps both sides and diffs. Gated
  on `rust-codegen/weights-known-passing.txt` (separate from the existing `known-passing.txt`
  to keep the gate namespaces clean). 22 tests pass byte-identical as of this slice — the
  same 22 rust-mir's `Lower` can handle (the rest skip on both sides).

What slice-3a did **not** port (deferred to later slices)

- **`FrameLayout`** (`dampf.backend.FrameLayout`, 653 LOC). Needs `dampf.mir.Ranges` for its
  fold/fused decisions. The coordinator is scoping `Ranges` into the rust-mir optimizer-
  pipeline slice, so FrameLayout lands after that.
- **`PlaceColouring`** (`dampf.backend.PlaceColouring`, 546 LOC). Operates on **post-selection
  LIR** — there is nothing to feed it until the selector lands.
- **`Timing.of()`** whole-function bounds (`dampf.backend.Timing`, the top-level entry at
  line ~140). Needs `Ranges` + `CountedLoops`. The per-instruction cost (`LInstr.master`) is
  what slice-3a ships; the whole-function path lands with the rest of `Timing` after Ranges.
- **The real selector**: `MirCodeGen`, `ArithSelection`, `BranchSelection`, `CallSelection`,
  `MemorySelection`, `SwitchSelection`, `RegisterChoice`, `Selection`, `SelectionPlan`.
  ~6 KLOC of Java that consumes post-optimizer MIR. Blocked on the rust-mir optimizer-
  pipeline slice.
- **LIR passes**: `Peephole`, `LLayout`, `BranchRelax`, `Widths`, `LocalLabels`,
  `ByteStretches`, `ByteLoops`, `HighByteZero`, `RedundantLoads`, `DeadStores`, `KnownCarry`,
  `PlaceCheck`, `RegContents`. Each lands only when the selector needs it to byte-identify.

Verification numbers

- `cargo test` in rust-codegen: 61 passed, 0 failed.
- `./gradlew rustLirTextDiff`: 6/6 samples byte-identical. The cycles column is now computed
  in Rust (instead of passed through as opaque text), yet every byte still matches Java.
- `./gradlew rustWeightsDiff`: 22/22 byte-identical on `weights-known-passing.txt`, 70
  skipped (rust-mir `Lower` can't handle those tests yet — matches rust-mir's own
  known-passing coverage 1:1).

Log

- 2026-12-09 morning: orientation. Branch was pointing at the release-0.12.0 commit of `main`,
  reset to `origin/develop`. Symlinked `.mesen` from the main checkout. Confirmed rust-mir
  slice-5 had not pushed anything. Ran `./apmw install`.
- Audited the backend, measured LOC, produced Java's `wrap8.s` for the scope check, read
  rust-mir's MIR for the same test. Noticed rust-mir's MIR is pre-pass (raw i32) but the
  Java selector consumes post-pass (narrowed i8/i16). Asked the coordinator; option C
  approved.
- Second audit of the "allocation-only" option revealed Ranges + post-selection-LIR
  dependencies for FrameLayout + PlaceColouring + Timing.of. Asked the coordinator again;
  tighter scope approved (ship cycle tables + Weights + LPrinter cycle recomputation; defer
  the Ranges-dependent allocator pieces to the MIR optimizer slice).
- Ported Cycles65816. Group1 helpers use nested `macro_rules!` to intern the name strings
  (the Java version uses string concatenation; Rust needs static strings for the opcode
  table).
- Ported MasterCycles. The `number()`/`decode()` helpers accept both `$`-hex and Java's
  decode-style notation (though dampf only writes `$`-hex).
- Extended LInstr with x16 + methods. Dropped `cycles_text` — the printer now computes
  cycles from scratch, matching Java's LPrinter. The parser still strips the trailing cycle
  column from the input (same comment-extraction logic), just discards it. All 6 slice-1
  samples still parse-print byte-identical.
- Ported Weights. The region dataflow is the trickiest part — Java uses `IdentityHashMap<Object,
  Map<Block, Double>>` with `root = new Object()` as a sentinel for "the function's region";
  the Rust port uses `Vec<Option<HashMap<BlockId, f64>>>` indexed by `loop_idx` with `loops.len()`
  as the sentinel for root. Seven unit tests confirm the shape.
- Wrote `rust-codegen weights` CLI + WeightsDump.java. Formatted floats with `%.6f` on both
  sides so Java's "1.0" vs "1" quirk doesn't matter. First diff on `control.c` matched
  byte-for-byte; sweep of the exec corpus: 22 matches, 0 mismatches.
- Wired `rustWeightsDiff` into Gradle on the same shape as rustRomDiff. Separate gate file
  (`weights-known-passing.txt`) to keep namespaces clean. `./gradlew rustWeightsDiff` green.

### 2026-12-09 — slice-3b

Coordinator dispatched this slice to port the three Java backend pieces slice-3a deferred because
they needed Ranges + CountedLoops: `FrameLayout`, `Timing.of()`, and `PlaceColouring`. Ranges +
CountedLoops landed on `develop` (PR #199), so this slice consumes them.

What slice-3b ships

- **`backend::frame_layout`** (~530 LOC Rust), direct port of `dampf.backend.FrameLayout` (~653
  LOC Java). Decides which values live where in the frame and which MIR instructions the
  selector folds/fuses. Owns a `FrameLayout` struct with the fused/folded sets, offset map,
  incoming map, size + slots_end. Static `bytes`, `foldable`, `transparent`; methods
  `address`, `offset_index`, `index_of`, `const_address`, `indexable`, `pointer_indexable`.
  Operates on pre-pass MIR (same shape Weights consumes), consulting Ranges for the
  `offsetSum` / `constAddress` / `indexable` decisions. Five unit tests cover the identity-sized
  cases (zero-sized function, param → slot layout, transparent cast folded, fused cmp).
- **`backend::timing`** (~460 LOC Rust), direct port of `dampf.backend.Timing.of` + its
  intra-block `block()` + the cross-block `paths()` DAG walk + loop collapse via
  `CountedLoops.find`. Ships the runtime bounds tables (FastROM + SlowROM) and the saturating
  `add` / `times` helpers. Operates on a post-selection `LFunction` (produced by Java's
  selector; the Rust selector lands in a later slice). Five unit tests cover `add`/`times`
  saturation, the runtime table, a one-instruction `rts` function, and the unbounded-loop case.
- **`backend::place_colouring`** (~340 LOC Rust), port of the data types + the two algorithms
  from `dampf.backend.PlaceColouring` that do not require the typed `LOperand` representation
  (Rust LIR keeps operands as text through slice-1): `rep`, `partner`, `blocker`, `coalesce`,
  `colour`. Five unit tests exercise sharing, conflict, fixed placement, coalescing, and the
  direct-page rule. The `analyse(LFunction, tracked, Frame)` entry point that walks LIR to build
  the interference graph is stubbed — it lands with the LIR extensions (typed `LOperand.Mem` /
  `LOperand.Owner` + `LMark` / `LCopy`) that the selector will need.
- **Rust LIR extensions.** `LInstr::is_table_jump`, `LInstr::table_label`, `LInstr::is_call`;
  `LFunction::block(label)` and `LFunction::table_targets(label)`; `LDirective::table_entries`.
  Needed by `backend::timing`.
- **`snes::in_direct_page`** + the `FRAME_START` / `DIRECT_PAGE` constants from
  `dampf.target.SnesTarget`, used by `PlaceColouring::colour`.
- **`rust-codegen frame-layout <file.c>`** CLI subcommand: lowers to MIR, runs FrameLayout,
  dumps per function `size`, `slotsEnd`, params/slots with offsets, and each value instruction
  as `fused` / `folded` / `off=N`. Matches `java-side/FrameLayoutDump` byte-for-byte.
- **`rust-codegen timing <bundle>`** CLI subcommand: reads a `===META=== / ===MIR=== / ===LIR===`
  bundle Java produced, runs Rust `Timing::of` on each function with the same inputs Java used
  (parsed MIR, parsed LIR, sidecar loop bounds + block order), and dumps `func <name>\n  bound
  <best> <worst>`. The bundle is the only way to test Rust `Timing::of` end-to-end before the
  Rust selector produces its own LIR.
- **`java-side/FrameLayoutDump.java`**: Java driver; same output shape as the Rust CLI, lives
  in the `dampf.backend` package so it can call FrameLayout's package-private constructor.
- **`java-side/TimingDump.java`**: Java driver that runs the full MirCodeGen pipeline on a `.c`
  file, dumps Java's `Timing.of` bounds to stdout, and writes the bundle file Rust needs.
  Uses `MirCodeGen.written` (package-private) to extract loopBounds + block order per function.
- **`rustFrameLayoutDiff`** Gradle task: per exec test, diffs the two frame-layout dumps.
  Gated by `rust-codegen/frame-layout-known-passing.txt`. 22 of 22 byte-identical as of this
  slice (the same 22 tests `rustWeightsDiff` gates on); 65 further tests pass informationally
  (reported as "newly passing candidates" by the task).
- **`rustTimingDiff`** Gradle task: per exec test, diffs Java's bounds-stdout against Rust's
  bounds-stdout using the bundle Java writes. Gated by `rust-codegen/timing-known-passing.txt`.
  22 of 22 byte-identical (same seed as FrameLayout); 62 further tests pass informationally.
- **Both tasks wired into `check`** so a regression on a known-passing test fails the build.

What slice-3b did **not** port (deferred to later slices)

- **`PlaceColouring::analyse(LFunction, tracked, Frame)`** — walks post-selection LIR to build
  the interference graph. Needs typed `LOperand` (`Mem`/`Imm`/`Owner`) + `LMark`/`LCopy`, none
  of which are in Rust LIR yet (slice-1 kept operands as text). Lands with the selector slice
  that first produces post-selection LIR on the Rust side.
- **Full `dampf.backend.Timing`** — the `lineCosts()` / `topLines()` pieces (C-line
  attribution). Only `Timing.of` (whole-function bounds) ships this slice; the per-line costs
  land with the selector + `LSourceLine` cost-column emission.
- **The real MIR→LIR selector** — `MirCodeGen`, `ArithSelection`, `BranchSelection`, …
  (~6 KLOC Java). Blocked only by its own scope now, not by the analyses: Ranges, CountedLoops,
  FrameLayout and Timing are all available.
- **`dampf.lir` passes** — Peephole, LLayout, BranchRelax, Widths, LocalLabels, ByteStretches,
  HighByteZero, RedundantLoads, DeadStores, KnownCarry, PlaceCheck, RegContents, ByteLoops.
  Each lands when the selector needs it to byte-identify.

Verification numbers

- `cargo test` in rust-codegen: 76 passed, 0 failed (61 pre-existing + 15 new: 5 FrameLayout,
  5 Timing, 5 PlaceColouring).
- `./gradlew rustFrameLayoutDiff`: 22/22 byte-identical on `frame-layout-known-passing.txt`,
  65 informational passes, 3 skipped, 1 mismatch outside the gate (compound_side_effects —
  Rust MIR Lower shape differs from Java's for this test, as it is outside rust-mir's own
  known-passing).
- `./gradlew rustTimingDiff`: 22/22 byte-identical on `timing-known-passing.txt`, 62
  informational passes, 2 skipped (missing headers for `fixed_point`, `published`), 4
  mismatches outside the gate.
- Existing harnesses (`rustLirTextDiff`, `rustRomDiff`, `rustWeightsDiff`, all MIR harnesses):
  green.

Measurements (Java LOC → Rust LOC)

- `FrameLayout.java` (653) → `backend/frame_layout.rs` (~530)
- `Timing.java` `of` + helpers (~250 of 536) → `backend/timing.rs` (~460, bulk is the Node/path
  state machine made explicit)
- `PlaceColouring.java` data types + `colour` + `coalesce` (~250 of 546) → `backend/place_colouring.rs`
  (~340; the `analyse` LIR walk is the deferred half)

Log

- Planned vertical build: FrameLayout first (the only piece whose input, pre-pass MIR + Ranges,
  Rust already owns), then Timing (needs LFunction, which only Java can produce today — hence
  the bundle approach), then PlaceColouring (compiled + unit-tested, no harness).
- FrameLayout came up byte-identical on the 22 weights-known-passing tests on the first full
  sweep. One tricky detail: Java's `IdentityHashMap<Value, Integer> index` keyed by `Value`
  identity → Rust `HashMap<InstrId, usize>`, since only instruction values go in (params/slots/
  consts never reach `needsPlace`). The read-value side still gates on `Value::Instr`.
- Found the right map for `uses` counting by reading the Java find_folds carefully: a PtrAdd's
  "other use" is anything other than a load/store base at operand 0. Matches first try.
- Timing's paths/visit DAG walk on collapsed loops was the biggest piece to get right. First
  draft used a NodeLike/NodeSlice generic abstraction → compile errors from trait
  object/slice coercion. Rewrote with a direct `&[Node]` + `&HashMap<BlockId, usize>` pair
  (node_of maps every block, including loop-body blocks, to their collapsed node after loop
  processing). Pipeline then matched Java on arith32 on first run.
- The `LIR text ↔ Timing` round-trip exposed one gap: the Rust LIR parser kept the cycles
  column as opaque text in slice-1, but slice-3a's printer now computes cycles from the opcode.
  The parser still strips them (correct for round-trip), and `LInstr::master` recomputes from
  the opcode in Timing, so the bundle path stays byte-identical even though Java's `.s` has
  cycles printed and Rust re-derives them.
- PlaceColouring was scoped down to the half that does not need typed LOperand. The data
  types, `rep`/`partner`/`blocker`, and the two algorithms (`coalesce`, `colour`) are a
  reviewable block that the selector slice can plug `analyse(LFunction, ...)` onto.

### 2026-12-10 — slice-3c

Coordinator dispatched this slice as "port the real MIR → LIR selector + MirCodeGen + a new
`rustLirDiff` harness." Pre-work audit changed the brief into its floor:

- Full-scope port is ~9.7 KLOC of Java: the 5 selectors + `Selection` + `SelectionPlan` +
  `MirCodeGen` (~6.6 KLOC) and the LIR peephole passes they feed (`RedundantLoads`, `Peephole`,
  `Widths`, `HighByteZero`, `KnownCarry`, `DeadStores`, `BranchRelax`, `ByteStretches`,
  `ByteLoops`; ~3.1 KLOC) — because even `wrap8.c`'s LIR output uses `.a8`/`.a16` wrapping
  around 8-bit immediates (Widths), per-C-line cycle attribution (Timing.lineCosts), source
  line text extraction, MIR instruction notes, i32 arithmetic selection, sign-extension
  patterns, and local-label renumbering.
- Reported four options to the coordinator (C: harness-only scaffolding, D: LIR-emitting tiny
  codegen, E: ArithSelection + MemorySelection + stripped MirCodeGen aimed at wrap8.c, F: the
  full task). Coordinator picked E with a D floor: if wrap8.c proves too far, land D-equivalent
  and defer the selectors to slice-3d.
- After studying the actual LIR Java produces for wrap8.c (i32 arithmetic through A + X + the
  frame; sext via `and / eor / sec / sbc` chains; redundant-load elimination tying every pair
  of statements together), decided the honest landing is the D floor.

What slice-3c ships

- **`backend::mir_codegen`** (~180 LOC Rust), stripped port of `dampf.backend.MirCodeGen`'s
  driver. Handles the single floor-option MIR shape: scalar globals and one `void test_main(void)`
  function whose single block is a sequence of `store i8 @g, <const>` + `ret`. Produces an
  `LFunction` with the right `.proc`/`.endproc`, block label, source-line headers, `.dbg line`
  directives, MIR notes, and selected LIR instructions. `LSourceLine.cycles` filled in via
  `line_costs::set` so the `[ n mc ]` sum prints on each header.
- **`backend::asm_writer`** (~160 LOC Rust), the LIR builder matching
  `dampf.backend.AsmWriter`'s surface: `ins` (tracks M via SEP/REP #$20), `note`, `source_header`,
  `label`, `open_proc`/`close_proc`, `a8`/`a16`, `dbg_line`, `blank`, `raw`, `into_function`.
  The richer surface (`insOp`, `mark`, `copy`, `loopBound`, `unknownInstructions`, `append`)
  lands in slice-3d with the selectors that need it.
- **`backend::line_costs`** (~60 LOC Rust), port of `dampf.backend.Timing.lineCosts`. Walks the
  LFunction's blocks, finds `LSourceLine` headers, sums the per-instruction master cycles
  until the next header (conditional branch → not-taken for best, taken for worst; everything
  else at its fixed cost), sets `cycles` on the header.
- **`backend::memory_selection`** — two public helpers: `store_i8_const_to_global` (the
  slice-3c scope, byte-identical for tiny.c) and `store_i16_const_to_global` (kept for the
  same sibling-fixture symmetry). Scaffolded for slice-3d to grow into the full Java
  `MemorySelection` (load, store of non-constant values, indirect addresses, copy, MVN).
- **`backend::arith_selection`** — empty module with a rustdoc map of the slice-3d port: one
  entry per MIR arithmetic instruction kind (`bin`, `cmp`, `shift`, `cast`), each writing into
  the AsmWriter against FrameLayout + Selection.
- **`codegen` rewrite** (~130 LOC Rust, down from 170) — now a thin wrapper: module prelude +
  globals + per-function `.segment` header, each function's body produced by
  `backend::mir_codegen::emit_function` and rendered to text via `lir::printer::print_with`.
  The same prelude/globals shape slice-2 had, so rustRomDiff's `tiny` entry stays byte-identical.
  Also exposes `emit_module_lir_text` for the LIR dump CLI.
- **`rust-codegen lir-dump <file.c>`** CLI subcommand: lex + parse + check + lower + MirCodeGen
  → `LPrinter`-byte-identical LIR text on stdout.
- **`java-side/LirDump.java`** (~80 LOC), the Java reference driver: runs the full `MirCodeGen`
  pipeline and prints every function's LFunction via `dampf.lir.LPrinter.print(unit, code)`.
  Mirrors `TimingDump` in shape (lives in `dampf.backend` to read the package-private `Written`
  map and call `Timing.lineCosts` directly).
- **`rustLirDiff`** Gradle task: per C test (exec corpus + fixtures), runs both drivers and
  byte-compares. Gated by `rust-codegen/lir-known-passing.txt`. Wired into `check`.
- **`rust-codegen/lir-known-passing.txt`**: seed of **1 entry** — `tiny`. Deliberately narrow
  so the slice lands a clean known-passing gate the slice-3d port can grow into without any
  stale "known-passing" entry lurking.

What slice-3c did **not** port (deferred to slice-3d)

- **ArithSelection** (587 LOC Java) — the full arithmetic op dispatcher: `Bin`, `Cmp`, `Cast`,
  `PtrAdd`, `Shift`. Needed by every non-trivial exec test.
- **MemorySelection, the rest** (~230 of 249 LOC Java) — `load`, non-constant `store`, indirect
  addresses (`[dp],y` via dampf_ptr), `copy` with MVN, byte-range reads/writes.
- **BranchSelection** (341 LOC), **CallSelection** (44 LOC), **Selection** (609 LOC),
  **SelectionPlan** (592 LOC) — register tracking, operand materialisation, scheduling plan
  (X loop counters, Y indexes, A forwards), phi copy expansion, instruction dispatch.
- **RegisterChoice** (1673 LOC) — intentionally not in this slice; floor option explicitly
  told to hard-code A-register for everything (which the slice-3c MirCodeGen does: no
  `aHolds`/`xHolds`/`yHolds` state).
- **SwitchSelection** (299 LOC), **IrqWindow** (360 LOC), **VariableBanks** (80 LOC),
  **TopLine** (9 LOC) — slice-3d/3e as the exec corpus they unlock lands.
- **LIR peephole passes** — `RedundantLoads` (545), `Peephole` (434), `Widths` (589),
  `HighByteZero` (394), `KnownCarry` (102), `DeadStores` (304), `BranchRelax` (152),
  `ByteStretches` (185), `ByteLoops` (392), `LocalLabels` (42), `PlaceCheck` (335). Needed for
  byte-stable LIR on realistic inputs (the tiny codegen's output is byte-stable without any of
  them). Each lands when the selector it supports needs it to byte-identify.
- **`PlaceColouring::analyse`** (LIR walk) — still blocked on typed `LOperand` + `LMark`/`LCopy`;
  slice-3c's codegen does not need it.
- **Full `dampf.backend.Timing`** — `topLines()` / C-line attribution for the timing report.
  `lineCosts` is the only piece slice-3c ships; `topLines` lands with the selector + the
  `LSourceLine` cost-column emission the real exec corpus needs.

Verification numbers

- `cargo test` in `rust-codegen/`: 76 passed, 0 failed (same count as 3b; no new unit tests —
  the new modules are tested end-to-end by `rustLirDiff`).
- `./gradlew rustLirDiff` (raw MIR): 1/1 byte-identical on `lir-known-passing.txt` (`tiny`). 88 skipped
  (exec corpus outside slice scope; expected). 4 informational mismatches (`c23_generic` and
  `c23_static_assert` where the tiny MirCodeGen's shape accepts the MIR but the LIR differs
  from Java's more complete output; `fixed_point` and `published` where `LirDump`'s include
  path is not wired — benign, gate not expected).
- `./gradlew rustRomDiff`: `tiny` stays byte-identical to Java (the ROM pipeline now goes MIR
  → LIR structures → `lir::printer::print_with` → ca65 text → asm → linker → rom; the ca65
  text has source-line headers, cycle columns, MIR notes, `.dbg line` and `.a8`/`.a16`
  directives in addition to the slice-2 bare instructions, but the asm::assembler strips
  comments and consumes those directives, so the ROM bytes match).
- `./gradlew build`: passes; all existing harnesses stay green.

Measurements (Java LOC → Rust LOC)

- `AsmWriter.java` (142) → `backend/asm_writer.rs` (~160, including rustdoc)
- `Timing.lineCosts` (~40 of 536) → `backend/line_costs.rs` (~60)
- `MirCodeGen.java` (1599, driver only) → `backend/mir_codegen.rs` (~180 for the floor scope)
- `MemorySelection.java` (249) → `backend/memory_selection.rs` (~40 for the two store-const paths)
- `ArithSelection.java` (587) → `backend/arith_selection.rs` (0; empty scaffold)

Log

- Reset the branch from the old `main` tag to `origin/develop`; ran `./apmw install`.
- Dumped Java's `TimingDump --bundle` output for `wrap8.c` and `tiny.c`: `wrap8.c`'s LIR is
  285 lines of i32 arithmetic through `dampf_frame+0`/`dampf_frame+2`/…, with sign-extension
  via `and / eor / sec / sbc`, `and / eor / sec / sbc / sta / ldx #$0000 / cmp #$8000 / bcc @Lk
  / dex / @Lk:` for i8 → i32 sext, and RedundantLoads already fused across adjacent statements.
  `tiny.c`'s LIR is 18 lines and sits entirely in the floor scope.
- Escalated to the coordinator with four scope options (C/D/E/F); coordinator approved E with
  a D floor and instructed me to pick the floor if wrap8.c proves too far.
- Decided the floor: wrap8.c needs ArithSelection + MemorySelection.load + RedundantLoads +
  Peephole + Widths + the full `Selection`/`SelectionPlan` scheduling, which is slice-3d not
  slice-3c.
- Wrote `java-side/LirDump.java` mirroring `TimingDump`; compiled and ran against tiny.c and
  wrap8.c to lock in the reference output.
- Ported `AsmWriter`, `Timing.lineCosts`, and the stripped MirCodeGen. Rewrote `codegen/mod.rs`
  to go through the LIR structures. First end-to-end run on `tiny.c` matched Java's LIR
  byte-for-byte; `.sfc` stays byte-identical to slice-2's output.
- Wired `rustLirDiff` in `build.gradle.kts` on the same shape as `rustTimingDiff` (per-C-test,
  two drivers, byte-compare, gated by a known-passing file, disjoint from
  `known-passing.txt`). Added `tiny` to `lir-known-passing.txt`.
- `./gradlew build` green; `cargo test` green; `./gradlew rustLirDiff` green (1/1).

### 2026-12-10 — slice-3d

Coordinator dispatched this slice as "ArithSelection skeleton → full + RedundantLoads + BranchRelax
→ first exec-test LIR byte-identical". Pre-work audit changed the brief:

- Dumped Java's `LirDump` for `wrap8.c`: 212 lines of i32 arithmetic through `dampf_frame`,
  with `and/eor/sec/sbc` sign-extension ladders feeding `cmp #$8000 / bcc @Lk / dex / @Lk:`
  sign-store blocks, RedundantLoads already fused across adjacent statements, and `.a8`/`.a16`
  directives placed by `Widths`. The pipeline that produces that text is `MirCodeGen.function`
  (~1.4 KLOC Java) → `Selection` + `SelectionPlan` (609 + 592 LOC) → `ArithSelection` +
  `MemorySelection.load` + `BranchSelection` + `CallSelection` + `SwitchSelection` + the
  `MemorySelection` store/copy/MVN paths → `RegisterChoice` (1673 LOC) → the ten LIR peephole
  passes (`RedundantLoads` 545, `Peephole` 434, `Widths` 589, `HighByteZero` 394, `KnownCarry`
  102, `DeadStores` 304, `ByteStretches` 185, `ByteLoops` 392, `BranchRelax` 152,
  `LocalLabels` 42). Total critical path to byte-identical `wrap8.c`: ~8.5 KLOC Java →
  ~6 KLOC Rust. A focused slice does not fit; realistic numbers escalated to the coordinator.
- Reported four options (A: brief's A — wrap8.c only ~6 KLOC Rust, B: brief's C — ArithSelection
  full + RedundantLoads + BranchRelax, no exec green, ~1.3 KLOC Rust, C: smallest honest step
  — BranchRelax + LocalLabels only, D: selector-only pre-peephole). Coordinator picked B.

What slice-3d ships

- **`lir::operand`** (~340 LOC Rust) — port of `dampf.lir.LOperand` (ADR-6F8NBFAQ): `Acc`, `Imm`,
  `Mem` (width/base/offset/index/indirect/owner), `Label`, `Raw`, plus the `Owner` type, `Width`
  and `Index` enums. `LOperand::parse(mnemonic, text)` reads ca65 text back; `text()` prints.
  Round-trips through `parse → text` byte-for-byte. Owner is not part of equality (two memory
  places at one address are the same operand). Nine unit tests cover the shapes and the
  round-trip.
- **Rust `LInstr` extensions** — `relaxable: bool` field + `op()` derivation via the operand
  parser + `length()`, `is_jump`, `is_return`, `is_short_branch`, `falls_through`, `ends_block`,
  `target`, `with_operand`, `with_mnemonic`; plus `LBlock::last`, `instrs`, `bytes`, `is_data`;
  `LFunction::items`, `rebuild`, `instrs`, `successors`, `block_index` (+ unnamed-label target
  resolution); `LDirective::trivia`, `data`, `data_bytes`. Mirrors `dampf.lir.LInstr`,
  `LBlock`, `LFunction`, `LDirective` in shape.
- **`lir::layout`** (~70 LOC Rust) — port of `dampf.lir.LLayout`: `label_offsets`,
  `block_offsets`, `reaches(at, to)` (the signed 8-bit displacement window), and
  `short_branches_reach(f)` for the whole-function sanity check.
- **`lir::reg_contents`** (~200 LOC Rust) — port of `dampf.lir.RegContents` (ADR-6F8NBFAQ).
  `State { a, x, y }` with set intersection as `meet`; `entries(f)` dataflow over the CFG;
  `after(i, s)` matches Java's 150-line `switch` on mnemonic (writes-memory/trackable/
  writes-any-place handling, `sep #$20` wiping A, `rep` not restoring, calls clearing all,
  tax/tay/txy/tyx copying sets, x8 wiping index regs). Five unit tests cover the key cases.
- **`lir::passes::redundant_loads`** (~360 LOC Rust) — port of `dampf.lir.RedundantLoads`.
  `run()` does `hoist_over_test` (up to 64 rounds) + `hoist` + `remove`. `remove()` drops
  loads a register already holds (or rewrites to `CMP #$0000` if C is live, or to a transfer
  `TXA/TYA/TAX/TYX/TAY/TXY` if another register holds it, or fuses `LDA x ; ADC y` to
  `ADC x` when A holds y and the op is commutative). `hoist()` moves a load to predecessor
  blocks that do not already hold the value. `hoist_over_test()` moves a loop-body's leading
  load to the entry of its test. `flags_live_out` and `a_live_out` are the two dataflow
  helpers; `reads(instr)` / `writes(instr)` are the per-mnemonic flag tables. Four unit tests
  cover the common shapes.
- **`lir::passes::branch_relax`** (~230 LOC Rust) — port of `dampf.lir.BranchRelax`. Three
  rewrites: `JMP T → BRA T` where it reaches; `Bc @s / JMP T / @s:` (branch over jump) →
  `B!c T`; `Bc @s / ... / @s: JMP T` (branch to a jump nothing falls into) → `Bc T` + the
  jump goes. Runs until a round makes no changes. `inverse(branch)` maps `bne↔beq`, …; the
  layout check calls `layout::reaches`. Five unit tests cover the shapes.
- **`backend::arith_selection`** (~550 LOC Rust) — port of `dampf.backend.ArithSelection`
  (587 LOC Java). All of Java's methods are there, line-by-line: `select` dispatcher,
  `bin` with the full `BinOp` switch (`Add`, `Sub`, `And`, `Or`, `Xor`, `Mul` including the
  CPU multiplier path for byte factors, `Udiv`, `Urem`, `Sdiv`, `Srem`, `Shl`, `Lshr`,
  `Ashr`, `Abds`); `cast` with sext/zext/trunc; `shift` + `unrolled_shift` + `shift_a` +
  `step_both`; `multiply_by` (NAF strength reduction via `rust_mir::passes::strength_reduce::naf`);
  `load_signed_16`, `store_with_sign`, `sign_extend`; `inc_dec`, `stays_byte`, `byte_factors`,
  `stored`, `in_place`. Consumes a `SelectionCtx` trait that abstracts the Selection state
  (places, forward/folded/fused/masked/clean/x-step/x-resident sets, A-holds, ranges, m8,
  interrupt, labels, `branch.difference`, AsmWriter extensions `mark_copy`, `loop_bound`).
  Eleven unit tests exercise ADD/SUB/AND, SEXT/ZEXT/TRUNC, unrolled shift, `multiply_by`,
  `load_signed_16` — with a `MockCtx` recorder that captures every `ins` call.

What slice-3d did **not** port (deferred to slice-3e+)

- **`Selection`** (609 LOC Java) — the orchestrator that owns `place`, `fused`, `forward`,
  `masked`, `clean`, `aHolds`, `xSteps`, `xResident`, `incoming`, `ranges`, `out`, `layout`,
  `labels`; the methods `operand(v, w)`, `dest(b, w)`, `ins(...)`, `result(b, w)`,
  `maskResult(b)`, `flagsOf(op)`, `loadAlways(op)`, `label()`, `place(label)`, plus
  the statics `words`, `imm`, `number`, `reg`, `throughCopies`. ArithSelection's
  `SelectionCtx` trait is the slot it plugs into.
- **`SelectionPlan`** (592 LOC Java) — the pre-pass that decides where each value lives
  (frame, X-resident, X-step, forward, folded, fused). Reads `FrameLayout` + `Ranges`.
- **`MirCodeGen` driver growth** (~1400 LOC remaining) — the whole walk: `generate()`,
  `function()`, `write(MFunction, Selection)`, the per-op `switch` that calls into
  `arith`/`branch`/`memory`/`calls`/`switches`, the φ copy expansion, `genLink`, `genAll`
  for the pass pipeline, `highX`, `resultInA`, callee bookkeeping.
- **`BranchSelection`** (341 LOC Java), **`CallSelection`** (44 LOC Java),
  **`MemorySelection`** rest (~230 of 249 LOC Java) — load/store non-const, indirect `[dp],y`,
  copy with MVN, byte ranges — the rest of the slice-3e selectors.
- **`RegisterChoice`** (1673 LOC Java) — register assignment: `highX`, `aHolds`, `xHolds`,
  `yHolds` state tracking, forward vs stored vs folded decisions, phi-copy minimization.
  The brief explicitly flagged this as the big one; still deferred.
- **LIR peephole passes** — `Peephole` (434), `Widths` (589), `HighByteZero` (394),
  `KnownCarry` (102), `DeadStores` (304), `ByteStretches` (185), `ByteLoops` (392),
  `LocalLabels` (42). Each lands when the selector it supports needs it to byte-identify.
  `RedundantLoads` and `BranchRelax` ship this slice; `LocalLabels.renumber` is small but
  did not belong without the selector that produces its input.
- **`PlaceColouring::analyse`** (LIR walk) — still blocked on the full selector that first
  produces post-selection LIR on the Rust side.

Verification numbers

- `cargo test` in `rust-codegen/`: 115 passed, 0 failed (76 pre-existing + 39 new: 9
  `lir::operand`, 1 `lir::layout`, 5 `lir::reg_contents`, 4 `lir::passes::redundant_loads`,
  5 `lir::passes::branch_relax`, 11 `backend::arith_selection`, 4 others uncovered now
  through added pathways).
- `./gradlew rustLirDiff` (raw MIR): 1/1 byte-identical on `lir-known-passing.txt` (`tiny`). No new
  entries; wrap8.c requires the selector plumbing deferred to slice-3e.
- `./gradlew rustRomDiff`: `tiny` still byte-identical to Java.
- `./gradlew rustWeightsDiff`, `rustFrameLayoutDiff`, `rustTimingDiff`: green.
- `./gradlew build`: passes.

Measurements (Java LOC → Rust LOC)

- `LOperand.java` (220) → `lir/operand.rs` (~340 incl. tests)
- `LInstr.java` extensions (~80 of 224) → inline in `lir/mod.rs` (~100 new LOC)
- `LLayout.java` (90) → `lir/layout.rs` (~70)
- `RegContents.java` (200) → `lir/reg_contents.rs` (~230 incl. tests)
- `RedundantLoads.java` (545) → `lir/passes/redundant_loads.rs` (~540 incl. tests)
- `BranchRelax.java` (152) → `lir/passes/branch_relax.rs` (~230 incl. tests)
- `ArithSelection.java` (587) → `backend/arith_selection.rs` (~750 incl. the SelectionCtx
  trait surface + MockCtx tests)

Total slice-3d: ~2.3 KLOC of Rust (production + tests).

Log

- Pulled the task; audited the wrap8.c LIR with Java's `LirDump`. Sent the four-option scope
  escalation to the coordinator; coordinator picked B (ArithSelection full + RedundantLoads
  + BranchRelax, unit tests only).
- Ported `LOperand` first: direct translation of Java's sealed interface to a Rust enum with
  per-variant structs and a round-trip parser. Round-trip tests caught one bug in the memory
  parser (prefix had to come before the name char check).
- Extended `LInstr` with `op()` + `relaxable` + the length/target/short-branch/jump/return
  predicates + the `with_operand` / `with_mnemonic` builders. Updated three callers (parser,
  printer-test helper, asm_writer, timing-test) to pass the new `relaxable: false` field.
- Ported `LLayout.reaches` + `label_offsets` + `block_offsets` + `short_branches_reach`.
  One-pass port; signed 8-bit window test covers the edges.
- Ported `RegContents`: `State.meet` as set intersection; the `after(i, s)` logic is a
  faithful translation of Java's method. `writes_memory` handled first (forgets adjacent
  frame places), then the X/Y transfer effects, then the `x8` wipe, then the A update.
- Ported `RedundantLoads` in three passes: `remove` (the main pass; handles held-load
  elimination, CMP #0 rewrite when C is live, `LDA` → `TXA`/`TYA` transfer when another
  register holds, `LDA x; ADC y` → `ADC x` commutative fuse); `hoist` (move a leading load
  to predecessor blocks that do not already hold it); `hoist_over_test` (move a loop-body's
  leading load to the test's entry). Four unit tests on the common shapes.
- Ported `BranchRelax`: three rewrites run in rounds to a fixed point. The reach check
  picks up `LLayout::reaches`; the `inverse` branch map is a flat `match`. Five unit
  tests cover the shape and the long-reach fallback.
- Ported `ArithSelection` against a `SelectionCtx` trait. The real `Selection` lands in
  slice-3e implementing this trait; the trait captures every Java field/method
  ArithSelection reads or calls. The `MockCtx` in tests is a recorder that answers
  `operand`/`dest` from a lookup and captures every emitted `(mnemonic, operand text)`.
  Eleven unit tests cover ADD/SUB/AND (with the A-holds swap), SEXT/ZEXT/TRUNC, unrolled
  shift, the sign-store ladder, and `multiply_by`.
- All 115 `cargo test`s pass; `./gradlew build` passes; all five rust diff harnesses stay
  green on their existing known-passing sets. wrap8.c is not yet green on `rustLirDiff` —
  it needs the selector plumbing deferred to slice-3e.

### 2026-12-10 — slice-3e

Coordinator dispatched this slice as "continue toward wrap8.c LIR byte-identical" with three
candidate scopes (A: Selection + SelectionPlan + MirCodeGen visitor; B: Widths + HighByteZero
+ LocalLabels, unit tests only; C: minimal RegisterChoice). Pre-work audit measured the Java
references at 589 + 394 + 42 LOC and confirmed each pass takes its external dependencies
(weights, `zero_extended` predicate) as parameters, so each can land as a unit-tested port
without the selector feeder.

**Caveat recorded in this slice:** Widths runs after `ByteStretches` and `ByteLoops` in the
Java pipeline (`Widths` generalises them). Those two passes, and `Weights::for_lir_blocks` /
`lir_loops` on the LIR-block side of Weights, are prerequisites for byte-identical exec-test
coverage once the production Widths pipeline runs — not for the unit tests this slice ships.
`Selection` + `SelectionPlan` + `MirCodeGen` visitor stay slice-3f scope.

Coordinator approved option B.

What slice-3e ships

- **`lir::passes::local_labels`** (~50 LOC Rust, port of `dampf.lir.LocalLabels`, 42 LOC
  Java). One function `renumber(f, prefix)` → `HashMap<String, String>` renames every label
  starting with `prefix` to `prefix + 0`, `prefix + 1`, … in definition order, then rewrites
  branch operands and rebuilds the function. Five unit tests cover the renumbering, non-matching
  labels, the empty-function case, no matches, and the "local label with extra text" panic.
- **`lir::passes::high_byte_zero`** (~560 LOC Rust, port of `dampf.lir.HighByteZero`, 394
  LOC Java). `run(f, zero_extended)` runs the main loop (up to 64 rounds, each calling
  `once`). `once` builds the `zero_before` dataflow (which high bytes of A/X/Y are known 0
  before each instruction, keyed by `(block_idx, instr_idx_within_instrs)` — Rust's answer to
  Java's `IdentityHashMap<LInstr, Integer>`) and the flags-live-out map (reusing
  `redundant_loads::RedundantLoads::flags_live_out`), walks each reachable block looking for
  16-bit stretches, and calls `convert` on each. `convert` is the Java method translated
  line-by-line: computes which instructions narrow, chooses between "whole" (REP and SEP go),
  "down" (REP moves down to the first bad), or "up" (SEP moves up past the last bad);
  computes gain by comparing 16-bit and 8-bit cycles; rewrites the block if gain > 0.
  Helpers: `as8`, `narrows`, `dropped` (whether `AND #$00FF` can go), `is_width`,
  `zero_extended_op`, `after` (the transfer function). Eight unit tests cover the
  transfer function (`lda #$small`, `jsr` wipes, `tax` copies), `zero_before` dataflow,
  the "whole" narrowing on a two-stretch function, and no-op cases.
- **`lir::passes::widths`** (~900 LOC Rust, port of `dampf.lir.Widths`, 589 LOC Java). Places
  `REP #$20` / `SEP #$20` switches across the whole function via a weighted min-cut.
  - `run(f, result_in_a, weights, fast_rom)` builds the four-kind classification
    (`Switch`/`Any`/`Fixed`/`Free`), the min-cut graph (source=16-bit, sink=8-bit), and
    rewrites each block on the cut's widths.
  - **Graph:** Dinic's algorithm in `Vec`-backed adjacency lists (nodes, cap, next, head, to).
    `unary` costs, `fix` to a side via INF edges, `pair` for width-change costs, `implies`
    for the high-byte-reader edges. `cut()` runs BFS + DFS augment until blocked, then
    reads the min-cut via the residual graph.
  - **High-byte readers:** `high_byte_readers` walks the function's code graph from each
    `Free` instruction; `scan` emits either an `implies` edge (reader gets 16 bits only
    if the producer does) or a hard `fix(n, true)` (reader is Fixed or a return-in-A /
    `READ_C` instruction).
  - **Rewrite:** `rewrite_block` produces the new block items for the cut's widths,
    inserting `rep #$20` / `sep #$20` at width changes, wrapping 8-bit immediates of 16-bit
    code in `.a8` / `.a16` directives.
  - **Guards:** `entry_widths` (BFS from block 0 at width 16) returns `None` on a conflict,
    and `run` returns 0 then. `consistent(f)` re-checks the rewritten LIR against
    `depends_on_width` (opcodes whose length or cycles differ by width); if either guard
    fails, the old items are restored (`f.rebuild(old)`).
  - Twelve unit tests cover the Graph primitives (`fix`, `unary`), `empty` and
    consistency guards, `entry_widths` / `consistent`, the `narrows` predicate (accepts simple
    `lda _g`, rejects hardware registers and live-N), `depends_on_width`, and a smoke run
    that a simple function stays intact.

What slice-3e did **not** port (deferred to slice-3f+)

- **`ByteStretches`** (185 LOC Java) and **`ByteLoops`** (392 LOC Java) — Widths generalises
  them; the real pipeline runs ByteStretches → ByteLoops → Widths. Each lands when the
  byte-identical exec-test coverage needs it.
- **`Weights::for_lir_blocks`** (deferred since slice-3a) — the LIR-block side of Weights
  that feeds real block weights to Widths. The unit tests pass synthetic weights; production
  use needs this.
- **`Selection`** (609 LOC), **`SelectionPlan`** (592 LOC), **`MirCodeGen` visitor growth**
  (~1400 LOC remaining), **`RegisterChoice`** (1673 LOC) — the selector plumbing.
  `ArithSelection`'s `SelectionCtx` trait (slice-3d) still has no producer.
- **Remaining LIR peephole passes** — `Peephole` (434), `KnownCarry` (102), `DeadStores`
  (304), `PlaceCheck` (335). Each lands when the selector it supports needs it to
  byte-identify.
- **`PlaceColouring::analyse`** (LIR walk) — still blocked on the full selector that first
  produces post-selection LIR on the Rust side.

Verification numbers

- `cargo test` in `rust-codegen/`: 140 passed, 0 failed (115 pre-existing + 25 new: 5
  LocalLabels, 8 HighByteZero, 12 Widths).
- `./gradlew build`: passes.
- `./gradlew rustLirDiff`, `rustRomDiff`, `rustFrameLayoutDiff`, `rustTimingDiff`,
  `rustWeightsDiff`, `rustLirTextDiff`: green on their existing known-passing sets (the new
  passes have no driver yet; the harness coverage is unchanged this slice).

Measurements (Java LOC → Rust LOC incl. tests)

- `LocalLabels.java` (42) → `lir/passes/local_labels.rs` (~180 incl. tests)
- `HighByteZero.java` (394) → `lir/passes/high_byte_zero.rs` (~750 incl. tests)
- `Widths.java` (589) → `lir/passes/widths.rs` (~900 incl. tests, including the Dinic graph)

Total slice-3e: ~1.8 KLOC of Rust (production + tests).

Log

- Pulled the task; reset the branch from the old `main` tag onto `origin/develop` to pick
  up slice-3d (#205) and the MIR Inline slice (#204); ran `./apmw install`; symlinked
  `.mesen` from the main checkout.
- Audited the three Java passes; sent a scope escalation to the coordinator with Option B
  (the three passes) and Option A (the selector plumbing) as alternatives. Coordinator
  approved B and asked to record the ByteStretches/ByteLoops + `Weights::for_lir_blocks`
  prerequisites in JOURNAL.
- Ported `LocalLabels` first — line-by-line port. The Rust version does a definition-order
  scan (map populated in order), then rewrites labels and branch operands, then rebuilds.
  Panics on a label whose text has more than `name:` (matches Java's `IllegalStateException`).
  Five unit tests passed on first run.
- Ported `HighByteZero`. The trickiest bit was keying the dataflow state by
  `(block_idx, instr_idx_within_block.instrs())` instead of Java's `IdentityHashMap<LInstr,
  Integer>` — in Rust the LInstrs don't survive a `f.rebuild()`, so identity isn't an option.
  The `convert` function was a careful port: `last_bad` uses `isize` since it starts at
  `from - 1` which may be -1. The `imm`-wrapping-in-`.a8`/`.a16` check that Java does by
  `n != i` identity comparison becomes a value comparison in Rust (mnemonic/operand/m16
  difference + is-immediate + not-ANY_WIDTH). The first test case setup was wrong
  (didn't establish B=0 before the stretch); rewrote to use a two-stretch function where
  the first stretch's `lda #$0001` establishes A=1 and the second's REP/LDA/SEP narrows
  via "whole". All eight tests then passed.
- Ported `Widths`. The Dinic graph is the bulk (~180 LOC Rust) — translated from Java's
  `int[]`-backed adjacency lists to Rust `Vec<i32>`/`Vec<i64>`, with careful attention to
  the `cap[e ^ 1]` back-edge trick (the XOR pairs stay valid because edges are added two at
  a time). The `scan` function for high-byte readers takes a `Vec<(usize, LInstr)>` so each
  instruction knows its k index for `kind`/`node`/`wide` lookups (Java uses identity maps on
  the raw list). `rewrite_block` mirrors Java's `rewrite` closely, including the trailing
  `switchTo(endWide)` when a fall-through doesn't end a block. Twelve tests cover the Graph
  primitives, `narrows`, `depends_on_width`, `consistent`, `entry_widths`, and a smoke run.
- `./gradlew build` passes (20m 27s); `cargo test` in rust-codegen passes (140 tests).

### 2026-12-10 — slice-3f

Coordinator dispatched this slice as "continue toward wrap8.c LIR byte-identical" with four
candidate scopes (A: Selection + SelectionPlan + MirCodeGen visitor; B: ByteStretches +
ByteLoops + Peephole; C: minimal RegisterChoice; D: combination). Pre-work: slice-3e noted that
ByteStretches + ByteLoops are prerequisites for Widths to run on real exec tests, and all three
LIR peephole passes depend only on `RedundantLoads::flags_live_out` + `RegContents` (both
shipped slice-3d). Option B picked as the natural continuation — same shape as slice-3e's work.

Coordinator approved option B.

What slice-3f ships

- **`lir::passes::byte_stretches`** (~410 LOC Rust incl. tests, port of `dampf.lir.ByteStretches`,
  185 LOC Java). `run(f) → usize` walks each block for `REP #$20` where A is already 8-bit,
  finds the matching `SEP #$20` that ends a convertible stretch (loads, AND/ORA/EOR, ADC/SBC
  whose carry does not come from the stretch, ASL A, INC/DEC A, TXA/TYA, instructions that do
  not touch A; no stores, right shifts, compares, XBA, TAX/TAY, calls, pushes, nor loads from
  hardware registers), checks `after_is_safe` (no flag of the stretch is read before being set
  again, and A's high byte is not read before A is reloaded, matching Java's conservative
  `readsWholeA` for calls/returns), and narrows the stretch to 8 bits: REP and SEP go, immediates
  of A get their low byte, `.a8`/`.a16` directives wrap the stretch. Six unit tests cover the
  happy path, the four rejection cases (flags read after, store inside, carry from stretch,
  immediate as expression, hardware register long operand).
- **`lir::passes::byte_loops`** (~790 LOC Rust incl. tests, port of `dampf.lir.ByteLoops`, 392 LOC
  Java). `run(f, result_in_a) → usize` runs up to 64 rounds of `once`, which:
  - Builds predecessors and finds natural loops via iterative DFS (matching Java's algorithm
    exactly: stack of (block, next-successor), on-stack = back-edge target, body = all blocks
    that reach the back-edge source without passing the header).
  - Sorts loops outermost-first (by size descending).
  - For each loop, `convert` checks: single header, each loop block starts and ends with 16-bit,
    width switches are `REP`/`SEP #$20` only, non-width instructions are either `ANY_WIDTH` (
    index regs, carry, branches, XBA, pushes) or narrowable (`SAME_LOW_BYTE` on A, not a hardware
    register long operand, immediate known, ADC/SBC carry from CLC/SEC in-block). Guards on
    entries (single successor, ends in 16-bit) and exits (reached from loop only, starts 16-bit);
    flag live-out check across all narrow instructions in loop blocks; A-live-at-start check
    on exits where narrowing would corrupt the high byte; `reads_back` text-order width-tracking
    check that matches Java's LParser follow-edges behaviour.
  - Rewrites loop bodies: drops inner `REP`/`SEP`, narrows marked instructions with `.a8`/`.a16`
    directives, flips m16=true→false on everything else in the loop; inserts `SEP #$20` before
    the fall-through/jump to the header in each entry, inserts `REP #$20` at the start of each
    exit block; calls `drop_pairs` to collapse any mismatched REP/SEP that now stand next to
    one another with only width-indifferent code between them.
  - Six unit tests cover natural-loop detection, `ends_in_16`, `narrows` (ADC needing CLC
    before), `drop_pairs` collapsing, a no-switches rejection, and a positive conversion
    (`SEP / STZ t,X / REP / INX / CPX / BNE`-style loop in the Java javadoc).
- **`lir::passes::peephole`** (~720 LOC Rust incl. tests, port of `dampf.lir.Peephole`, 434 LOC
  Java). `Peephole::new().run(f) → usize` runs five rules on each block plus the compare-with-zero
  pass:
  - `STA p / LDX p` → `STA p / TAX` (likewise LDY/TAY), 2 cycles cheaper, plain memory only.
  - `REP #$20 / SEP #$20` with 8-bit A before: both go.
  - `LDA x / XBA / AND #$00FF` → `LDA x+1 / AND #$00FF` (the high byte of the word at x is at
    x+1); the `plus_one` helper consults `snes::in_direct_page` to decide whether the new
    offset still fits the direct-page frame.
  - `k × LSR A / m × ASL A, m > k` → `AND #mask / (m-k) × ASL A` with `mask = 0xFFFF & ~((1<<k)-1)`.
  - `CMP #0`, `CPX #0`, `CPY #0` dropped where N/Z describe that register in the same width
    already (via the `describes` dataflow over the CFG) and C is not read.
  - `indexOpsAbove`: `LDA x / LDX #k / CMP #0` → `LDX #k / LDA x / CMP #0` to let the CMP get
    dropped. Moves only index loads/transfers whose source is immediate/frame, where stores
    between the LDA and the CMP don't alias the loaded index (`crosses` check), and the setter
    of A's flags writes only A (`only_a`).
  - Six unit tests cover each rule (STA/LDX fuse, REP/SEP cancellation, LSR/ASL folding,
    LDA/XBA/AND reduction, CMP #0 drop after LDA, index-load-above-LDA move).

What slice-3f did **not** port (deferred to slice-3g+)

- **`Selection`** (609 LOC), **`SelectionPlan`** (592 LOC), **`MirCodeGen` visitor growth**
  (~1400 LOC remaining), **`RegisterChoice`** (1673 LOC) — the selector plumbing.
  `ArithSelection`'s `SelectionCtx` trait (slice-3d) still has no producer.
- **`KnownCarry`** (102 LOC), **`DeadStores`** (304 LOC), **`PlaceCheck`** (335 LOC) — remaining
  LIR peephole passes. Each lands when the selector it supports needs it to byte-identify.
- **`Weights::for_lir_blocks`** — the LIR-block side of Weights that feeds real block weights to
  Widths. Still unit-tested with synthetic weights.
- **`PlaceColouring::analyse`** (LIR walk) — still blocked on the full selector.

Verification numbers

- `cargo test` in `rust-codegen/`: 158 passed, 0 failed (140 pre-existing + 18 new: 6
  ByteStretches, 6 ByteLoops, 6 Peephole).
- `./gradlew build`: passes (19m 37s).
- `./gradlew rustLirDiff`, `rustRomDiff`, `rustFrameLayoutDiff`, `rustTimingDiff`,
  `rustWeightsDiff`, `rustLirTextDiff`: green on existing known-passing sets (no new entries
  this slice; the new passes have no selector producer yet, matching slice-3e's shape).

Measurements (Java LOC → Rust LOC incl. tests)

- `ByteStretches.java` (185) → `lir/passes/byte_stretches.rs` (~410)
- `ByteLoops.java` (392) → `lir/passes/byte_loops.rs` (~790, including the iterative DFS and
  `drop_pairs` state)
- `Peephole.java` (434) → `lir/passes/peephole.rs` (~720, including the CFG `describes` dataflow,
  `indexOpsAbove`, and `plus_one` for direct-page/absolute frame spilling)

Total slice-3f: ~1.9 KLOC of Rust (production + tests).

Log

- Pulled the task; rebased from `main` onto `origin/develop` to pick up slice-3e (#207);
  ran `./apmw install`; symlinked `.mesen` from the main checkout.
- Audited the three Java passes; sent a scope escalation to the coordinator with Option B
  (the three passes). Coordinator approved.
- Ported ByteStretches first — direct translation of Java's method. The simple-stretch test
  initially failed because the final `rtl` triggered Java's conservative "returns may read A
  in full" check; rewrote the test to reload A with an `lda _val` after the SEP before the
  RTL (the realistic pattern), then it narrowed as expected.
- Ported ByteLoops — the biggest of the three. Iterative DFS for natural-loop detection is a
  direct port; the only subtlety was that Rust's lifetime rules forced the `&mut f.blocks[*p]`
  pattern over Java's `items = p.items(); items.add(...)`. Positive conversion test (the
  `SEP / STZ t,X / REP / INX / CPX / BNE` loop) passed on first attempt once `drop_pairs` was
  wired in.
- Ported Peephole — five apply rules + the compare-with-zero pass + `indexOpsAbove`. The
  `describes` dataflow is a direct port (worklist over blocks, meet by bitwise AND, reset at
  the entry); `plus_one` consults `snes::in_direct_page` for the direct-page→absolute spill
  rule. All 6 tests passed on first run after fixing one dead-code warning.
- `./gradlew build` green (19m 37s); `cargo test` in rust-codegen green (158 tests).

### 2026-12-10 — slice-3g

Coordinator dispatched this slice as "continue toward wrap8.c LIR byte-identical" with four
candidate scopes (A: Selection + SelectionPlan with unit tests; B: MirCodeGen visitor driver;
C: Selection + SelectionPlan + MirCodeGen visitor aiming at wrap8.c green; D: combinations).
Pre-work audit flagged that wrap8.c byte-identity still needs `RegisterChoice` (1673 LOC) +
`BranchSelection` (341) + `CallSelection` (44) + the rest of `MemorySelection` (~230) on top
of Selection/SelectionPlan/MirCodeGen — 3+ KLOC of Rust more, too large for one slice.

Coordinator approved **Option A**: port Selection + SelectionPlan with unit tests, wire
ArithSelection's `SelectionCtx` trait to the new `Selection`. MirCodeGen growth and
BranchSelection + RegisterChoice stay deferred to slice-3h+. No exec-test green this slice.

What slice-3g ships

- **`crate::snes` extensions** — port of `SnesTarget`'s `Reach` enum (`DataBank` / `Long`),
  `variable(bank)`, `rom_data()`, `number_reach()`, `FRAME_BANK`, `STACK`, `MAX_FRAME`
  constants. The slice-2 `snes.rs` only had the memory-map constants the assembler needed;
  Selection reads these at every operand materialisation.
- **`backend::selection`** (~1060 LOC Rust incl. tests, port of `dampf.backend.Selection`
  609 LOC Java) — the shared state of instruction selection. Owns the `Function`, `Ranges`,
  `FrameLayout`, `AsmWriter`, plus the running register trackers (`m8`, `a_holds: Holds`,
  `x_holds`, `y_holds`, `nz_from_a`, `last_transfer`, `held_rep`, `held_and`, `ptr_p_val`,
  `ptr_q_val`, `x_taken`). Also holds the SelectionPlan outputs (`forward`, `masked`,
  `clean`, `y_indexes`, `x_resident`, `x_steps`, `x_blocks`, `x_bounds`) and the
  FrameLayout-sourced `fused` + `folded` sets, so sibling selectors can read them without a
  field split.
  - **The central dispatch `Selection::ins(mnemonic, operand)`** — translated line-by-line
    from Java: catches `rep #$20` + `and #$00FF` as held state, folds them through a
    following `sep #$20` (both go), elides a `lda` of an operand `a_holds` tracks, elides a
    `ldx`/`ldy` of what X or Y already holds, then emits and calls `track()`.
  - **`track`** sets `last_transfer`, `nz_from_a`, drops `x_holds`/`y_holds` on any memory
    write that may alias them, clears `a_holds` on any operation that changes A, and seeds
    `a_holds` with the new operand after an `lda`/`sta` of a trackable place.
  - **`operand_of(v, w)`** returns the correct LOperand for word w of a MIR value: constants
    as `imm`, undefs as `imm(0)`, global addresses as `#.loword(sym)` / `#$bank` (long for
    ROM and second-bank), slot addresses with the frame symbol, params and instrs as
    `place_of`. Transparent casts (zero-width) peek through.
  - **`fixed(address, k)`** gives the direct memory operand for a fixed address (global,
    slot, or constant-cast pointer), picking `Width::Long` for ROM and second-bank reach.
  - **`copy`, `flags_of`, `load_always`, `mask_result`, `mask`, `result`, `place`,
    `next_label`, `forget_place`, `flush_held`** all ported with the same semantics.
  - **Implements `SelectionCtx`** (the trait `ArithSelection` consumes in slice-3d). The
    existing arith_selection tests now run through the real `Selection` by proxy — the new
    `selectionctx_arith_add_const` test exercises the full chain end-to-end.
  - 18 unit tests cover: operand materialisation, global addr with/without ROM, the
    `lda`-dedup, `sep` cancelling held `rep`+`and`, `sep` after lone held `and`, `track`
    seeding `a_holds` after `sta`, `forget_place` neighbour-byte drop, forget-through-pointer
    drop of non-immediates, `same` requiring matching owner, `writes_any_place`,
    `next_label`, `place` wiping all state, `mask_result` on i1, forward leaving A holding
    dest, SelectionCtx end-to-end ADD, `fixed` ROM-long vs data-bank-none.
- **`backend::selection_plan`** (~930 LOC Rust incl. tests, port of
  `dampf.backend.SelectionPlan` 592 LOC Java) — the four analyses that decide how Selection
  keeps each value.
  - **`find_forwards`** — a 1-word result whose only use is the next-written instruction
    that starts by loading A becomes `forward`. The reader table (`reads_first`) covers Bin,
    Store, Ret, Cast, Call, Cmp, PtrAdd, plus the fused-Cmp special case at a terminator.
    `first_phi_copy_reads` handles the "φ coalesce" case where A hands the value on into
    the incoming place.
  - **`find_masks`** — two-pass dataflow. Forward: collect every i8 value whose user needs
    a clean high byte (`needs_clean`); propagate through φs until fixpoint. Back: anything
    not `naturally_clean` (AND of a clean, OR/XOR of clean pair, LSHR/UDIV/UREM, or small
    ADD/SUB/MUL/SHL whose ranges keep it below 256) joins `masked`.
  - **`find_y_indexes`** — for each loop, collects the index values of its loads/stores;
    if two or more distinct and one lives outside the loop, mark it for Y.
  - **`find_x_counters`** — walks `CountedLoops` outer-first, picks a φ whose uses fit X
    (indexes only, constant bounds or a place-bound), checks range wrap for i8 counters,
    cross-check against sibling loops that chain with same start. `uses_fit_x` + the three
    helpers (`is_after`, `used_after`, `leaves_round`) are a direct port.
  - 5 unit tests: forward-add-before-ret, forward-add-before-compatible-store, find-masks
    marks a shift count's source, empty-Y and empty-X on a no-loop function.

What slice-3g did **not** port (deferred to slice-3h+)

- **MirCodeGen driver growth** (~1400 LOC remaining) — the whole walk over MIR: `generate()`,
  `function()`, `write(MFunction, Selection)`, the per-op `switch` that calls
  `arith`/`branch`/`memory`/`calls`/`switches`, the φ copy expansion, `genLink`, `genAll`
  for the pass pipeline, `highX`, `resultInA`, callee bookkeeping. The current `MirCodeGen`
  stays scoped to the `tiny.c` floor; slice-3h's first job is wiring the full driver through
  the new `Selection`.
- **`BranchSelection`** (341 LOC) — `Selection::branch_difference` is a `panic!` stub
  because ArithSelection's `abds` path is the only caller and tests of `abds` skip the
  non-zero branch. The real implementation lands with slice-3h BranchSelection.
- **`CallSelection`** (44 LOC Java), **`MemorySelection` rest** (~230 of 249 LOC),
  **`SwitchSelection`** (299 LOC), **`IrqWindow`** (360 LOC), **`VariableBanks`** (80),
  **`TopLine`** (9) — selector dispatchers for calls, loads/stores non-const, switches,
  interrupt windows, second-bank variables, source-line attribution.
- **`RegisterChoice`** (1673 LOC) — register assignment; still the biggest pole on the
  critical path to wrap8.c.
- **`LCopy` LIR node** — `Selection::copy` falls back to `lda`/`sta` in 16-bit mode;
  Java's `AsmWriter.copy` emits an `LCopy` node that later passes collapse or expand.
  Lands with the LIR-node extension in slice-3h+.
- **Full `Timing`**, **`PlaceColouring::analyse`** — unchanged since slice-3c/3d.

Verification numbers

- `cargo test` in `rust-codegen/`: 181 passed, 0 failed (158 pre-existing + 23 new: 18
  Selection, 5 SelectionPlan; the 3d `arith_selection` tests still pass through the trait
  surface, and the new `selectionctx_arith_add_const` test exercises the full
  Selection + ArithSelection path).
- `./gradlew build`: passes (15m 27s).
- `./gradlew rustLirDiff`, `rustRomDiff`, `rustFrameLayoutDiff`, `rustTimingDiff`,
  `rustWeightsDiff`, `rustLirTextDiff`: green on their existing known-passing sets. No new
  entries this slice (wrap8.c still blocked on RegisterChoice + BranchSelection).

Measurements (Java LOC → Rust LOC incl. tests)

- `Selection.java` (609) → `backend/selection.rs` (~1060)
- `SelectionPlan.java` (592) → `backend/selection_plan.rs` (~930)
- `SnesTarget.java` subset (Reach enum + variable/rom_data/number + FRAME_BANK/STACK/MAX_FRAME) → `snes.rs` extensions (~30)

Total slice-3g: ~2.0 KLOC of Rust (production + tests). The expansion ratio against Java is
higher than past slices because Java's `IdentityHashMap<Value, …>` becomes `HashMap<ValueKey,
…>` in Rust (the ValueKey enum wraps `ParamId`/`InstrId`), Java's pattern matching with
`instanceof` is unrolled match arms, and owner cloning for frame operands adds explicit
`Owner { key, incoming, word }` construction at each place lookup.

Log

- Pulled the task; audited `Selection.java` and `SelectionPlan.java`; measured that wrap8.c
  byte-identity still needs RegisterChoice (1673 LOC) + BranchSelection (341) + the rest of
  MemorySelection + CallSelection, ~3 KLOC of Rust beyond Selection+SelectionPlan. Sent a
  three-option scope escalation. Coordinator picked A.
- Extended `snes.rs` with the `Reach` enum + `variable` / `rom_data` / `number_reach` +
  `FRAME_BANK` / `STACK` / `MAX_FRAME` constants Selection reads at every operand lookup.
- Ported `Selection`. The `Holds` substructure was faithful (vec-backed `contains`/`add`/
  `remove_if`), the `ins` dispatch was faithful to the Java method, `track` was a careful
  translation of the six switch statements. The trickiest part was `operand_of`: Java keys
  by object identity (`Value` is an interface), so the frame owner carries the raw Value;
  the Rust port stringifies the identity into an `Owner::key` (e.g. `"i7"` for InstrId 7)
  that matches the owner hierarchy a word-plus-byte access produces.
- Wired Selection as `SelectionCtx`. Added tests exercising add/subtract/and arithmetic
  through the real Selection to prove the trait wiring works.
- Ported `SelectionPlan.findForwards` — the "what u sees" walk through transparent casts
  mirrored Java closely; the fused-Cmp branch case took a careful re-read of Java's
  `if (n != 1)` branch to port. `reads_first` is a direct translation of Java's switch.
- Ported `SelectionPlan.findMasks`. The forward-propagation through φs onto `clean` was a
  worklist; the back-propagation through `naturally_clean` is memoised with a tri-state map
  (unset / in-progress=false / true) to break cycles.
- Ported `SelectionPlan.findYIndexes`. Uses `rust_mir::loops::find` (natural loops) and
  consults `sel.address` (which goes through `FrameLayout.address`).
- Ported `SelectionPlan.findXCounters`. The algorithm is the biggest of the four — walks
  `CountedLoops::find` outer-first, picks a counter φ via `uses_fit_x`, cross-checks chained
  loops, reruns `uses_fit_x_with_bounds` to gather `x_bounds`. The `after(loop, s)` block
  BFS translated line-for-line.
- `cargo test` passes (181 tests, 23 new, 158 pre-existing). `./gradlew build` green
  (15m 27s).

### 2026-12-10 — slice-3h

Coordinator dispatched this slice as "continue toward wrap8.c LIR byte-identical" with five
candidate scopes (A: MemorySelection finish + CallSelection + BranchSelection; B: MirCodeGen
visitor driver + BranchSelection; C: RegisterChoice standalone; D: KnownCarry + DeadStores
LIR passes; E: any other coherent combination). Pre-work audit:

- `MemorySelection` still a stub from slice-3c (two legacy const-store entry points, no
  load/store/copy/via path).
- `BranchSelection` and `CallSelection` not ported yet; `Selection::branch_difference` a
  `panic!` stub.

Option A fit best for this slice (all three selectors are direct consumers of the already-
ported `Selection` + `SelectionPlan`; no MirCodeGen driver walk needed, no RegisterChoice
coupling). Coordinator approved.

What slice-3h ships

- **`backend::memory_selection`** (~540 LOC Rust incl. tests, port of `MemorySelection.java`
  249 LOC) — the full load / store / copy / pointer surface.
  - `address(v)` / `is_fixed(a)` wrappers over Selection.
  - `fixed_at(a, k, mnemonic)` picks X or Y for the indexed form, with the full Java choice:
    X preferred when the index already lives in it (loop counter via `x_resident` /
    `x_steps`), Y when the mnemonic has an abs,Y form and the host prefers Y
    (`y_indexes`, Y already holds it, X is taken, or X holds a non-immediate).
  - `y_at(a, k)` emits `ldy` of the constant, `ldy` of the index (k=0), or `iny iny`.
  - `via(pointer, dp)` — the full path including the direct-page fast path for pointers
    whose place is ≤ 4 bytes into the DP, pointer-equality tracking through `ptr_p_val` /
    `ptr_q_val`, and the undef-pointer force-reload.
  - `load(iid)` — i8 (volatile-aware, 16-bit read + mask for non-volatile), i16, i32; direct
    and indirect; the i8 `mask_result` + `result` dance.
  - `store(iid)` — STZ fast path for direct constant-zero stores (modulo the `LONG` width
    exclusion), i8 (sep/sta/rep wrap), i16/i32 (word-by-word lda/sta).
  - `copy(iid)` — MVN threshold at 8 bytes between two statically-banked addresses; else
    the `[dp],y` loop with `loop_bound` emitted; odd-size head byte handled under SEP/REP.
  - `static_bank(v)` follows PtrAdd back to its base; globals resolve through `bank_of`
    (`second_bank` set).
  - Legacy `store_i8_const_to_global` + `store_i16_const_to_global` kept for the stripped
    `MirCodeGen` driver until the full visitor lands.
  - 16 unit tests cover: `is_fixed`, `fixed_at` indexed/non-indexed, `y_at` constant /
    `iny iny` form, `store_stz_zero_i16`, i8/i32 store, i8 load, volatile load SEP/REP,
    `via` DP-vs-dampf_ptr paths, small/large `copy`, `loop_bound` recording,
    `static_bank` through PtrAdd, second-bank variables.
  - **New seams on Selection**: `pointer(address, dp)` — the pointer-copy primitive the
    Java class holds; `AsmWriter.loop_bound(label, rounds)` + `loop_bounds` map (so Widths
    can read what the small loops bound, Java's `AsmWriter.loopBounds()`).
- **`backend::branch_selection`** (~680 LOC Rust incl. tests, port of `BranchSelection.java`
  341 LOC) — the full compare + branch surface.
  - `has_signed_compare(f)` — static scan for 16-bit signed compares (used by
    `MirCodeGen` to choose the biased or subtraction form).
  - `jump_to(target)` — long-form `jmp` (`BranchRelax` shortens).
  - `cmp(iid)` — produces the truth value (0 or 1) of a compare into its place. Dispatches
    EQ/NE via the differ/done pattern and the ordered cases via `carry_flags` / `signed_value`.
  - `by_subtraction(iid)` / `no_overflow(iid)` — the 16-bit signed decision functions.
  - `difference(x, y)` — SBC or the ADC-with-EOR trick when A already holds y.
  - `signed_flags(iid)` — flags of x - y for the by-subtraction path, with the V-overflow
    sign fix-up where ranges don't rule out an overflow.
  - `signed_value(iid)` — truth value of a by-subtraction compare (bit 15 → bit 0 via ASL /
    LDA #0 / ROL).
  - `eq_flags(iid, differ)` — word-by-word compare for eq/ne, with the `flags_of` fast path
    when the y-word is 0 constant.
  - `carry_flags(iid)` / `ordered_flags(iid)` — the biased-compare path, including the
    constant-y bias fold and the R0 spill for variable y.
  - `compare_and_branch(iid, if_true, if_false, next)` — the branch form without the truth
    value. Handles the three short-circuits (`x_resident`/`x_steps` → CPX; SLT/SGE vs 0
    i16 → `flags_of`/BMI/BPL; EQ/NE → `eq_flags` + taken branch; otherwise
    `ordered_flags`).
  - `jump_on(taken, differ, differ_means_true, if_true, if_false, next)` — the goto with a
    branch that may skip only a JMP (blocks may be far); shortens via `BranchRelax` when
    `differ` is None.
  - `inverse(branch)` — the standard branch inversion.
  - **Selection wiring**: `Selection::branch_difference` now delegates to
    `branch_selection::difference`, closing the slice-3g `panic!` stub. ArithSelection's
    `abds` path can be exercised end-to-end.
  - 16 unit tests cover: signed-pred classification, inverse, has_signed_compare on i16
    vs i8, jump_to emits jmp, cmp Eq word-pattern, cmp Ult emits rol+eor, cmp Uge emits
    rol only, eq_flags with const-zero uses flags_of, carry_flags Ult i16, carry_flags
    i32 emits lda/cmp/lda/sbc, carry_flags Slt i8 biases, compare_and_branch Slt vs 0
    uses BMI, compare_and_branch Eq fall-through, signed_value ASL/LDA/ROL tail,
    branch_difference delegation.
- **`backend::call_selection`** (~230 LOC Rust incl. tests, port of `CallSelection.java`
  44 LOC) — the single `call` dispatcher.
  - `call(sel, module, iid, callee_bases)` — iterates every argument word, skips the
    arguments-in-place fast path (arg is an already-stored instruction whose place is the
    callee's param place), emits `lda` + `sta` for the rest, then `jsl <callee>`. Masks
    with `and #$00FF` after a JSL to an assembly i8 callee (DAMPF_ASM). Stores the result
    (sta word 0; stx word 1 for i32/ptr).
  - `CalleeFrames` helper carries the per-callee base offset (what Java reads from
    `MirCodeGen.base`); the visitor driver will populate it from the call graph.
  - 5 unit tests: void no-arg, i16 arg, i32 arg (two words), asm i8 result masks, i32
    result stores both words.

What slice-3h did **not** port (deferred to slice-3i+)

- **MirCodeGen driver growth** (~1400 LOC remaining) — the whole walk over MIR, callee
  bookkeeping, the φ copy expansion, `genLink`/`genAll` for the pass pipeline. Scope
  check: this is the next-slice critical bottleneck.
- **`RegisterChoice`** (1673 LOC) — still the biggest single file on the critical path to
  wrap8.c.
- **`KnownCarry`** (102 LOC), **`DeadStores`** (304 LOC), **`PlaceCheck`** (335 LOC) —
  remaining LIR peephole passes; each lands when the selector it supports needs it to
  byte-identify.
- **`SwitchSelection`** (299 LOC), **`IrqWindow`** (360 LOC), **`VariableBanks`** (80),
  **`TopLine`** (9) — selector dispatchers for switches, interrupt windows, second-bank
  variables, source-line attribution.
- **`LCopy` LIR node** — `Selection::copy` still falls back to `lda`/`sta`; Java's
  `AsmWriter.copy` emits an `LCopy` node. Lands with the LIR-node extension.
- **AsmWriter extensions** beyond `loop_bound` — `mark` (LMark), `copy` (LCopy), `insOp`
  with typed operand pass-through, `append`, `position`, `unknownInstructions`.

Verification numbers

- `cargo test` in `rust-codegen/`: 218 passed, 0 failed (181 pre-existing + 37 new: 16
  memory_selection, 16 branch_selection, 5 call_selection; the slice-3d arith tests still
  pass through `SelectionCtx`).
- `./gradlew build`: passes.
- `./gradlew rustLirDiff`, `rustRomDiff`, `rustFrameLayoutDiff`, `rustTimingDiff`,
  `rustWeightsDiff`, `rustLirTextDiff`: green on their existing known-passing sets. No new
  entries this slice — wrap8.c still blocked on the MirCodeGen driver + RegisterChoice.

Measurements (Java LOC → Rust LOC incl. tests)

- `MemorySelection.java` (249) → `backend/memory_selection.rs` (~540; the 36-LOC stub it
  replaces is kept for the floor-shape legacy entry points)
- `BranchSelection.java` (341) → `backend/branch_selection.rs` (~680)
- `CallSelection.java` (44) → `backend/call_selection.rs` (~230; wider than Java because
  the port carries an explicit `CalleeFrames` map instead of walking a `MirCodeGen.base`
  back-reference)
- `AsmWriter.loopBound` → `AsmWriter::loop_bound` + `loop_bounds` HashMap (~10)
- `Selection::pointer` (new in Rust) → ~20 LOC

Total slice-3h: ~1.5 KLOC of Rust (production + tests). The ratio against Java is close to
3× because the Rust tests carry the setup Java keeps on `MirCodeGen` (CalleeFrames,
FrameLayout construction per test), and because the `Value::same` + `Pred` matching
unrolls where Java uses polymorphism. No new `rust-codegen` modules outside the three
files.

Log

- Pulled the task; read MemorySelection/BranchSelection/CallSelection Java. Asked the
  coordinator about scope A (Option A of the brief) — approved.
- Added `AsmWriter::loop_bound` + `loop_bounds` field so `MemorySelection.copy` can record
  the small-loop bound Widths will need later.
- Added `Selection::pointer` — Java's helper for copying a pointer into `dampf_ptr[+4]` so
  a `[dp],y` access reaches it. The Q-high-word operand stays a `LOperand::Raw` to keep
  the "z:dampf_ptr+4+2" text byte-for-byte identical to Java.
- Ported MemorySelection. The `via` direct-page fast path was the trickiest: Java owns the
  resulting `LOperand.Mem` with the pointer's MIR owner (param or instr); the Rust port
  builds the `Owner` with the `"p<n>"` / `"i<n>"` key string so the LIR equality matches
  Java's identity-keyed version. All 16 unit tests passed on first assembly.
- Fixed two store tests that expected a trailing `rep #$20` at the end of the emitted LIR:
  `Selection::ins` holds REP (and plain AND) until the next unrelated instruction flushes
  them, which matches Java. The tests now assert `held_rep` instead of reading it out of
  `out.items`.
- Ported BranchSelection. One test mismatch was my own expectation bug: when `if_true ==
  next` the `jump_on` path emits `taken` directly (no inverse), fallthrough on the true
  path and one `jmp` to `if_false` — not `inverse(taken)`. Fixed the test, not the code.
- Made `arith_selection::stored` pub so `CallSelection` can read it (Java's `sel.arith.stored`
  equivalent).
- Ported CallSelection with a new `CalleeFrames` helper: the visitor driver will fill it
  from the call graph; unit tests fill it directly.
- `./gradlew build` green. `cargo test` green (218 tests). No new exec tests on
  `rustLirDiff` — wrap8.c still blocks on MirCodeGen driver + RegisterChoice.

### 2026-12-11 — slice-3i

Scope A of the brief (approved by the coordinator): port the `MirCodeGen` visitor driver
standalone. Covers `function(f, writer)` + its instruction dispatcher + `phiCopies` +
`layoutOrder` + `rotateLoops` + `sourceLine`. Does NOT port the surrounding `generate()`
orchestration (place colouring, register choice, the LIR pass pipeline), and `SwitchSelection`
stays unported — the dispatcher panics with `unimplemented!` on `Op::Switch`. `wrap8.c` has
no switches.

What slice-3i adds

- **`rust-codegen/src/backend/visitor_driver.rs`** — ~1030 LOC of Rust (production + tests)
  for a Java reference of ~480 LOC (`MirCodeGen.function`, `instr`, `phiCopies`,
  `layoutOrder`, `rotateLoops`, `onlyTest`, `sourceLine`). The ratio is ~2.1×; the tests do
  the Selection seeding Java carries on `MirCodeGen` fields.
  - `layout_order(f)` / `layout_order_with(f, counts)` — the Java walker ported verbatim:
    successor ranking by latch/single-predecessor without a profile, by block count with
    one; cold blocks shuffled to the end; `rotate_loops` places a small-loop head right
    after its latch so the branch skips one jump per round.
  - `drive_function(sel, module, callee_bases, block_counts) -> Vec<BlockId>` — the main
    driver: resets per-function tracker state, writes the function header (`.proc` +
    segment comment + `; ----` line), seeds `fused`/`folded` from the frame layout, runs
    `find_masks` + `find_x_counters` + `find_y_indexes` + `find_forwards` (then prunes
    `forward` of X-step and X-bound entries), walks the blocks in `layout_order`, and
    closes with `.endproc`. Returns the block order for the caller to thread into later
    passes (timing, PlaceColouring).
  - `instr(sel, iid, next, module, callee_bases)` — the Java `instr` switch verbatim,
    exposed `pub(crate)` for a test that hand-marks an X-step without letting
    `find_x_counters` clear it. Delegates to:
    - `arith_selection::bin` / `::cast` for `Op::Bin` + `Op::Cast` (and the inline X-step
      inx/dex/txa path);
    - `ptr_add` (same file; matches Java's inline body in `instr()`);
    - `memory_selection::load` / `::store` / `::copy` for memory ops;
    - `branch_selection::cmp` for `Op::Cmp`; `jump_to` for `Op::Jump`;
      `compare_and_branch` or `load_always + jump_on` for `Op::Branch`;
    - `call_selection::call` for `Op::Call`;
    - `rtl` with an optional `lda` (and `tax` for i32/ptr) for `Op::Ret`;
    - `unimplemented!("SwitchSelection")` for `Op::Switch`.
  - `phi_copies(sel, b, terminator, load_x)` — the Java copy expander at a block's jump:
    `stz` where the incoming is zero and A does not already hold it; `Selection::copy` for
    a frame-place source A does not hold (so a later `LCopy` can shrink both sides where
    PlaceColouring maps them to the same address); `lda`/`sta` otherwise. Holds back the
    X-init for an X-resident φ until all other copies are done.
  - `source_line(sel, file, line)` — blank line + `"; file:line   text"` source header +
    `.dbg line` directive. Re-reads the C source on each call (simple; `MirCodeGen.sourceLines`
    cache can land later if profiling shows it matters).

Verification numbers

- `cargo test` in `rust-codegen/`: 242 passed (218 pre-existing + 24 new in
  `backend::visitor_driver::tests`).
- `./gradlew build`: green. Every existing diff harness stays green; `rustLirDiff` coverage
  at 1 (tiny.c only). No `wrap8.c` entry yet — the driver writes the right LIR shape, but
  wrap8.c still needs RegisterChoice + the LIR pass pipeline + `assignPlaces` to byte-match
  Java. That is slice-3j+.

What slice-3i did NOT port (deferred)

- **`generate()` orchestration** — `colourPlaces`, biased signed-compare retry, the LIR
  pass pipeline (RedundantLoads, Peephole, Widths, HighByteZero, KnownCarry, DeadStores,
  BranchRelax, LocalLabels), `parameterNotes`, `assignPlaces`, `checkPlaces`,
  `finishedWorst`, `worstWithCalls`, the `banked` segmenting, `prelude`, `globals`,
  `asmFrames`, `handlerExports`, `placeContexts`, `checkModule`. The driver here just
  writes a single function's selector output.
- **RegisterChoice** (1673 LOC). Its own slice.
- **SwitchSelection** (299 LOC) — the dispatcher panics on `Op::Switch`.
- **KnownCarry + DeadStores** LIR passes.
- **Source-line cache** — the Java `MirCodeGen.sourceLines` map is not ported; the Rust
  `line_text` re-reads the C source on every miss. Correct; slow only on huge functions.

Measurements (Java LOC → Rust LOC incl. tests)

- `MirCodeGen.function` (95) + `instr` (80) + `phiCopies` (35) + `layoutOrder` (70) +
  `rotateLoops` (20) + `onlyTest` (10) + `sourceLine` (10) → `visitor_driver.rs` (~1030
  incl. 24 unit tests).

Total slice-3i: ~1 KLOC of Rust. Tighter ratio than slice-3h because the ported logic is
mostly dispatch (every arm is one line calling an existing selector).

Log

- Pulled the task; studied the visitor driver, dispatcher, phiCopies, layoutOrder and
  rotateLoops in Java's `MirCodeGen`. Proposed Scope A (visitor driver standalone) to the
  coordinator; approved.
- Ran `./apmw install` to pick up the pinned `sker-pr` and `sker-adr` skills.
- Wrote `visitor_driver.rs` end to end: layout_order, rotate_loops, only_test,
  drive_function, instr, ptr_add, phi_copies, source_line, code_segment. Wired the module
  into `backend/mod.rs`.
- Two x_step tests failed on the first run because `drive_function` calls
  `find_x_counters` which clears `x_steps` — the test set it beforehand. Switched those
  tests to call the (now `pub(crate)`) `instr()` dispatcher directly: that path stays
  focused on the inx/dex/txa code it tests, instead of fighting SelectionPlan.
- Added a loop-head rotate test (`layout_order_rotates_small_loop_head_after_latch`) and a
  wrap8-like sequence test (`drive_function_wrap8_like_sequence_runs_end_to_end`) to
  exercise the arith → memory dispatch end to end.
- `./gradlew build` green. `cargo test` green (242 tests). `wrap8.c` still blocks on
  RegisterChoice + the LIR pass pipeline for byte-identity on `rustLirDiff`.

### 2026-12-11 — slice-3j

Scope A of the brief (approved by the coordinator): port `RegisterChoice` standalone with unit
tests. `generate()` orchestration, `KnownCarry`/`DeadStores`/`SwitchSelection`, and the wrap8.c
byte-identity attempt stay deferred for a later slice.

What slice-3j adds

- **`backend::register_choice`** (~1730 LOC Rust production for Java reference of ~1670 LOC) —
  the full `RegisterChoice` port:
  - `Reg` enum (X/Y) with the Java constants: `name`, `load`, `store`, `inc`, `dec`, `to_a`,
    `from_a`, `other`, `to_other`.
  - `ReturnShape { returns_x, returns_a }` — function-level info Java keeps on `returnsX`/`returnsA`
    statics; Rust passes it in explicitly (slice-3j is library code, no global state).
  - `run(lf, an, tracked, weights, loops, shape)` — Java's main overload; iterates both
    registers, builds `Plan`s greedily, applies them. Returns how many groups went.
  - `rounds` — one register's choosing loop; inside, Java's `Analysis` is re-derived every
    round, but the Rust port takes it as input (slice-3j's `analyse(LFunction, …)` is deferred).
    The position/named/free/flags/live-out tables ARE rebuilt from the current `LFunction`
    each round.
  - `plan` — the ~140-LOC heart: walks every block backward, matches each named item against
    the Java cases (fused step, load_form, LDX→LDA,X on the Y path, swappable ADC, LDA/STA
    replacement, STZ, INC/DEC), tracks region, benefit, reads; computes loop/part edges where
    `only` is set.
  - `drop_flag_transfers` — the standalone TXA/TYA sweep at the end of `run`.
  - `nz_after`, `nz_from_a`, `entry` — the NZ dataflow.
  - `replacement`, `keep_flags`, `one` — per-item replacement selection and the
    N/Z-preserving rewriter.
  - `step`, `step_form`, `load_form`, `is_step`, `fused`, `fused_replace` — the multi-item
    forms (`LDA p / CLC / ADC #n / STA p` → n×INX, `LDA p / CMP q` → `CPX q`, `LDA q / STA p`
    → `LDX q`).
  - `convertible`, `y_indexed` — the `LDX p / LDA tbl,X` → `LDA tbl,Y` path.
  - `loop_edges`, `part_edges`, `at_end` — the loop- and part-of-loop variants: loads on the
    ways in, stores on the ways out.
  - `place_of`, `live_owner`, `named_groups`, `read_units`, `free_loads`, `a_live_out`,
    `register_live_out`, `live_at_start`, `flags_at_start` — the analyses the plan consults.
  - `writes`/`reads` (X/Y), `writes_a`/`reads_a`, `reads_x`/`writes_x`/`writes_y` — the
    opcode tables, honouring `ReturnShape` for `RTL`/`RTS` and `JSL`/`JSR`.
  - `apply` — rewrites `lf` from the plan, de-duping consecutive `TAX/TAY/TXA/TYA`.
  - `follow` — rewrites `block_weights` and `block_loops` after an `apply` call, so the next
    round sees them indexed by the new block structure.
- **Extended `backend::place_colouring::Analysis`**: added `access: HashMap<ItemKey, Access>`,
  `live_in: HashMap<usize, BitSet>`, `place_at_op: HashMap<String, (usize, i32)>`. The map
  keys are documented at the field; the production `analyse` (deferred) will populate them
  from the typed operand it builds. The slice-3j port and its tests fill them manually.
- **Extended `BitSet`** with `clear(i)` and `intersects(&other)`, needed by the live-set
  manipulations in `plan` and the edge builders.

Why the operand lookup goes through operand text (`place_at_op: HashMap<String, (usize, i32)>`)
instead of `Owner`: `LInstr` stores operands as text and `LInstr::op()` re-parses on demand,
which does not restore the `Owner`. The Java path keeps `Owner` on `LOperand.Mem` /
`LOperand.Imm`; the Rust path recovers the `(group, word)` pair by looking up the ca65 operand
text in a side map. Tests build the map explicitly; the eventual production `analyse` will
build it the same way alongside the typed operand it just constructed. This matches the
existing `place_colouring.rs` module comment that says the typed operand path is deferred.

What slice-3j did NOT port (deferred to later slices)

- `generate()` orchestration — `colourPlaces`, biased signed-compare retry, the LIR pass
  pipeline, `parameterNotes`, `assignPlaces`, `checkPlaces`, `banked` segmenting, `prelude`,
  `globals`, `asmFrames`, `handlerExports`, `placeContexts`, `checkModule`.
- `PlaceColouring.analyse(LFunction, tracked, Frame)` — the entry point that walks
  post-selection LIR and builds `Analysis.access`/`.live_in`/`.place_at_op` from scratch. The
  field shape is settled; only the entry point is open.
- `KnownCarry` (102 LOC), `DeadStores` (304 LOC), `SwitchSelection` (299 LOC) — the next LIR
  peephole passes and the switch dispatcher.
- Part-of-loop (`runParts`) — slice-3j ships the plumbing (`part_edges`, `parts`) but does not
  wire a second half with `partWeights` in `run`; that lands with `generate()` since it needs
  the `worst` callback.

Verification numbers

- `cargo test` in `rust-codegen/`: 281 passed (242 pre-existing + 39 new in
  `backend::register_choice::tests`).
- `./gradlew build` green. Every existing diff harness stays green; `rustLirDiff` coverage at 1
  (tiny.c only). No `wrap8.c` entry yet — it still needs the `generate()` orchestration to
  wire the visitor driver + RegisterChoice + LIR passes into one pipeline for byte-identity.

Measurements (Java LOC → Rust LOC incl. tests)

- `RegisterChoice.java` (1673) → `backend/register_choice.rs` (~1730 production incl. doc
  comments) + `backend/register_choice/tests.rs` (~650) — ~2.4 KLOC total. Ratio ~1.4× (prod)
  / ~1.8× with tests. Lower than recent slices because most of the port is dispatch tables and
  per-mnemonic match arms where Rust's pattern-matching is as compact as Java's switch.

Log

- Pulled the task; studied the whole of `RegisterChoice.java` end to end, noted the
  dependencies on `PlaceColouring.Analysis` (needs `access` and `liveIn`) and `RedundantLoads`
  (needs `flagsLiveOut`, `writes`/`reads`, `N`/`Z`). Asked the coordinator for scope A
  (RegisterChoice standalone); approved.
- Ran `./apmw install` to pick up the pinned `sker-pr` and `sker-adr` skills.
- Extended `Analysis` with `access`, `live_in`, `place_at_op`; added `BitSet::clear`/`intersects`.
- Wrote `register_choice.rs` section by section (`Reg` + flag constants → core data →
  analyses → helpers → `replacement`/`keep_flags` → `step_form`/`load_form`/`fused` →
  `convertible`/`y_indexed` → `loop_edges`/`part_edges`/`at_end` → `apply`/
  `drop_flag_transfers` → `plan`/`rounds`/`run`).
- First test run: 30 of 39 passed. The 9 failures all came from the owner-lookup difference:
  `LInstr::op()` returns a `Mem` with `owner: None` because the parser does not restore it.
  Replaced `owner_group` with `place_at_op: HashMap<String, (usize, i32)>` keyed by the ca65
  operand text; all paths that looked at `m.owner.word()` now look up `(group, word)` by
  text. Tests then dropped to 1 failure that was my own expectation bug: Java's `aHolds`
  treats any unrelated STA as breaking the "A still holds g" chain (an STA of something else
  is conservatively treated as end-of-chain, even though STA does not change A). Fixed the
  test.
- `./gradlew build` green. `cargo test` green (281 tests). `wrap8.c` still blocks on
  `generate()` orchestration.

### 2026-12-11 — slice-3k

Scope A of the brief (approved by the coordinator): port `generate()` orchestration + KnownCarry
+ DeadStores, attempt wrap8.c byte-identical. After the pipeline landed and wrap8.c still
mismatched, the coordinator approved Option A of the diagnosis: ship generate() + KnownCarry +
DeadStores + the six simple-shape tests that now go byte-identical, and defer RegisterChoice +
PlaceColouring.analyse + wrap8.c to slice-3l.

What slice-3k adds

- **`lir::passes::known_carry`** (~230 LOC Rust production + tests for Java reference of 102
  LOC) — the full `KnownCarry` port:
  - Forward dataflow over blocks with carry state tracked per edge; the per-block
    `BlockEdge { target, fall, mnemonic }` captures what Java's `b.target()`/`b.fallThrough()`
    + `b.last().mnemonic()` encode in the LBlock class. Edge carry follows Java `onEdge`
    exactly (BCC taken → 0, BCS taken → 1, else inherit).
  - `after(i, c)`: the per-instruction carry transition; the big "keep-the-carry" alternation
    enumerates every opcode Java lists, and REP/SEP check bit 0 of the immediate (the carry
    bit in the processor status register).
  - 9 unit tests cover: `after()` on CLC/SEC/arithmetic, REP/SEP #$20 vs #$21, redundant
    SEC-after-SEC and CLC-after-CLC removal, BCC taken/fall-through edges, three-way merge
    to UNKNOWN keeping the downstream CLC.
- **`lir::passes::dead_stores`** (~470 LOC Rust production + tests for Java reference of 304
  LOC) — `DeadStores::run` + `DeadStores::sink`:
  - `run(lf)`: per-block backward walk; a store to an own byte with no live reader is
    removed. `transfer(i, live)` applies defs (`andNot`) and uses (indirect pointer: 3 bytes;
    direct frame place: width bytes; indexed base: whole `own`).
  - `sink(lf)`: up to 8 rounds of `sink_once`, each hoisting at most one store per block into
    successors that read the place while others don't. Preconditions ported verbatim:
    single-predecessor targets, matching M/X widths at the anchor, through a jump-only block
    where its one successor matches. The source-removal + target-insert phase batches plans
    so inserts don't shift source indices (different blocks).
  - `between(st, items, k)`: the allow-list for what may sit between a sunk store and the
    block exit (compares, carry, branches that are not Raw operands, X ops where reg != "x",
    Y ops where reg != "y", STZ). Mirrors Java byte-for-byte.
  - Extended `backend::place_colouring::BitSet` with `set_range(from, to)`, `and_not(&other)`,
    `is_empty()` — Java's `BitSet.set(from, to)` / `andNot` / `isEmpty`.
  - 6 unit tests: SATA to own with no reader → dead; reader keeps it; non-own place stays;
    two dead stores in sequence; both dead when nothing reads; store with cross-block reader.
- **`backend::mir_codegen`** rewritten from the slice-3c floor to the `generate()`-shaped
  pipeline (~190 LOC Rust production):
  - `emit_module_functions(module, code)` is the entry `rustLirDiff` calls. For every
    MIR function: `Selection::analyse` (frame layout + ranges + seeded place/incoming maps);
    `visitor_driver::drive_function` (produces the post-selection LIR via the ported
    selectors); the LIR passes in Java's order
    — RedundantLoads, Peephole, ByteStretches, ByteLoops, Widths (with MIR-block-weights
    mapped to LIR-block-index weights), HighByteZero, KnownCarry, DeadStores.run,
    DeadStores.sink, BranchRelax; then `local_labels::renumber(lf, "@L")` and
    `line_costs::set(lf, code)` (Java's `Timing.lineCosts` on each source-line header).
  - `own_value_bytes(f, place, incoming)` builds the BitSet DeadStores needs — param bytes +
    instruction bytes + φ incoming bytes, keyed by frame offset.
  - `make_zero_extended(f)` is the HighByteZero `zero_extended` predicate: byte params
    always clean (zero-extended in two bytes); byte instructions clean only where the
    selector's `clean` set would say so (slice-3k keeps that set empty — matches Java when
    `cleanBytes.isEmpty()`).

What slice-3k ships as rustLirDiff gates

- `lir-known-passing.txt` grows from 1 entry (`tiny`) to 7: `c23_anon_struct`,
  `c23_digit_separators`, `c23_enum_underlying`, `c23_generic`, `c23_static_assert`,
  `sizeof_types` (and `tiny`). These are tests whose `test_main` body boils down to single-
  store-plus-return shapes — the generate() pipeline makes them byte-identical with no
  RegisterChoice / PlaceColouring compression needed. No regressions: the previously-passing
  `tiny` stays green.

Why wrap8.c (and 75+ other tests) did **not** go byte-identical in this slice

The pipeline produces correct, selector-shape LIR, but two Java passes were not invoked:

1. **RegisterChoice.run** — Java rewrites `LDA p / STA q` → `LDX q`, `LDA p / CLC / ADC #n /
   STA p` → `n × INX`, and keeps a value in X across its single use. The Rust port exists
   (slice-3j, `backend::register_choice`) and consumes `PlaceColouring::Analysis.access /
   live_in / place_at_op`. Without an Analysis it sees no groups and is a no-op, so TAX/TXA
   patterns are absent from the Rust output.
2. **PlaceColouring.colour** — Java colours the frame places on the post-selection LIR,
   which lets the next value reuse a dead predecessor's slot. Without it, every value keeps
   its FrameLayout offset. Example from wrap8.c line 21: Java writes `%4` at
   `dampf_frame+0` (reusing `%2`'s slot since `%2` is dead after the ADC); Rust writes
   `dampf_frame+4` (the next FrameLayout slot).

Both root causes point at **PlaceColouring.analyse** (546 Java LOC) as the next port: its
output feeds RegisterChoice (the field shape is settled; slice-3j wrote the consumer with
the production entrypoint deferred), and running it as `PlaceColouring.colour(lf, ...)` on
each function's LFunction produces the place-reuse map Java's `assignPlaces` substitutes
through.

The diagnostic shape of the diff matches across every mismatch: TAX/TXA pairs (RegisterChoice)
+ shifting frame offsets (PlaceColouring compression). No other gap identified.

What slice-3k did NOT port (deferred to slice-3l+)

- **`PlaceColouring.analyse(LFunction, tracked, Frame)`** (546 Java LOC) — the entry point
  that walks post-selection LIR and builds `Analysis.access`/`.live_in`/`.place_at_op` +
  group graph.
- **`MirCodeGen.colourPlaces`** (~100 Java LOC) — wires `RegisterChoice.run` +
  `PlaceColouring.colour` into the generate() pipeline. Touches `placeAt`, biased signed
  compare retry, callee-base accounting.
- **`assignPlaces`** (~60 Java LOC) — operand substitution from `placeAt`; a no-op for
  single-function modules at base 0 but needed once colouring moves offsets.
- **`parameterNotes`** (~10 Java LOC) — note lines for each parameter; wrap8 has no params.
- **`SwitchSelection`** (299 Java LOC), **`IrqWindow`** (360), **`VariableBanks`** (80),
  **`TopLine`** (9), **`PlaceCheck`** (335).
- **Module-level emission** — `banked` chunking, `prelude`, `globals`, `asmFrames`,
  `handlerExports`, `placeContexts`, `LVerifier.check`. Not on the critical path for
  `rustLirDiff` (LirDump reads `written.get(f).code()` and prints via `LPrinter.print`),
  which is why wrap8 can go green without them.

Verification numbers

- `cargo test` in `rust-codegen/`: 296 passed (281 pre-existing + 15 new: 9 KnownCarry +
  6 DeadStores). No regressions.
- `./gradlew build` green. `./gradlew rustLirDiff` (raw MIR): 1/1 known-passing stays green;
  7 total byte-identical (6 newly passing listed above added to the gate). 84 tests still
  mismatch, diagnosis in this entry.

Measurements (Java LOC → Rust LOC incl. tests)

- `KnownCarry.java` (102) → `lir/passes/known_carry.rs` (~230 incl. 9 unit tests). Ratio
  ~2.3×. The alternation of "keep-the-carry" mnemonics is the same in both; the forward
  dataflow worklist is near-identical.
- `DeadStores.java` (304) → `lir/passes/dead_stores.rs` (~470 incl. 6 unit tests). Ratio
  ~1.5×. The `sink_once` plan/apply split is new in Rust (mutable aliasing); Java's
  `IdentityHashMap<LItem, List<LItem>> replace` + single `rebuild` pass folds inline.
- `MirCodeGen.generate()` orchestration (~160 Java LOC) → `backend::mir_codegen.rs` (~190
  Rust LOC). Narrower than Java because the Rust path skips `banked`/`prelude`/`globals`/
  `LVerifier` (not needed for `rustLirDiff`) and colourPlaces+assignPlaces are deferred.

Total slice-3k: ~900 LOC of Rust (production + tests). Below the 1.2 KLOC estimate; the
remaining budget flows to slice-3l's PlaceColouring.analyse + RegisterChoice wiring.

Log

- Pulled the task; studied `MirCodeGen.generate()`, `KnownCarry`, `DeadStores`; ran `./apmw
  install` to pick up the pinned `sker-pr` + `sker-adr` skills. Proposed Scope A to the
  coordinator (generate() + KnownCarry + DeadStores + wrap8 attempt); approved.
- Wrote `known_carry.rs`; first run had one failing test where I'd set up an unreachable
  predecessor (my own test bug). Fixed the test; all 9 pass.
- Wrote `dead_stores.rs`; one failing test where I expected 1 removal but Java's
  liveness-backed walk actually finds 2 dead stores. Fixed the expectation and added a
  cross-block live-at-exit test. All 6 pass.
- Extended `BitSet` with `set_range`, `and_not`, `is_empty` to match Java's BitSet API that
  DeadStores depends on.
- Rewrote `mir_codegen.rs`: one `emit_module_functions` that composes
  `Selection::analyse` → `drive_function` → the LIR pass pipeline → `local_labels::renumber`
  → `line_costs::set` per function.
- `./gradlew build` green. `cargo test` green (296 tests). Ran `rustLirDiff`: tiny still
  byte-identical, plus six newly byte-identical simple shapes.
- Diffed `wrap8.c` Java vs Rust output. Pattern across every mismatch: TAX/TXA pairs
  Java emits that Rust lacks (RegisterChoice) + place-reuse of frame offsets Java compresses
  (PlaceColouring). Both root causes fold into the same port: PlaceColouring.analyse (546
  Java LOC).
- Asked the coordinator for a scope call: (A) land what I have + diagnosis, defer wrap8 to
  slice-3l; (B) port PlaceColouring.analyse now (~800 more LOC). Coordinator approved (A).
- Added the 6 newly passing C23/sizeof shapes to `lir-known-passing.txt`. Journal entry
  above records the diagnosis so slice-3l can pick up PlaceColouring.analyse +
  RegisterChoice wiring without re-investigating.

## Slice-3l — PlaceColouring.analyse + RegisterChoice wiring + Owner-on-LInstr

Slice-3l ports `PlaceColouring.analyse(LFunction, tracked, Frame)` (546 Java LOC), wires it
and `RegisterChoice::run` into the `generate()` pipeline, and adds `Owner` preservation
through the LIR so the analyse path can tell distinct MIR values apart in text-identical
operands.

What slice-3l adds

- **`place_colouring::analyse(lf, tracked, lookup)`** — Rust port of Java's `PlaceColouring.
  analyse` (546 Java LOC → ~230 Rust LOC + helpers). Walks post-selection LIR to build:
  - `Analysis.groups` (one per distinct Place, in the order code names them),
  - `Analysis.group_of` (`Place → group index`),
  - `Analysis.by_unit` (per-byte group index for liveness),
  - `Analysis.access` (per-item `Access { reads, writes, copy_of }`),
  - `Analysis.live_in` (per-block backward-dataflow fixed point),
  - `Analysis.place_at_op` (operand text → `(group, word)` for `register_choice`),
  - `Analysis.place_info` (reverse interner: `PlaceKey.0 → (owner_key, incoming)`).
  Implements the three pass structure of Java's `analyse`: (1) walk to seed groups and
  `place_at_op`, (2) compute `first` offsets and the direct-page flag, (3) run `interfere`
  (per-item access tracking + A-contents dataflow for `copy_of` detection + backward
  liveness fixed point + conflict/`same_place_only` graph) and `coalesce`. Java's LMark /
  LCopy branches are skipped (both removed in the Rust pipeline before analyse runs).
- **`place_colouring::OwnerLookup`** (~80 Rust LOC) — bridge from the MIR frame layout to
  analyse: `by_offset[off] → (owner_key, incoming, word)`, `bytes[(key, incoming)]`,
  `fixed[(key, incoming)]`, `external` set. Built from `Function` + `sel.place` +
  `sel.incoming` by `OwnerLookup::from_mir`. Not used for operand → owner resolution
  anymore (that goes through `LInstr.owner` now) but still carries per-place `bytes` /
  `fixed` / `external` into analyse — one lookup per place created, not per operand.
- **`place_colouring::assign_places(lf, &an, abs_frame)`** (~30 Rust LOC) — Rust port of
  Java's `MirCodeGen.assignPlaces` for the LInstr path (LCopy is absent in Rust). For every
  instruction whose operand text is in `place_at_op`, rewrites the operand to use
  `group.at + owner.word`. Preserves shape (`z:` / `a:` prefix, index, indirect brackets).
- **`LInstr.owner: Option<Owner>`** — new field that carries the selector-attached
  frame-place owner through the LIR. The Rust LIR stores operands as text, which loses the
  per-operand `Mem::owner` / `Imm::owner` Java keeps on `LOperand`. Without this field, an
  operand like `z:dampf_frame+2` is ambiguous when FrameLayout coalesced multiple MIR values
  to the same offset — but the selector knows which value each `sta`/`lda` is for. Added
  `AsmWriter::ins_with_owner` + `Selection::emit_direct_relax` now extracts the owner from
  the `LOperand` and threads it to the stored `LInstr`. PartialEq on `LInstr` is now a manual
  impl that excludes `owner` (keeps "two instructions with identical text name the same
  memory cell" invariant intact for LIR passes that rebuild).
- **`register_choice::all_tracked`** updated to use `Analysis.place_info` for each member,
  so the production `tracked` predicate (`own_key_set.contains(&o.key)`) actually filters
  correctly. Falls back to a dummy Owner for hand-built test analyses whose `place_info` is
  empty.
- **`register_choice::place_at`** now prefers `LInstr.owner` to the text-indexed
  `place_at_op` fallback. Two values with text-identical operands (from FrameLayout
  coalescing) resolve to distinct groups by owner, not collide to the last writer.
- **`backend::mir_codegen::emit_module_functions`** insertion before the LIR passes:
  builds `OwnerLookup`, runs `analyse → register_choice::run → analyse (again) → colour →
  assign_places`. Weights come from `weights::estimated(f, …)` mapped to LIR-block indices.
  Return shape: `returns_a = result != Void`, `returns_x = result in {I32, Ptr}`.

### What landed byte-identical

- **wrap8.c lines 21–22** are now byte-identical to Java (the `u8sum = u8a + u8b` and
  `u8diff = u8b - u8a` patterns). The `TAX / STA frame+0 / TXA / ADC frame+0 / STA frame+0`
  idiom Java emits via `RegisterChoice.run` is now produced by Rust too — the group for %0
  (u8a load) stays in X across the %2 (u8b) store, saving the frame roundtrip. Debug
  confirmed: `register_choice::run` returns 3 for wrap8 (one per i8 load whose single use is
  the subsequent arithmetic).
- No regressions on the 7 known-passing tests. `./gradlew rustLirDiff` still green on
  `tiny`, `c23_anon_struct`, `c23_digit_separators`, `c23_enum_underlying`, `c23_generic`,
  `c23_static_assert`, `sizeof_types`. `cargo test` in `rust-codegen/`: 296 tests pass.

### Why wrap8.c is NOT fully byte-identical

Lines 23–29 of wrap8 still diverge. The root cause is NOT the PlaceColouring + RegisterChoice
wiring of this slice — it is a pre-existing bug in the Rust `visitor_driver` + `arith_selection`
emission for `i32 add`/`sub` whose downstream user only reads the low word (`trunc i32 → i16`
or `trunc i32 → i8`). The current emission:

```
clc
adc #$0002        ; A = low_word + 2  (word 0 of the result)
lda #$0000
adc #$0000        ; A = 0 + carry      (word 1, "high word" — but A is now clobbered)
                  ; (no sta of word 0 — selector thinks the result is "forwarded" in A)
sta _u16wrap      ; stores A, which NOW holds the HIGH word — wrong!
```

Java's emission stores the low word before the high-word adc and reloads it before the final
store:

```
clc
adc #$0002
sta frame+0        ; save low word
lda #$0000
adc #$0000         ; high word (dead — trunc)
lda frame+0        ; recover low word
sta _u16wrap
```

Rust's `Selection::result` (via `arith_selection`) sets the i32-add result as `forward`
(A holds dest) after the low-word `adc`, which would be correct for a 2-byte (i16) result
but not for i32 where the high-word `adc` clobbers A. PlaceColouring then makes the diff
visually worse because it moves offsets so the stale data at the "forwarded" operand text
is from a different owner — but even without PlaceColouring this is a correctness bug in
Rust's output, independent of slice-3l.

The fix is in `arith_selection.rs` (around line 215–220, the `BinOp::Add/Sub` arm): the
`forward` marking for multi-word results needs an explicit `sta` of word 0 before the
high-word `adc` runs. Scoped to a future slice (slice-3m) alongside any other similar
clobber-through-A patterns the visitor driver has.

### What slice-3l did NOT port

- **The high-word-clobbers-A fix in `arith_selection`.** Blocks wrap8 and ~75 other tests
  from byte-identity. Isolated scope for slice-3m: inspect `BinOp::Add`/`BinOp::Sub` + any
  other multi-word emitter in `visitor_driver` that marks a result `forward` without
  stashing low-word to the frame first. Likely 100–200 LOC Rust change.
- **`SwitchSelection`, `IrqWindow`, `VariableBanks`, `TopLine`, full `PlaceCheck`.**
- **The signed-compare biased retry** in `MirCodeGen.chooseRegisters` (whichever of the
  branched forms has the smaller worst case).
- **`RegisterChoice.runParts`** (loop-part registers) — current call passes an empty
  `loops` vector; wrap8 has no loops so this is a no-op for the target test.
- **`parameterNotes`** — wrap8 has no params.

### Verification numbers

- `cargo test` in `rust-codegen/`: 296 pass (no new unit tests this slice — the analyse path
  is covered through `rustLirDiff` + the register_choice production use, and adding
  isolated unit tests would duplicate the existing group/colour/coalesce coverage).
- `./gradlew build`: green.
- `./gradlew rustLirDiff` (raw MIR): 7 of 93 byte-identical (same count as slice-3k), 7 of 7
  known-passing stay green.

### Measurements (Java LOC → Rust LOC)

- `PlaceColouring.analyse` (part of 546 Java LOC that does the walk + interference) →
  `backend::place_colouring::analyse` + `OwnerLookup::from_mir` + `interfere` + helpers
  (~230 Rust LOC). Ratio ~0.4× — Rust skips the LMark/LCopy branches Java has (not modelled)
  and reuses the existing `coalesce` from slice-3j.
- `MirCodeGen.colourPlaces` (~100 Java LOC, the Frame builder + colour call + base
  accounting) → inline in `mir_codegen::emit_module_functions` for the single-function case
  (~40 Rust LOC).
- `MirCodeGen.assignPlaces` (~60 Java LOC, LCopy expansion + operand rewrite) →
  `place_colouring::assign_places` (~30 Rust LOC — LCopy branch absent).
- `LInstr.owner` field + plumbing through AsmWriter/Selection: ~30 Rust LOC across three
  files + updates to every explicit `LInstr {}` literal (five sites).

Total slice-3l: ~500 LOC of Rust (production + plumbing). Below the 700–900 LOC estimate.

### Log

- Pulled the task; studied `PlaceColouring.java`, Java's `colourPlaces`, `assignPlaces`, the
  Rust `register_choice` consumer, the Rust `Selection::place_of`/`incoming_of` emitters.
  Proposed Scope A; approved.
- Wrote `analyse` + `OwnerLookup` + `assign_places`. Wired into `mir_codegen` before the
  LIR passes. First run: 2 regressions on known-passing tests (`c23_digit_separators`,
  `c23_enum_underlying`): the `by_offset` lookup was 1-to-many because Rust's FrameLayout
  had already coalesced multiple distinct values to the same offset; the "last writer wins"
  entry made analyse misroute operands to the wrong owner.
- Fix: add `owner: Option<Owner>` to `LInstr`, thread through `AsmWriter::ins_with_owner`
  from `Selection::emit_direct_relax`. `analyse` now reads `instr.owner` directly, bypassing
  the ambiguous text-based `by_offset` lookup. `register_choice::place_at` upgraded to
  prefer `instr.owner`. Regressions gone.
- Ran `register_choice::run` on wrap8 → found 0 candidates. Traced to `all_tracked` using a
  dummy empty-key `Owner` that the production `tracked` predicate rejected. Fixed
  `all_tracked` to use `Analysis.place_info` for the real `(key, incoming)`. 3 candidates
  taken. wrap8 lines 21–22 now byte-identical.
- Lines 23+ still diverge. Traced to Rust emission for `i32 add` whose trunc downstream only
  reads word 0: selector `forward`-marks the result (A holds dest), skips sta of word 0,
  then the high-word `adc` clobbers A. Not a slice-3l regression — a pre-existing selector
  bug. Documented above; left for slice-3m.
- Asked the coordinator to land slice-3l as-is per Option A; approved.

## Slice-3m — i32 forward fix + owner-indexed assign_places → wrap8 LIR green

Slice-3m fixes two bugs that together blocked wrap8.c (and five more shapes) from
byte-identity, both pre-existing before slice-3l.

### Bug 1 — `SelectionPlan::produces_in_a` was too permissive

Java's `producesInA(Instr i)` has three guards: `i.type() != VOID`, `Selection.words(type)
== 1`, and `!FrameLayout.transparent(i)`. The Rust port took only `op: &Op` and could
check none of them. An i32 `Bin` / `Load` / `Cast` whose downstream user is a transparent
trunc-to-i16 (or a terminator / store) wrongly reached `sel.forward.insert`. The i32
selector then skipped the low-word `sta`, and the high-word `adc` clobbered A before the
consumer read it.

Fix: `produces_in_a` now takes `(f: &Function, i: InstrId)` and applies all three Java
guards. One-liner change at the call site in `find_forwards`.

### Bug 2 — `PlaceColouring::assign_places` text-indexed lookup

Slice-3l upgraded `register_choice::place_at` to prefer `LInstr.owner` over the
text-indexed `place_at_op` fallback. `assign_places` was left behind. Because
`place_at_op` is a `HashMap<String, (gi, word)>`, it only records the **last** insertion
for any given operand text: when FrameLayout coalesces several MIR values onto the same
pre-colouring frame offset, every earlier value's `(group, word)` is overwritten by the
next. `assign_places` then rewrites every operand with the same text using the last
writer's `(group, word)` — collapsing lo and hi of an i32 result to the same final offset
when the analysis chose `word = 0` for whichever owner came last.

Fix: `assign_places` now mirrors `register_choice::place_at` — resolve
`(group, word)` from `LInstr.owner` via `Analysis.place_info` first, fall back to the
text-indexed map only when the LInstr has no owner (e.g. externally-pointed operands). A
new private helper `owner_group(an, owner)` factors the lookup.

### What landed byte-identical

Six new tests (13 total):

- wrap8
- bitops
- c23_binary_literals
- c23_typeof
- compare
- regress_pointer_index_sum

### Verification

- `cargo test` in `rust-codegen/`: 296 pass (no new unit tests this slice — the fixes are
  covered end-to-end by rustLirDiff's wrap8 and companions).
- `./gradlew build`: green.
- `./gradlew rustLirDiff` (raw MIR): 13 of 93 byte-identical (was 7), 13 of 13 known-passing stay
  green. `7 → 13` = +6, exactly the six newly passing listed above.

### Size

- `selection_plan::produces_in_a`: Java-matching 3-guard rewrite, +5 LOC.
- `place_colouring::assign_places` + `owner_group`: owner-preferred lookup, +20 LOC.

Total slice-3m: ~25 LOC of Rust (both fixes). Below slice-3l's 100–200 LOC estimate — the
JOURNAL's working hypothesis (an arith_selection-only fix) was wrong; the real bugs were
smaller and in the orchestrating `SelectionPlan` / `PlaceColouring` layers.

### Log

- Pulled the task; ran `./apmw install`; studied slice-3l's diagnosis, Java's
  `SelectionPlan.producesInA`, Rust's `produces_in_a`.
- Spotted guard mismatch in `produces_in_a` (ty-blind). Fixed, rebuilt, rustLirDiff: +1
  test (`c23_typeof`), but wrap8 still diverged. Fix alone isn't enough.
- Dumped selection emits + pass-by-pass LIR. Confirmed Selection emits both stas for %24
  (owner `i28`, words 0 and 2). After `PlaceColouring::assign_places`, both operands
  landed at frame+0 — confirming a lossy text-keyed rewrite.
- Patched `assign_places` to prefer `LInstr.owner`. wrap8 + five more go byte-identical.
- Removed the debug prints, re-ran full `./gradlew build`: green. Preparing the PR.

## Slice-3n — MirCodeGen.layout(): callee graph + base() + argumentsInPlace + parameterNotes

Slice-3n ports what `dampf.backend.MirCodeGen.layout()` does after the per-function
`FrameLayout`: the call graph, the recursive `base()` placement of each function's frame
above its callees', the `argumentsInPlace` optimisation, and the `parameterNotes` emitted at
the start of each function. Together they unblock every panicking multi-function test in
`rustLirDiff` (49 `no base for callee` panics → 0) and close seven new entries byte-identical.

### What the slice adds

- **`backend::module_layout`** (~190 Rust LOC). One pass over `module.functions` to build:
  - `callees: HashMap<String, Vec<String>>` — each caller's unique callee list in insertion
    order (MIR calls to names absent from the module are ignored, matching Java's
    `module.function(c.callee) != null` guard).
  - `frame_sizes: HashMap<String, i32>` — `FrameLayout.size` per function (one `FrameLayout`
    build cached per name, used again by `arguments_in_place` below).
  - `bases: HashMap<String, i32>` — the recursive `base(f) = max_c base(c) + frameSize[c]`
    memoised; cycles panic (Java throws).
  - `arguments_in_place: HashMap<String, HashMap<InstrId, i32>>` — Java's
    `MirCodeGen.argumentsInPlace` filter. For every `call` instruction in a function, scans
    each argument and marks it to live at the callee's own parameter slot when (1) it is a
    non-φ instruction defined in the same block, (2) it is the sole occurrence at its
    operand index in the call, (3) `uses[v] == 1 + "uses between definition and call"`,
    (4) no other call sits between, (5) the word count matches the callee parameter's.
  - `ModuleLayout::into_callee_frames()` packs `(name → base)` for `call_selection`.

- **`emit_module_functions` rewires** (`backend::mir_codegen.rs`):
  - Builds `ModuleLayout` once; feeds its `into_callee_frames()` into `drive_function`.
  - Shifts each function's `place`/`incoming` by `base(f)` so operands print the absolute
    frame offset Java prints.
  - Applies `arguments_in_place` overrides: `place[Instr(v)] = callee_base + param_offset`.
  - Passes `base(f) + slots_end(f)` as colour's `start` (Java's `newBase + l.slotsEnd`);
    coloured groups go above this function's params and locals.
  - Excludes `argument_of` instructions from `own_value_bytes`, matching Java's
    `MirCodeGen.ownValueBytes`: a dead-store pass that saw them as `own` would wrongly
    delete the writes the call relies on.

- **`OwnerLookup::with_callee_params`** (~45 Rust LOC). Pre-registers every called
  function's parameter slots as external + fixed places keyed by `c_<callee>_p<pi>`. Without
  this, `PlaceColouring.analyse` sees the `Owner` the selector attaches to the call's
  `sta` and invents a fresh local place, moving the operand off the callee's frame.
  `call_selection::param_place_of` emits the matching `c_<callee>_p<pi>` owner.

- **`OwnerLookup::with_arguments_in_place`** (~15 Rust LOC). Pins instructions listed in
  the per-function `argument_of` map to their absolute address, external, so colouring
  leaves them at the callee's param slot.

- **`parameter_notes` directive** (`backend::mir_codegen.rs`, ~25 Rust LOC). Prepends one
  `; parameter <type> %<name> at <place>` per function parameter, matching Java's
  `MirCodeGen.parameterNotes`. Uses this function's (shifted) `place[Param]` as the address.

- **`call_selection` argumentsInPlace skip, Java-matching** (`backend::call_selection.rs`,
  ~10 Rust LOC changed). Compares the arg operand to the callee's param slot with a
  structural `Mem` equality (`arg_mem == param_place`), not `selection::same` — Java's
  `Mem.equals` ignores the per-operand `Owner`, and the two sides of an argumentsInPlace
  match carry different owners (the caller's `i<iid>` vs the callee's `c_<callee>_p<pi>`).

### What landed byte-identical

Seven new tests (20 total):

- arith32 (i32 call args land directly in callee param slots via argumentsInPlace)
- c23_bool
- c23_empty_parens
- c23_maybe_unused
- c23_nodiscard
- locals
- regress_local_array_index

### Why the other 71 still diverge

The brief's Cluster B (SwitchSelection, ~299 Java LOC) stays unported — 11 tests panic on
`not implemented: SwitchSelection` in the visitor driver. The brief's Cluster C
(PlaceColouring reordering + RegisterChoice X-residency for loop counters + BranchRelax edge
cases) covers the remaining 60 mismatches; the coordinator deferred both to follow-ups.

The dominant patterns in the mismatches (unchanged from slice-3m's diagnosis):
- Loop phi counters Java keeps in X (`ldx` / `cpx`) land in memory in Rust (`lda` / `cmp`)
  because `RegisterChoice::run_parts` for loop-part registers is still a no-op.
- Coloured groups pick different offsets than Java — same validity, different heuristic
  order.
- `bra`/`bne` short branches turn into `bcc @L / jmp` long forms (BranchRelax picks the
  long shape earlier than Java).
- Signed i8 constants widen to `#$FFFF` (sign-extended) where Java emits `#$00FF`
  (zero-extended); off-by-one in the narrow-arg widening path.

### Verification

- `cargo test` in `rust-codegen/`: 302 pass (6 new module_layout unit tests). No regressions.
- `./gradlew build`: green.
- `./gradlew rustLirDiff` (raw MIR): 20 of 93 byte-identical (was 13), 20 of 20 known-passing stay
  green. `13 → 20` = +7, exactly the seven newly passing listed above.

### Size

Rust LOC (production + tests + doc comments):

- `module_layout.rs` (new): 275 LOC, of which ~80 is the `compute_arguments_in_place` body
  and ~100 is unit tests.
- `place_colouring::with_callee_params` + `with_arguments_in_place`: 60 LOC.
- `mir_codegen::emit_module_functions` + `prepend_parameter_notes` +
  `own_value_bytes` arg: 50 LOC.
- `call_selection::param_place_of` owner key change + call-site skip rewrite: 15 LOC.

Total slice-3n: ~400 Rust LOC (production + tests), within the 100–150 target × safety
margin the brief asked for. argumentsInPlace was not in the brief's Cluster A list but
belongs to `MirCodeGen.layout()`'s last step; adding it closed `arith32` and reduced diff
size for most multi-function mismatches without changing correctness guarantees.

### Log

- Pulled the task; studied last-slice diagnosis, ran `./apmw install`, ran `rustLirDiff` to
  count: 13 passing, 60 panics (49 call_selection + 11 SwitchSelection), 16 mismatches.
- Triaged + asked the coordinator for scope approval. Cluster A approved.
- Ported `ModuleLayout::build` with callees + frame_sizes + bases. Wired into
  `emit_module_functions`. First rebuild: `calls.c` panicked no more but `c23_bool` had a
  missing `sta z:dampf_frame+0` on the call site. Pre-pass LIR dump confirmed the `sta` was
  there but `PlaceColouring::colour` re-homed it to +6 — the callee's `p0` had no
  `fixed`/`external` entry in `OwnerLookup`.
- Added `OwnerLookup::with_callee_params` keyed by `c_<callee>_p<pi>`; renamed the
  `param_place_of` owner key to match. c23_bool and friends now pass, minus the parameter
  notes.
- Ported `parameter_notes`: prepended one `; parameter <type> %<name> at <place>` per
  parameter. +4 tests passing on top of the previous +2: `c23_bool`, `c23_empty_parens`,
  `c23_maybe_unused`, `c23_nodiscard`, `locals`, `regress_local_array_index`.
- `arith32` was almost byte-identical but still had a copy pair per i32 arg at every call;
  that is `argumentsInPlace`. Ported it on top of `ModuleLayout`, cross-referencing Java's
  `MirCodeGen.argumentsInPlace`. +1 test (arith32) once the `call_selection` skip stopped
  requiring `Owner` equality (Java's `.equals` ignores it).
- `cargo test` all green (302, +6 new unit tests). `./gradlew build` green.

## Slice-3o — SwitchSelection + `relaxable` threading

Slice-3o ports `dampf.backend.SwitchSelection` (~299 Java LOC) and wires it into the visitor
driver so the 11 Cluster-B tests that previously panicked on `unimplemented!(SwitchSelection)`
now produce LIR. It also fixes a pre-existing latent bug: `Selection::ins_relax` and
`AsmWriter::ins_with_owner` dropped the `relaxable` flag before it reached `LInstr`, so the
whole `BranchRelax` pass was a no-op whenever the pass had no shortening to do on
side-effect-free paths — which happened to be every pre-slice-3o known-passing test.

### What the slice adds

- **`backend::switch_selection`** (~400 Rust LOC + 90 LOC unit tests). Port of
  `SwitchSelection`:
  - `Table` + `Written` records.
  - `plan_cases(cases, u, s)`: 4-candidate table planner (cases' own interval unsigned/signed,
    each widened to the value's range where a check drops), SPREAD/MAX_ENTRIES guard, and the
    `best.average(n) < chainCycles(n, zeroFirst)` decision. Matches Java byte-for-byte.
  - `plan(sel, iid, b)`: wraps `plan_cases` with Java's `plan(Instr.Switch, Block)` guards
    (one-word, not I1, X free, m8 off, at most one X-init successor).
  - `table_for(lo, hi, r, ur, zeroFirst)`: subtract vs offset decision. `BASE_LIMIT =
    ROM_START / 4 = 0x2000`, same as Java.
  - `x_inits(sel, b, terminator)`: successor → start-value map for X-resident φs, in
    insertion order (Java uses `LinkedHashMap`).
  - `chain(sel, iid, next)`: `lda / cmp #k / bne @next / jmp target` per case, matching Java
    including the `relaxable: words == 1` flag on the `bne`.
  - `table(sel, iid, b, t, x_init)`: emits the dispatch (`flags_of` + `bne other / jmp` for
    `zeroFirst`, else `lda`; `sec/sbc` or `cmp` ends; `asl a / tax / jmp (.loword(...),x)`),
    the X-init stubs behind the jump, and the `otherwise`-filled entries list (last-case-wins
    walked backwards so first of equal cases wins at the start).
  - `to_default(branch, label)`: Java's inverse-branch-then-jmp long form `BranchRelax`
    shortens.

- **`visitor_driver::drive_function`** (+40 LOC). On `Op::Switch`:
  - Call `switch_selection::plan`; `None` → fall through to `instr()` which dispatches to
    `switch_selection::chain`.
  - `Some(t)` → compute `x_inits`, `phi_copies(sel, b, iid, false)` (the stubs load X behind
    the jump, so `load_x = false`), call `switch_selection::table`, push `Written` to a
    `tables` list.
  - After `flush_held()`, before `close_proc()`: write each `Written` as a `sourceLine` +
    `label` + `.word .loword(e0), .loword(e1), ...` lines of 4 entries each, matching Java.

- **`relaxable` threading** (3-line fix across `AsmWriter::ins_with_owner` and
  `Selection::emit_direct_relax`). `AsmWriter::ins_with_owner` now takes a `relaxable: bool`
  that flows through to the `LInstr`; `Selection::emit_direct_relax` passes its `relax`
  argument (previously ignored with `_relax`) through. This fixes `BranchRelax`'s
  shortening path for every `jmp` emitted via `sel.ins_relax`, which is why the switch
  chain's `jmp target` turns into `bra target` where it reaches, matching Java.

### What landed byte-identical

One new test (21 total): **`enums`**. Its switch has no X-counter around it, no shared-zero
X residency, and no MIR-level optimisations the Rust frontend differs on.

The other 10 switch-using tests produce LIR but still diverge for Cluster-C reasons:

- **X-residency of shared constants**: Java's `RegisterChoice` puts the i32 high-word `#$0000`
  in X across a switch chain, so every per-case high-word compare reads `txa`. Rust's
  `RegisterChoice` doesn't pick up this pattern, so every case reads `lda #$0000`. Cases:
  `switch_table`, `control`, `c23_unreachable`.
- **Loop counter X-residency**: around a switch inside a `for`, Java keeps the loop variable
  in X (`ldx #$0 / cpx mem / inx`); Rust's X-counter pass doesn't yet match on loop counters
  that also feed a switch. Cases: `switch_narrow`, `constexpr_objects`, `register_part_of_loop`.
- **MIR divergence**: `c23_fallthrough` picks a different `otherwise` block
  (`b1_endswitch` vs `b13_ret`) — this is a Rust MIR output ordering difference, not a
  codegen difference. Flagged for a separate slice.
- **Unreachable optimisation**: Rust's MIR for `c23_unreachable` still emits the body of an
  always-true compile-time condition that Java's MIR folds away before codegen. Separate
  slice.

### Why only one of the 11

The brief predicted some Cluster-B tests would also trip Cluster-C and asked not to chase
all 11 in one slice. The ratio turned out skewed (1 of 11) because the switch tests pick
small-integer loop counters that Java's RegisterChoice has a strong heuristic for — the
same heuristic that pays off most on the rest of the Cluster-C failures. The port of
SwitchSelection is byte-correct where the surrounding X-residency agrees with Java; the
remaining gap is RegisterChoice, not SwitchSelection.

### Verification

- `cargo test` in `rust-codegen/`: 309 pass (+7 new `switch_selection` unit tests).
- `./gradlew build`: green.
- `./gradlew rustLirDiff` (raw MIR): 21 of 93 byte-identical (was 20), 21 of 21 known-passing stay
  green. `20 → 21` = +1 (`enums`).
- 0 of 93 tests panic on `unimplemented!` (was 11 on Switch).

### Size

Rust LOC (production + tests):

- `switch_selection.rs` (new): 400 LOC production + 90 LOC unit tests.
- `visitor_driver.rs` edits: +40 LOC (collect tables, emit after `flush_held`, chain
  dispatch).
- `asm_writer.rs` + `selection.rs` relaxable threading: 3-line change in each.

Total slice-3o: ~540 Rust LOC, within the brief's 400–600 estimate.

### Log

- Pulled the task; ran `./apmw install`; studied Java's `SwitchSelection` + Rust
  `visitor_driver`'s `unimplemented!` site.
- Ported `SwitchSelection` structs + `plan` + `table_for` + `chain` + `table` + `x_inits` +
  `to_default` in one pass; wrote 7 unit tests on the planner.
- Wired `Op::Switch` into `drive_function`: `plan` → `None` falls through to `instr`'s
  `Op::Switch` arm which now dispatches to `chain`; `Some` records a `Written` and emits the
  dispatch; after `flush_held`, writes the `.word` entries.
- First rustLirDiff: 20 known-passing stayed green, 1 regression — every switch test showed
  `jmp` where Java had `bra`. Dug into `BranchRelax`: its `is_relaxable_jump` reads
  `in_.relaxable`, which nothing in the pipeline was ever setting. Found the culprit:
  `AsmWriter::ins_with_owner` hard-coded `relaxable: false`, `Selection::emit_direct_relax`
  took `_relax` and dropped it. Threaded through.
- Second rustLirDiff: 21 byte-identical (+ `enums`), 20 known-passing + enums. Remaining 10
  Cluster-B tests all mismatch on Cluster-C-shaped reasons (above).
- `./gradlew build` green in 15 min.

## Slice-3o Cluster C — RegisterChoice.runParts scaffold + phi-copy owner preservation

Groundwork for sub-theme 2 (loop counters in X — four tests: `indexed_pointer`,
`loop_test_moved`, `regress_x_step_address`, `c23_embed`). No new LIR tests go byte-identical
in this slice; the pieces this slice lands are prerequisites that the next slice's follow-up
(`Weights.estimated` + worst-case undo) needs to make the payoff visible.

### What the slice adds

- **`Selection::copy` carries owners on 16-bit phi copies** (`backend::selection.rs`, ~10 Rust
  LOC changed). Java models a φ copy as an `LCopy` node whose `from.owner` and `to.owner` the
  pipeline uses to coalesce the incoming- and value-places of the φ. The Rust LIR has no
  `LCopy`, so selection has to emit `lda/sta` directly — but the previous `copy` used the raw
  `self.out.ins(..., text, None)` path and dropped both owners. With the owners preserved,
  `PlaceColouring.analyse` sees the copy edge, coalesces the two places and treats their
  reads/writes as one group, matching Java's view of the φ.

- **`mir_codegen::lir_loops_for`** (~25 Rust LOC). Mirrors Java's `Weights.loops(f, lf)`: maps
  each natural loop of the MIR function (via `rust_mir::loops::find`) to the set of LIR block
  indices under the MIR block labels of that loop. Replaces the `Vec::new()` placeholder
  `rc_loops` that the slice-3l wiring passed to `register_choice::run`.

- **`register_choice::parts`** (~45 Rust LOC). The Rust port of Java's `RegisterChoice.parts`:
  for a given loop, enumerates the subsets of its blocks where register `r` is free (no
  writer that isn't the group `g`, `r` not live at the block's start). Returns the "all free"
  subset and the "hot" subset (blocks that run at least a quarter as often as the loop's
  heaviest block), exactly as Java does. Empty where nothing would go.

- **`register_choice::run_parts`** + **`rounds` parts-only branch** (~90 Rust LOC). The
  entry point and loop-mode that Java's `RegisterChoice.runParts` uses for the second RC
  pass. `rounds` now takes a `parts_only: bool` flag: `false` keeps the slice-3l behaviour
  (whole-function + one plan per loop); `true` skips those and tries each part of every loop
  one group at a time, mirroring Java's `partsOnly && chosen > 0 { break; }` guard that lets
  a worst-case check judge each part before the next.

### What this slice does NOT ship

- **Weights.estimated port.** Java's `RegisterChoice.runParts` takes
  `Weights.of(lf, Weights.estimated(f, counts))` — per-block run-count estimates where a
  loop's head runs TRIPS=8 times per entry and branches share equally. Without them the
  benefit of a part plan (compare fusion saves vs. load/store edge costs on the boundaries)
  comes out at or below zero on the four sub-theme-2 tests, and no plan survives the
  `benefit > 0` gate. Porting is ~150–200 Rust LOC (`Weights.estimate` graph walk) plus the
  loop/innermost/parent plumbing.

- **Worst-case undo guard.** Java passes `code -> finishedWorst(…)` to `runParts` and undoes
  any part plan whose application makes the function's worst-case cycle count grow (a rare
  path pays the loads/stores and may be the worst one, ADR-6GC705EG). The Rust port skips
  the undo: once `run_parts` is wired into the pipeline the guard has to come with it, else a
  compare-fusion win on the head block can be erased by a stx/ldx storm on an exit the
  post-passes don't recover from. Porting needs `dampf.lir.Timing.maxCycles` (not yet in the
  Rust `timing` module).

- **Wiring `run_parts` into `emit_module_functions`.** The scaffold is callable from tests
  and will light up once the two items above land; `mir_codegen` only runs the slice-3l
  `register_choice::run` path. Enabling it before the weights+undo pair is ready regresses
  the current 20/20 known-passing floor on the tests where part plans find a trivial
  compare fusion but the pipeline edges overspend on blocks whose `Weights.of` depth-weight
  overestimates.

### What stays green

- `./gradlew rustLirDiff` (raw MIR): 21 of 93 byte-identical (unchanged from slice-3o
  SwitchSelection's floor), 21/21 known-passing green.
- `./gradlew build`: green.
- `cargo test`: 302 passing (unchanged).

### Follow-up

- Port `Weights.estimate` (and `Weights.of(lf, estimated(f, counts))`).
- Port `Timing.maxCycles` enough for the `runParts` worst-case guard, or an approximation
  that only needs post-pass stability on the four target tests.
- Wire `register_choice::run_parts` into `emit_module_functions` after both pieces land, add
  the four tests to `lir-known-passing.txt`, verify no existing test regresses.

## Slice-3p (run_parts) — Weights.estimated use + worst-case undo guard + run_parts wiring

The second half of sub-theme 2's prerequisites: land the pieces slice-3o Cluster C said were
missing, so `run_parts` can run inside the real pipeline. Weights.estimate itself was
already ported in slice-3l (`weights::estimated` + `weights::estimate`); the slice-3o note
was slightly off. This slice adds the undo guard, wires `run_parts` into
`emit_module_functions`, and fixes one phi-copy artifact. No new LIR tests go byte-identical
because three orthogonal issues (listed below) still block the four sub-theme-2 targets.

### What the slice adds

- **Worst-case undo guard in `register_choice::rounds`** (`backend::register_choice.rs`,
  ~25 Rust LOC). `rounds` now takes an `Option<&dyn Fn(&LFunction) -> i64>` `worst` parameter.
  When set (parts-only mode, via `run_parts`), the pre-loop `worst_now = worst(lf)` fixes
  the baseline, and after each applied plan `worst(lf)` is compared; a plan that grows the
  worst case has its items reverted via `lf.rebuild(before)` and the chosen count is
  decremented by one (so the net `n` is 0 for that round). Matches Java's `rounds(..., worst)`
  with `partsOnly && (now > worstNow)` undo at the same point.

- **`mir_codegen::finished_worst`** (~110 Rust LOC). Rust port of
  `MirCodeGen.finishedWorst(f, items, ...)`: clones the (uncoloured) LFunction, runs
  `place_colouring::analyse` + `colour` + `assign_places` on it, then the finish pipeline
  (`RedundantLoads`, `Peephole`, `ByteStretches`, `ByteLoops`, `Widths`, `HighByteZero`,
  `KnownCarry`, `DeadStores.run` + `.sink`), and returns `timing::of(..., callee → zero)`'s
  worst case. Wrapped in `std::panic::catch_unwind` so a pass that panics (e.g. `timing::of`
  on a form that falls through its last block before `BranchRelax`) returns `i64::MAX`,
  mirroring Java's `try/catch (RuntimeException)` that returns `Long.MAX_VALUE` from
  `MirCodeGen.worstOf`. The Widths retry (run with and without, pick `min` worst case) is
  omitted — on the target corpus Widths does not change worst case on any function whose
  part plan reaches the guard.

- **`run_parts` wired into `emit_module_functions`**
  (`backend::mir_codegen.rs`, ~40 Rust LOC changed). After `register_choice::run`, builds
  `rc_part_weights = lir_weights_for(lf)` (from the already-ported `weights::estimated`) and
  passes the `finished_worst` closure as the undo callback. Captures the block order (from
  `visitor_driver::drive_function`), `AsmWriter.loop_bounds` (needed by `timing::of`) and
  `Ranges::analyze(f)` once per function so the finish closure can replay the pipeline
  without re-running selection.

- **Phi-copy identity elision in `register_choice::apply`** (~30 Rust LOC changed, plus a
  2-line `last_instr_index` helper). Java elides an `LCopy` whose `to` and `from` resolve to
  the same group inside `MirCodeGen.assignPlaces`; Rust has no `LCopy` so the φ emits
  `lda owner; sta owner`, and `apply`'s single-instruction replacement turns the pair into
  `txa; tax` (or `tya; tay`) — a dead swap through A. `apply` now tracks whether each output
  item came from a replacement and, when adjacent `tax; txa` / `txa; tax` / `tay; tya` /
  `tya; tay` output items both came from replacements, drops the pair. Safe because both
  items were emitted *for* the same group's phi-copy — A was never live between the two
  `copy` sites (there was nothing between them to read it). Removes the one artifact that
  turned the 21-line `regress_x_step_address` diff into 22 lines (down from 60 pre-slice).

- **`high_byte_zero::run` signature kept generic.** Tried relaxing the generic param to
  `?Sized` so the pass could accept `&dyn Fn(&Owner) -> bool`, then reverted — `Peephole`
  / its internal helpers would've needed the same relaxation. Kept `finished_worst` itself
  generic (`T: Fn(&str, bool) -> bool, Z: Fn(&Owner) -> bool`) and let the wrapper closure
  in `emit_module_functions` deref monomorphise.

### What stays green

- `./gradlew rustLirDiff` (raw MIR): 21 of 93 byte-identical (unchanged), 21/21 known-passing green.
- `./gradlew build`: green.
- `cargo test`: 309 passing (+7 from slice 3o; new tests from other crates, no new tests here).

### Why the four target tests do NOT go byte-identical

Three orthogonal blockers, each a follow-up slice's worth of work:

1. **Plan selection gap on `indexed_pointer` / `loop_test_moved`.** `run_parts` generates no
   part plan at all for these — not a worst-case rejection (I verified with the guard
   disabled: same output). Structurally identical to `regress_x_step_address` (i8 for-loop
   counter + body with `jsl`), but Rust's `plan()` doesn't find a positive-benefit X-part
   plan. Likely cause: the `fused` detector (compare fusion `lda p; cmp #k` → `cpx #k`) or
   `step_form` detector (inc/dec step) doesn't match because of an LIR shape difference
   between the three tests — a `rep #$20` / `clc` / phi-copy ordering around the step block
   in `indexed_pointer` and `loop_test_moved` that isn't there in `regress_x_step_address`.

2. **Frame-layout order on `regress_x_step_address` / `c23_embed`.** Java places
   `%0` (the i8 counter) at `frame+0` and keeps `stz frame+0; ldx frame+0` at entry. Rust
   places `%0` at `frame+4` and emits `ldx frame+4` against uninitialised memory in some
   cases (the `stz` was removed because `DeadStores` sees the slot as dead — the only reader
   is the part plan's edge load, which runs *after* `DeadStores` in the finish pipeline as
   replayed by `finished_worst`). Java's `PlaceColouring` iterates groups in an order that
   puts the hottest group first; Rust's doesn't. Independent of this slice.

3. **Cross-block identity-copy elision on `c23_embed`.** The `apply`-local elision only
   catches adjacent replacement pairs *within one block*. `c23_embed`'s %5 phi-copy spans
   `b0_entry` → `b1_for` (the `lda frame+4` is the last instruction of the predecessor and
   the `sta frame+4` is the first of the loop head), so the apply-local check sees a label
   in between and bails. Java elides because the LCopy node sits inside `b1_for` and never
   gets expanded when it's an identity. A follow-up could recognise cross-block identity
   phi-copies either at `copy()` emit time (knowing they will coalesce) or in `assign_places`
   (checking owner groups rather than resolved text).

### Follow-up

- Fix (1): compare the actual `plan()` decisions on `regress_x_step_address` vs
  `indexed_pointer`; likely a shape in `fused` / `step_form` that misses a rep/clc
  sandwich or a phi-copy order.
- Fix (2): port Java's `PlaceColouring` group ordering (hottest group first) so %0 lands
  in `frame+0` on the four targets. `DeadStores` will then keep the `stz` because the part
  plan's `ldx frame+0` reads it.
- Fix (3): check owner-group identity in `assign_places` (not just owner text) and drop
  the corresponding `lda; sta` pair anywhere it appears, including across block labels.

## Slice-3p (phi): PlaceColouring owner lookup + phi-copy pair elision — 21→27 LIR green

Cluster-C sub-theme 1 from the slice-3n triage: Rust and Java diverged on the slot the phi
emits its initial store to. The triage blamed a coalesce-ordering gap in `PlaceColouring`;
reading the code showed the bug was one layer later in the pipeline. This slice fixes it and
shipped the phi-copy pair elision that Java's `LCopy` structurally provides and the Rust LIR
had been missing.

### The bug

`PlaceColouring.coalesce` already merged a phi's `(i<iid>, incoming=false)` group into its
`(i<iid>, incoming=true)` group whenever the interference graph let it: the coalesced group
carried `into = Some(incoming_group_index)`, and `rep()` through that chain returned the
incoming group. The groups' addresses after `colour` were right.

`assign_places` then rewrote each operand's text from its pre-colouring offset to the final
colour-picked offset via two lookups: first `owner_group`, then (on None) a text-indexed
`place_at_op` fallback. `owner_group` walked the groups and, for each, checked only
`members.first()`:

```rust
if let Some((k, inc)) = an.place_info.get(m.key.0) {
    if k == &owner.key && *inc == owner.incoming {
        return Some((gi, owner.word));
    }
}
```

For a phi's `(i<iid>, incoming=false)` operand, no group's first member matched: the
coalesced group's first member is the incoming place, not the own place, and the own group
was skipped on `into.is_some()`. The fallback took `place_at_op[text]`, and in the pass-1
walk that map was overwritten by every instruction that shared the operand text — a value
much later in the function. The phi's own place ended up assigned to that unrelated value's
slot: `+10` instead of `+4` in `regress_byte_high_byte`, `+22` instead of `+8` in
`compare_sum`.

### The fix

Two parts in `src/backend/place_colouring.rs` and one in `src/backend/selection.rs`.

- **`owner_group` now uses the interned place index** (~15 Rust LOC). Looks `(owner.key,
  owner.incoming)` up in `place_info` to get a `PlaceKey`, builds the `Place`, and goes
  through `group_of` — the map that every place (coalesced or not) lives in. `assign_places`
  follows `rep()` on the returned index, so the placement representative is reached whether
  the group was coalesced into another or still stands on its own.

- **`Selection::copy` flags both halves with `from_copy = true`** (~5 Rust LOC + one new
  field on `LInstr`). Java models the lda/sta pair as a single `LCopy` node and
  `MirCodeGen.assignPlaces` expands it only where the two sides differ. The Rust LIR has no
  `LCopy` — `Selection::copy` emitted both halves unconditionally and nothing dropped them
  when colouring brought them to the same address.

- **`drop_coalesced_copies`** (~30 Rust LOC, called at the tail of `assign_places`). Walks
  each block, drops every adjacent `lda / sta` pair where both halves carry `from_copy = true`
  and the rewritten operand text is identical. The phi's intra-block copy resolves to a
  no-op after coalescing picks one slot; phi_copies' predecessor-side copy does the same
  when the source value shares the phi's slot.

The `from_copy` field also required threading the new flag through `AsmWriter.ins_full` (a
sibling of `ins_with_owner` that takes it; `ins_with_owner` delegates to `ins_full` with
`from_copy = false`), plus the usual default-false in the two `LInstr` literals Rust has
elsewhere (`src/lir/parser.rs`, `src/lir/printer.rs`, `src/backend/timing.rs`). Total
~80 Rust LOC changed, no file outside `rust-codegen/` touched.

### What stays green

- `./gradlew rustLirDiff` (raw MIR): **28** of 93 byte-identical (was 21), 27/27 known-passing stay
  green, 7 new tests added to the gate (`bank_7f`, `bit_select`, `c23_embed`,
  `compound_side_effects`, `flags_after`, `regress_x_two_entries`, `shift_constant`).
  `c23_embed` was listed as a deferred target of the sibling slice-3p (run_parts); the phi
  fix closes it incidentally after rebase onto develop.
- `./gradlew build`: green.
- `cargo test` in `rust-codegen/`: all existing tests pass (no new tests this slice —
  behaviour is covered by the harness).

### What this slice does NOT ship

The five tests the slice-3n triage named for Cluster-C sub-theme 1 (`compare_sum`,
`mul_by_256`, `multiply_runtime`, `regress_byte_high_byte`, `regress_signed_compare_value`)
still mismatch. Their remaining diffs after this slice are not the phi slot. Follow-ups:

- **Sign-extended high-word `sta` for a fused signed i32 compare** (blocks `compare_sum`,
  `mul_by_256`). Java's `branch.compareAndBranch` on `cmp slt i32` consumes the high word
  of the computed operand from A (`txa / adc #$0000` leaves it there, the next `eor #$8000`
  reads it), so `result(i, 1)`'s `sta` is dead and `DeadStores` removes it. The Rust pipeline
  stores the high word to the operand's place at `result(i, 1)` and then reads it from
  memory in the fused compare — `DeadStores` keeps the `sta` because it is live, and the
  diff gains an extra `sta +N` per fused compare. Fixing it is either forwarding the high
  word out of `result(i, 1)` when the next use is a fused compare, or reading the compare's
  high word from A in `branch_selection`; roughly one slice.

- **`rep #$20` ordering around `HighByteZero`** (blocks `regress_byte_high_byte`). Java
  emits an 8-bit `lda +10` followed by `rep #$20`; Rust emits `rep #$20` then a 16-bit
  `lda +10`. Both are correct but the cycle column differs (20 vs 28). This is a
  `HighByteZero` / `Widths` interaction, not a selector issue — one slice.

- **Loop counter in X** (blocks `multiply_runtime`, `regress_signed_compare_value`).
  Cluster-C sub-theme 2, explicitly deferred: needs `Weights.estimate` + `Timing.maxCycles`
  from the slice-3o follow-up list above and `register_choice::run_parts` wired into
  `emit_module_functions`.

### Follow-up

- The sign-extended high-word `sta` fix for the fused signed i32 compare (one slice,
  closes `compare_sum`, `mul_by_256`, likely others).
- `HighByteZero` / `Widths` ordering around 8-bit loads before `rep #$20` (one slice,
  closes `regress_byte_high_byte`).

## Slice-3q: own-byte set from post-colouring addresses — 28→31 LIR green

Cluster A from the slice-3p follow-up: Java keeps a `sta` of the high word of an i32 value
that nothing reads (the next consumer is a `trunc` or a fused signed compare that uses A
directly) out of the LIR. The Rust port emitted it and `DeadStores` did not take it out.
Three target tests close with one small change to how `DeadStores`'s own-byte set is built.

### The bug

`DeadStores::new` takes the frame byte offsets of the function's value places — its
parameters, instructions and φ incoming places — and treats a store that writes all its
bytes from own as a candidate for removal. `MirCodeGen.ownValueBytes` reads those offsets
from `placeAt`, which is the post-colouring address map. The Rust port built `own_bits`
from the snapshots of `sel.place` and `sel.incoming` taken at the end of selection, before
`register_choice::run`, `register_choice::run_parts` and `place_colouring::colour`
coalesced and re-laid the groups. A high-word slot whose final address ended up at e.g.
`frame+12` through a coalesce was marked at its pre-colouring offset (e.g. `frame+6`)
instead, so `DeadStores::def` on `sta frame+12` rejected it ("not all bytes are own") and
left the write in. The same mismatch lived inside `finished_worst`'s cloned pipeline for
the `run_parts` undo guard — `DeadStores` there was blind to the same stores.

### The fix

`own_value_bytes` now takes a `&place_colouring::Analysis` (the post-colouring one) and
resolves each key through `place_info` + `group_of` + `rep`, so every place lands at its
final address exactly as Java's `placeAt.get(Place(...))` does. Built in the main pipeline
right after `place_colouring::assign_places(&mut lf, &an_post, FRAME)`, and in
`finished_worst_inner` right after the equivalent `assign_places` on the clone. The
pre-colouring `place_map`/`incoming_map` snapshots are no longer passed through. The
`finished_worst` closure now carries `arg_in_place` (the `argument_of` map) in place of
the `&BitSet` — the own-byte set is derived locally from the post-colouring analysis each
call, matching Java's `finishedWorst` that re-reads `placeAt` after it (temporarily)
applies the colour. One `use` import grew to pull in `Analysis`, `Place`, `PlaceKey` and
`rep` from `place_colouring`. Total change: ~50 Rust LOC in `backend::mir_codegen`, no
other file touched.

### What stays green

- `./gradlew rustLirDiff` (raw MIR): **31** of 93 byte-identical (was 28), 31/31 known-passing stay
  green. Three new tests added to the gate (`c23_nullptr`, `mul_by_256`,
  `regress_do_conditional`).
- `./gradlew build`: green.
- `cargo test` in `rust-codegen/`: 309 passing (unchanged — no new unit tests here; the
  behaviour is covered by the harness).

### What this slice does NOT ship

Remaining Cluster-A targets have other blockers that this slice does not touch:

- **`compare_sum`.** The biggest dead-sta instances closed (four high-word `sta +22` after
  fused signed i32 compares are gone), but the function still carries Cluster-C
  sub-theme 2 differences (`j` loop counter in X) and one branch-form mismatch
  (`bcs b44_endif` becoming `bcc @L46; ldx +0; bra b44_endif`) that register colouring
  emits an X-restore for one leg of. Diff shrank from 78 to 46 lines.

### Follow-up

- `compare_sum`'s remaining diff — Cluster-C sub-theme 2 (loop counter in X). Same shape
  as `regress_x_step_address` and the other sub-theme-2 targets.
- `HighByteZero` / `Widths` ordering around 8-bit loads before `rep #$20` (one slice,
  closes `regress_byte_high_byte`).
- Cluster-C sub-theme 2 proper (plan-selection gap in `run_parts` / `Weights.estimated`):
  `indexed_pointer`, `loop_test_moved`, `regress_byte_dec`, `pointer_to_int`,
  `regress_x_step_address`, `constexpr_objects`, `pointer_to_array`, parts of
  `multiply_runtime` / `regress_signed_compare_value`.

## Slice-3r: RegisterChoice on up-to-date analyses, φ copies as one item (31→47 LIR green)

Cluster C sub-theme 2 (loop counters in X), called cluster E in the slice's brief. The plan
selection itself was ported correctly. What it was told about the code was wrong, in these places:

- **One analysis for all rounds.** Java calls `PlaceColouring.analyse` at the start of every
  round. Rust was handed one `Analysis`, whose `access` is keyed by flat item index, and kept it
  after a plan had moved the items. `run` and `run_parts` now take the function that makes it.
- **Weights and loops moved to other blocks.** `follow` looked up the new positions of the items
  among the old ones. `apply` now returns the former block of every item it writes. `run_parts`
  also got the loops as they were before `run` had cut the code into new blocks.
- **Places found by text.** `place_at` knew only a group's first member, skipped coalesced
  groups, and then asked for the operand text. Before the colouring two values can have the same
  text. It now uses `place_colouring::owner_group` (slice 3p).
- **No owner on new instructions.** The `ldx` / `stx` on the ways into and out of a loop, and
  `ldx q` / `cpx q` made from `lda q` / `cmp q`, had none, so later rounds did not see them and
  the colouring gave them an address by text: `ldx dampf_frame+4` where nothing had been stored,
  in `regress_x_step_address`.
- **The wrong weights for the first phase.** `run` weighs by loop depth (`Weights.of`); only
  `run_parts` and `Widths` take the estimate. Every LIR block has a weight now, that of the last
  MIR label above it, also when its own label is a local one.
- **φ copies as two instructions.** Java has one `LCopy` until the places have addresses. The
  choice of registers replaces it as a whole (`LDX from`, `STX to` or nothing), and looks for
  steps, flags and free loads past it. Rust has an `lda` / `sta` pair flagged `from_copy`, which
  `register_choice` and `place_colouring::analyse` now treat as that one item (the place it
  writes is named first, and A holds nothing known after it). The swap elision in `apply`
  (slice 3p) is gone: it stood in for this.
- **Smaller ones.** The gain of `TXA / ADC q` for `LDA q / ADC p` counts the `TXA`; `parts` knows
  the registers the function returns in; the owner at a loop edge is the place that is live
  there, not the group it was coalesced into; the undo guard takes the smaller worst case of the
  code with and without `Widths`.

### Verified

- `rustLirDiff` (raw MIR): 47 of 93 identical (was 31), none of the 31 lost. New: `byte_loops`,
  `compare_sum`, `constexpr_objects`, `dead_loops`, `indexed_pointer`, `licm_likely`,
  `loop_test_moved`, `multiply_runtime`, `pointer_to_array`, `pointer_to_int`,
  `regress_byte_dec`, `regress_phi_through_cast`, `regress_x_step_address`, `switch_narrow`,
  `x_counters`, `x_stepped`.
- `cargo test`: 4 new tests (313 in the library), one for each of: places by owner, weights that
  follow the code, the owner at a loop edge, a φ copy as one `stx`. Each fails when its bug is
  put back.

### What is left: 42 tests that differ

- **Frame addresses (12 tests differ in nothing else).** `bank_7f_pointers`, `compare_zero`,
  `const_elements`, `induction_tests_moved`, `loop_collapse`, `pointer_index`, `pointer_offsets`,
  `pointers`, `regress_branch_phis`, `romdata`, `tables`, `typedef_struct_tag`; also part of
  `calls`, `inlined_everywhere` and perhaps `strings`. A likely cause, not yet checked: Java's
  `colourPlaces` puts a caller's frame above its callees' frames as they are *after* colouring
  (`placedBase` + `placedSize`), Rust's `ModuleLayout` fixes the bases before. The best next
  slice.
- **The load before `rep #$20` (2 tests, 2 lines each).** `regress_byte_high_byte`,
  `regress_signed_compare_value`: Java loads 8 bits and then switches, Rust the other way round
  (`HighByteZero` / `Widths`).
- **The MIR in the comments differs already (23 tests).** (Solved in slice 3s: the dumps
  lacked the MIR steps before selection, and Java's used another block order.) For example a branch Java has folded
  (`c23_unreachable`, `divide_known_sign`) or a return it has duplicated
  (`c23_generic_dispatch`). The cause lies before selection and is not traced yet; codegen work
  on these tests cannot close them alone.
- **Not looked at:** `string_h`, `regress_branch_reads_phi`, the rest of `strings`, and
  `#$00FF` against `#$FFFF` for an i8 argument of -1 in `calls`.
- Not ported, no test above is known to need it: the second selection with biased signed
  comparisons (`biasedCodes`), and keeping a function's width switches where `Widths` makes its
  worst case larger.

## Slice-3s-frames: frame addresses as Java assigns them (47→61 LIR green)

All counts here are for the **unoptimised** pipeline: `rustLirDiff` compares both compilers
without the MIR optimizer, which is not what dampf ships. Measured on `develop` at 0b78d95. The task
that compares this way is called `rustLirRawMirDiff` since the section after this one.

### The cause, and a bug it had been hiding

Slice 3r's guess was right, and checked on `compare_zero` and `romdata` with Java's `placedBase` and
`placedSize` before anything was changed. `FrameLayout` only proposes a frame's size. The
colouring then makes the frame smaller (`_add_cells`: 20 proposed, 18 placed) or **larger**
(`_length`: 14 proposed, 16 placed). Java's `colourPlaces` goes callees first and puts each frame
above its callees' frames as placed. Rust put it above the proposed ones.

Where a callee grew, that was not a different address but **wrong code**: the caller's frame
overlapped the callee's. In 6 programs of the corpus a value that is live over a call lay in bytes
the callee's frame takes: `asm_functions`, `induction_tests_moved`, `inlined_everywhere`,
`inlined_outer_loop`, `pointer_index`, `published`. (Found with a temporary check in the
generator: the places live after each `jsl` against the end of the callee's placed frame. After
the change it finds none among 698 values live over a call.)

### What changed

- **Selection of all functions first, then the places, callees first.** `emit_module_functions` is
  now `select` for every function with the proposed bases (selection's decisions need some), then
  `place_and_finish` in the order of `ModuleLayout::callees_first`.
- **`PlacedFrames`** is Java's `placedBase` / `placedSize` / `frameTotal`: a frame begins where the
  highest frame of its callees ends, and ends after the highest of its own places the code names.
  A value computed in a callee's parameter does not count, it lies in the callee's frame.
- **Arguments.** `arguments_in_place` names the callee's parameter (`CalleeParam`) instead of an
  address, since the address is only known once the callee is placed. `OwnerLookup` takes the placed
  bases for these values and for the parameters a call stores to. Its `by_offset` map was read by
  nothing and is gone.
- **The limit.** Both of Java's checks against `MAX_FRAME` (7648 bytes), on the proposed and on the
  placed frames, with Java's message.
- The `; parameter` notes are written after the colouring, with the placed address, as in Java.

### Verified

- `rustLirDiff`: 61 of 93 identical (was 47), none of the 47 lost. New: the 12 tests slice 3r
  named, and `inlined_everywhere` and `regress_branch_reads_phi`. No test that still differs
  differs only in frame addresses.
- `cargo test`: 5 new tests (318 in the library) for two callees of which one grows, a callee shared
  by three callers that the module names first, frames that shrink, an argument computed in place,
  and the limit at its exact boundary. Expected bases and sizes are Java's. Each program's code is
  also checked operand by operand: in its own frame above all callees, or exactly on a callee's
  parameter. All 5 fail when the proposed bases are put back.

### What is left: 28 tests that differ, and 2 wrong results found on the way

Not caused by the frames, not fixed here; both are **wrong code**, not only different code:

- **A negative `i8` constant as an argument** is stored sign-extended: `lda #$FFFF` where Java has
  `lda #$00FF`. The callee takes the high byte of a byte parameter to be 0, so
  `uint16_t low(int8_t x) { return (uint8_t)x; }` returns $FFFF for `low(-1)` instead of 255. It is
  the only line in which `calls` still differs.
- **Arguments of a function that is only declared so far are not converted to the parameter's
  type.** With `int32_t wide(int32_t x);` before and the body after the call, `wide(a)` for an
  `int16_t a` passes a high word of 0, also for a negative `a`; a constant 300 for a `uint8_t`
  parameter arrives as 300. The MIR has it already, so the cause is in `rust/` or `rust-mir/`.

The other tests are as listed under slice 3r.

## Slice-3s (pipeline): the MIR dampf really selects from (optimised: 34 of 93)

### What was wrong with the comparison

- **No optimizer.** `LirDump.java` went from `Lower` to `MirCodeGen`, `cmd_lir_dump` and
  `compile` likewise. `dampf.Compiler` runs `Reachable` and the MIR optimizer in between.
- **Steps before selection missing in Rust.** Java's `Selection.layout` runs `ExitEdges.split`,
  `Returns.duplicate` and `PointerRemat.run` on each function and `Hints.strip` on the module.
  Rust did not. This and the next point are why the MIR comments of 23 tests differed.
- **A profile that was not there.** `LirDump.java` gave `MirCodeGen` the block counts
  `(f, b) -> null` since slice 3c. `Compiler` passes `null` without a profile. With a function
  Java takes the layout for profiled code, with every count unknown. It passes `null` now.
  `TimingDump.java` still has the same argument: it compares the bounds of Java's own LIR, so
  its result holds, but for another block order than dampf's.
- **No include directory** for the Java dump: `fixed_point` and `published` failed there.
  `fixed_point` is identical now. `published` has an interrupt handler and is skipped, see below.

### What the slice adds

- `rust-mir`: `passes/exit_edges.rs`, `passes/pointer_remat.rs`, `reachable.rs` (`run` and
  `need_code`). `Hints.strip` removes unreachable blocks, which renumbers Rust's `BlockId`s, so
  it renumbers the ranges too (Java keys them by the `Block` object).
- `rust-codegen`: `backend/mir_prelude.rs` runs the four steps in Java's order. The ranges that
  come out of `Hints.strip` go to `Selection`, `ModuleLayout` and `Timing` (in the register
  choice's worst-case guard).
  `backend/variable_banks.rs` is the second bank of `VariableBanks`.
- `lir-dump` and `compile`: `Reachable`, the optimizer, the second bank; `compile` leaves out
  functions inlined at every call (`needCode` / `withoutCode`). `lir-dump --raw-mir` is the old
  comparison, plus the four steps.
- Two gates, each with its own list: `rustLirDiff` (`lir-known-passing.txt`, optimised) and
  `rustLirRawMirDiff` (`lir-raw-mir-known-passing.txt`, optimizer off).

### Counts

| Gate | Pipeline | Identical | Differ | Skipped |
|---|---|---|---|---|
| `rustLirDiff` | optimised MIR, as dampf compiles | **34 of 93** | 56 | 3 |
| `rustLirRawMirDiff` | raw MIR | 78 of 93 (61 after slice 3s-frames) | 12 | 3 |

Measured with slice 3s-frames merged. Without it the optimised count was 34 as well, the raw one
57: the frame bases alone close no test on optimised MIR, where every test that differs also has
one of the causes below. All 61 tests of the former list pass on raw MIR.

Skipped: `interrupts`, `context_copies`, `published` (interrupt handlers). The MIR comments are
the same in every test that is compared, on both pipelines.

`rustRomDiff` (the whole `compile` command, optimised) gives 16 of 93 identical ROMs, 73 skipped.
Its list still names only `tiny`; the other 15 are for a slice that looks at the ROM side.

### Rust's LIR computes wrong results in 36 of 88 exec tests

The same 36 before and after the merge of slice 3s-frames.

This is on optimised MIR, and these are miscompilations, not differences in style. They were
found by running the code: each `.proc` of a program dampf had built was replaced by Rust's, the
ROM linked again and run in dampf's emulator, and the globals compared with those of dampf's own
ROM. As a control, the same exchange with Java's LIR gives 88 of 88 right. Not run: the three
skipped tests, `asm_functions` (assembly functions are not ported), and raw MIR.

`bank_7f`, `bit_select`, `byte_loops`, `compare`, `compare_zero`, `compound_side_effects`,
`control`, `eight_bit_stretches`, `hint_range`, `induction_tests_moved`, `inlined_everywhere`,
`inlined_outer_loop`, `licm_likely`, `loop_bounds`, `loop_collapse`, `loop_test_moved`,
`multiply_runtime`, `pair_loops`, `pointer_index`, `pointer_offsets`, `pointers`,
`pointer_to_array`, `register_part_of_loop`, `regress_branch_reads_phi`, `regress_byte_dec`,
`regress_phi_copy_flags`, `regress_signed_compare_value`, `regress_x_step_address`,
`regress_x_two_entries`, `regress_y_index_range`, `returns`, `romdata`, `signed_compare`,
`string_h`, `tables`, `x_stepped`. `regress_phi_copy_flags` and `regress_y_index_range` do not
end at all.

Three bugs cause all of them. A rough fix of each was tried, one on top of the other, and taken
out again (the fixes are the next slices' work):

1. **Marks are dropped.** (36 wrong → 5) A value stepped in place (`inc p`) has the place of the
   value it steps. Java records that with an `LMark`, a copy without code, and the colouring puts
   both values in one group. `Selection::mark_copy` in Rust does nothing, so the two are coloured
   apart and the `inc` works on a place nobody wrote.
2. **The multiplier is addressed in the wrong bank.** (5 → 1) `arith_selection::number` writes
   `sta $4202`; Java writes `sta f:$004202`. The data bank is $7E, so Rust's code writes and
   reads work RAM and the product is wrong. Alone to blame in `compare`.
3. **Constants are not wrapped to their type.** (1 → 0) Java's `Value.Const` wraps its bits when
   it is made, Rust's `Value::Const` is a plain variant and `lower.rs` puts the value in as it
   is. An i8 -128 is loaded as `#$FF80` instead of `#$0080`, and a 16-bit compare of the byte
   fails. Seen in `regress_phi_copy_flags`, and as `#$FFFF` for `return -1` in `control` and
   `loop_bounds`.

### Triage of the 56 that differ (optimised MIR)

By the trial fix that made a test identical, in the order they were stacked. The trials were
rough, so the counts say where to look, not what a proper port will give.

| Cause | Tests closed | Which |
|---|---|---|
| Marks (bug 1) | 24 (34 → 58) | `asm_functions`, `bank_7f`, `bank_7f_pointers`, `bit_select`, `byte_loops`, `compound_side_effects`, `const_elements`, `dead_loops`, `flags_after`, `hint_range`, `indexed_pointer`, `induction_tests_moved`, `inlined_everywhere`, `pointer_offsets`, `pointer_to_array`, `pointers`, `regress_branch_phis`, `regress_branch_reads_phi`, `regress_x_step_address`, `returns`, `signed_compare`, `split_words`, `strings`, `switch_narrow` |
| Multiplier's bank (bug 2) | 2 (→ 60) | `c23_unreachable`, `compare` |
| Constants (bug 3) | 1 (→ 61) | `control` |
| `Widths` kept although the worst case grows: Java compares and keeps the old switches (ADR-6FXZQXQB), Rust's last run of `Widths` does not | 1 (→ 62) | `enums` |
| `HighByteZero` never learns that a place is zero-extended: `LInstr::op()` parses the operand's text, which has no owner, and `make_zero_extended` ignores `Selection::clean` | 5 (→ 67) | `bitops`, `eight_bit_stretches`, `enum_objects`, `inlined_outer_loop`, `regress_x_two_entries` |

What still differs with all of them in:

- **Places inside a frame only (11):** `global_index_offset`, `loop_collapse`, `loop_test_moved`,
  `multiply_runtime`, `regress_byte_dec`, `regress_signed_compare_value`, `romdata`, `string_h`,
  `tables`, `unstored`, `x_stepped`. The code is the same, only addresses
  differ. It is not the frame bases: slice 3s-frames is merged, and with it `inlined_everywhere`
  and `inlined_outer_loop` left this group. The colouring goes by the order of the groups,
  and the trial made that order its own way, so a proper port of the marks may close them.
- **Register choice (10):** another value in X or Y, or in a register instead of the frame.
  `compare_zero`, `licm_likely`, `loop_bounds`, `mul_by_256`, `pair_loops`, `pointer_index`,
  `register_part_of_loop`, `regress_do_conditional`, `regress_phi_copy_flags`,
  `regress_y_index_range`. Not traced. Look again once the marks are ported.
- **Signed compares in the biased form (1):** `regress_phi_overlap`. Java selects a function
  with a signed compare twice and keeps the form with the smaller worst case. Not ported.
- **Branches of a jump table (1):** `switch_table`. Rust leaves `bcc @L0 / bra default / @L0:`
  where Java has `bcs default`, the second form of `BranchRelax`. Not traced.

On raw MIR 12 differ, none only in frame addresses: `calls`, `control`, `loop_bounds`,
`pair_loops`, `register_part_of_loop`, `regress_byte_high_byte`, `regress_phi_copy_flags` and
`regress_signed_compare_value` in two to four lines (the load before `rep #$20`, `#$00FF` against
`#$FFFF`), `eight_bit_stretches`, `inlined_outer_loop`, `string_h` and `strings` in more.

### What of `Compiler.java` the Rust drivers still do not do

- `ContextCopies` and everything for interrupts in code generation (frames per context, the
  entry stubs). The pass is in `rust-mir`; without handlers it does nothing, and programs with
  handlers are skipped.
- Assembly functions (`DAMPF_ASM`): pinned variables, their symbols as roots of `Reachable`, the
  check against the C body. Both LIR dumps compile the C body.
- Block counts from a profile, SlowROM, the timing report and `DAMPF_BUDGET`.
- `emit_global` in `compile` knows RAM globals of 1 and 2 bytes only.
- The dumps for `Weights`, `FrameLayout` and `Timing` still work on raw MIR, without the four
  steps and without an include directory.

### Next slices, in this order

1. The three bugs above. The marks first: they are 31 of the 36 wrong results and 24 tests.
2. The exec tests run on Rust's LIR as a gate of its own. A text comparison shows that code
   differs, not that it is wrong.
3. `HighByteZero`'s owners and the worst case after `Widths`.
4. Register choice and the places inside a frame, triaged again after 1 and 3.
5. The unconverted arguments slice 3s-frames found (a function only declared before the call).

## Wrapped constants and converted arguments, in the MIR (optimised: 35 of 94, raw: 83 of 94)

The two wrong results slice 3s-frames found, which are bug 3 and item 5 of the next slices above.
Both started before code generation; `rust-mir/JOURNAL.md` (2026-12-12) has the causes.

- A constant is wrapped to its type when it is made (`Value::constant`), so `low(-1)` loads
  `#$00FF`. The constants' readers in this crate were compared with Java's; none relied on the
  sign extension.
- A call after a prototype converts its arguments. The new exec test `prototypes` covers it, and
  is in the lists of `rustWeightsDiff`, `rustFrameLayoutDiff` and `rustTimingDiff` too. It raises
  every total by one.

| Gate | Pipeline | Before | After | New |
|---|---|---|---|---|
| `rustLirDiff` | optimised MIR, as dampf compiles | 34 of 93 | **35 of 94** | `prototypes` |
| `rustLirRawMirDiff` | raw MIR | 78 of 93 | 83 of 94 | `calls`, `control`, `loop_bounds`, `prototypes`, `regress_phi_copy_flags` |

On optimised MIR 56 tests differ and 3 are skipped, as before. `control`, `loop_bounds` and
`regress_phi_copy_flags` are among the 56: the triage above has their other causes (marks,
register choice). On raw MIR 8 differ and 3 are skipped: `eight_bit_stretches`,
`inlined_outer_loop`, `pair_loops`, `register_part_of_loop`, `regress_byte_high_byte`,
`regress_signed_compare_value`, `string_h`, `strings`.

The exec tests were not run again on Rust's LIR, so the list of 36 with wrong results above is
not measured anew. Bugs 1 and 2 are still in.

## Slice-3t-run: a gate that runs Rust's code (optimised: 53 of 90 right)

`rustLirRunDiff` does what `RunRustLir.java` did by hand for slice 3s, as a part of `check`.
`java-side/LirRun.java` takes the modules of dampf's ROM, replaces every `.proc` by Rust's, links,
runs the ROM in dampf's emulator and compares the globals. `LirDump.of` now returns the modules
with the LIR, so both come from the same run of `MirCodeGen`. No code generation was changed.

### What counts as right

- The expected values are the PC's: clang on x86-64 (`PcReference`, the execution tests' own
  class, which first runs the test with the undefined behaviour sanitizer). Slice 3s compared with
  dampf's own ROM.
- The control is the same exchange with the text `LirDump` prints. If it does not give the PC's
  values, the task fails and says that the harness is broken.
- Both sides must have the same functions. `RunRustLir.java` kept Java's `.proc` where Rust had
  none, which would have passed as Rust's.
- The runtime, the data, the assembler and the linker are dampf's. Wrong data from Rust's
  `compile` does not show here.
- The cycle limit is the execution tests' (600 frames).
- A test whose compared globals all keep their initial values would be skipped as proving nothing.
  There is none.

### Counts

| Task | Pipeline | Right | Wrong | Skipped | Control |
|---|---|---|---|---|---|
| `rustLirRunDiff`, gated | optimised MIR, as dampf compiles | **53 of 90** | 37 | 3 | 90 of 90 |
| `rustLirRawMirRunDiff`, reported only | raw MIR | 87 of 87 | 0 | 6 | 87 of 87 |

Measured on `develop` at c49bfb4 (#233, the wrapped constants). The 93 exec tests; the fixture
`tiny` is not among them. Before #233 it was 52 of 89 and 85 of 86: the new test `prototypes` is
right on both, and the one wrong result on raw MIR is gone. No test on optimised MIR became right
through the constants alone; the 37 are the 36 of slice 3s and `asm_functions`. The 53 are in `lir-run-known-passing.txt`, every exec test of `lir-known-passing.txt` among them.

Skipped on both: `context_copies`, `interrupts`, `published` (interrupt handlers, not ported).
Skipped on raw MIR only, because dampf's own code does not link there either: `bank_7f` and
`bank_7f_pointers` (the raw pipeline does not choose variables for bank $7F) and `switch_table`
(one function is larger than a ROM bank).

### Wrong results slice 3s did not name

- **`asm_functions`, optimised MIR** (7 of 41 values, `bits[1]` is 1 instead of 6). Slice 3s left it
  out because assembly functions are not ported; both LIR dumps compile the C bodies, though, so
  those can run. The cause is bug 1 of slice 3s, the dropped marks: `test_main` keeps its loop
  counter `%0` at `dampf_frame+0` and steps it with `inc z:dampf_frame+12`, and the counter of the
  inlined `bits16` is stepped at `dampf_frame+10` while it lives in X. Traced by reading the code,
  not by a trial fix.
- **`regress_phi_copy_flags`, raw MIR, before #233** (3 values, `a0[8]` was 0 instead of 128). Bug 3,
  the constants that were not wrapped: its LIR differed from Java's in one line, `lda #$FF80` for
  `lda #$0080`, where an i8 loop starts at -128. It is right since #233. On optimised MIR the same
  test still does not end.

So raw MIR hides the bugs that are left: every test that runs is right there, while the optimised
code, which is what dampf ships, is wrong in 37.

### Why raw MIR is not part of `check`

Nothing in it can fail but the control, and it would double the gate's time. Run
`./gradlew rustLirRawMirRunDiff` after a change to selection.

### For the next slices

Add the tests your slice makes right to `lir-run-known-passing.txt`; the task prints them as
candidates. `rustLirRunDiff` names up to three wrong values per test, and
`build/rustLirRunDiff/results/<test>/` has `rust.txt` (Rust's LIR) and both ROMs with their assembly,
under `java/` and `rust/`.

`rust-codegen lir-dump` itself is slow on three tests: under load `pair_loops` took 15 s,
`regress_y_index_range` 11 s and `regress_phi_copy_flags` 7 s, most others well under one. Not traced.

## Slice-3t-marks: a value stepped in place keeps its place (optimised: 35→65 of 94, wrong results 37→4)

`i + 1` in the place of `i` is one `inc`. Both values share the address then, and Java says so
with an `LMark`, a copy without code from `i` to the sum. Rust's `Selection::mark_copy` did
nothing, so the colouring put the two in different places and the `inc` worked on one nobody had
written (bug 1 of slice 3s).

### Counts

Both columns on `develop` with #234 (the gate above) merged.

| What | Pipeline | Before | After |
|---|---|---|---|
| `rustLirDiff`, identical | optimised MIR | 35 of 94 | **65 of 94** (26 differ, 3 skipped) |
| `rustLirRawMirDiff`, identical | raw MIR | 83 of 94 | 83 of 94 (8 differ, 3 skipped) |
| `rustLirRunDiff`, right | optimised MIR | 53 of 90 (37 wrong) | **86 of 90** (4 wrong, 3 skipped) |
| `rustLirRawMirRunDiff`, right | raw MIR | 87 of 87 | 87 of 87 (6 skipped) |

Raw MIR keeps every variable in its slot, so no value is ever stepped in the place of another: no
exec test writes a single mark there, and no line of its LIR changed.

The control, Java's LIR in the same exchange, is right in all of them. `lir-run-known-passing.txt`
has the 33 new ones.

**Four tests still compute wrong results:** `compare`, `loop_collapse`, `multiply_runtime` and
`romdata`. Their products are 0, because the multiplier is addressed in the wrong bank (bug 2 of
slice 3s). All tests end now; before, `regress_phi_copy_flags` and `regress_y_index_range` did not.

### Where the marks go

- **The item:** `LItem::Mark(LMark)` with a list of `MarkCopy { to, from, bytes }`, by owner.
- **Written** in two places, as in Java: by `arith_selection::bin` for `inc`/`dec`, and by
  `visitor_driver::ptr_add` for the bank word of a pointer stepped in its base's place. The second
  never happens, in Java neither: `FrameLayout` lets a four-byte result conflict with all it is
  made from, so it never gets its base's place. The unit test for it makes the layout by hand. It
  found that Rust compared the two places by owner as well, which can never hold.
- **`place_colouring::analyse`** makes one group of the places of each mark. The mark reads the
  bytes as the old value's and writes them as the new one's.
- **`register_choice`:** a mark names its group like an instruction that costs nothing, and goes
  when the group takes a register. Forms of several instructions do not reach across one.
- **Dropped** (`LFunction::drop_marks`) as soon as the places have addresses, in the final code
  and in the copy the worst-case guard measures. The LIR passes, `Timing`, the weights and the
  layout never see one, and the LIR text has no form for it: printer and assembler refuse it.
  `DeadStores::between` stops at a mark because Java's does.

**The order of the groups is part of it.** Colouring gives out addresses in that order. When a
mark joins two groups, the one of the place it *writes* stays where it is and the other's position
goes. With the opposite choice the same code gives 60 of 94.
The order alone closes `loop_test_moved`, `regress_byte_dec`, `tables`, `unstored` and `x_stepped`
and corrects the addresses in `global_index_offset`, `loop_collapse`, `multiply_runtime`,
`regress_signed_compare_value` and `romdata`, which still differ for causes known before. These
are 10 of the 11 tests slice 3s listed as "places inside a frame only".

The eleventh, `string_h`, differs in its `.dbg` lines only: Java unpacks its own headers to
`/tmp/dampf-include<random>/` (`SystemHeaders`) and the path ends up in the text. The code is the
same. It cannot pass until the harness leaves that path out.

### Register choice: one cause for all ten

Candidates, gains and order are the same on both sides. Java then refuses some pairs of them in
one round that Rust takes together, and by the next round the analysis is another one.

Two candidates may share a round if their regions do not overlap. A region is a set of item
positions, and Java keeps the positions in an `IdentityHashMap` (`RegisterChoice.java:182`). But
every blank line is one shared object, `LDirective.BLANK_LINE`, so all the blank lines of a
function have one position, and two regions with a blank line in each "overlap" wherever they
are. Rust gives every item a position of its own.

With one position for all blank lines, tried on top of trial fixes of the other causes, nine of the
ten became identical: `compare_zero`, `licm_likely`, `mul_by_256`, `pair_loops`, `pointer_index`,
`register_part_of_loop`, `regress_do_conditional`, `regress_phi_copy_flags`,
`regress_y_index_range`. The register part of the tenth, `loop_bounds`, went as well. What is left
of it: `RedundantLoads` in Rust builds the load it moves into a block before without its owner, so
`HighByteZero` no longer knows that the byte is zero-extended. With the owner kept, it was
identical, too.

Java's code is not wrong for it; some plans only come a round later or not at all. Rust has to do
the same to write the same bytes, or Java changes by a decision of its own. Not fixed here.

### What the 26 that differ wait for

Trial fixes, one on top of the other, in a copy that is not part of this slice. They were counted
before the wrapped constants were merged, of 93 tests without `prototypes`:

| Trial | Identical (optimised) |
|---|---|
| this slice, constants not wrapped | 63 |
| + multiplier's bank | 68 |
| + constants wrapped | 69 |
| + old switches kept where `Widths` makes the worst case larger | 70 |
| + `HighByteZero` knows the owners | 77 |
| + one position for all blank lines | 86 |
| + owner kept by `RedundantLoads` | 87 |

The last three of the 90 compared: `regress_phi_overlap` (signed compares in the biased form, not
ported), `switch_table` (`bcc @L0 / bra` where Java has `bcs`, `BranchRelax`) and `string_h`
(above). Raw MIR comes to 89 with all of them, `string_h` the one left.

### `loop_bound` is still a stub

`Selection::loop_bound` should note how often the shift loops of `arith_selection` run at most.
The marks do not need it. Only `Timing` reads the bounds, and here only for the worst case the
register choice compares before it takes a plan for a part of a function. A function with such a
loop has no bounded worst case in Rust, so a plan that makes it worse is never undone. No test is
known to differ because of it. The loops of block copies are noted (`memory_selection` writes the
bound itself). It has to be ported before anything reports worst cases.

### Not ported, worth having

Java's `PlaceCheck` reads the marks and checks after the colouring that every read finds the value
it is meant to. It would have reported this bug in the first function that had it.
