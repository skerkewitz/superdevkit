# rust-emu

Rust port of dampf's SNES emulator (`compiler/src/main/java/dampf/emu`).

## Goal

Cycle-for-cycle equivalent to the Java emulator on every ROM dampf produces, so
the compiler's execution tests can run in either. Validated against the
SingleStepTests 65816/SPC700 suites, as the Java emulator is (ADR-6F3CK1V6).

This port is Track B of the Java-to-Rust rewrite; the frontend (Track A) and
MIR interpreter (Track C) run independently. See `docs/roadmap.md`.

## State

Vertical slice 1: bus plumbing, CPU state, and about twenty opcodes needed to
boot a trivial ROM (XCE, REP/SEP, flag clears/sets, LDA/LDX/LDY immediate, STA
abs, STZ abs, STP, BRA, JMP abs, INC/DEC X and Y, NOP).

Opcode coverage, SingleStepTests and the cycle-match diff against the Java
emulator grow in later slices.

## Layout

- `src/lib.rs` — crate root and re-exports.
- `src/bus.rs` — `Bus` trait, mirroring `dampf.emu.Bus`, and `master_cycles`
  constants from `dampf.target.MasterCycles`.
- `src/cpu.rs` — `Cpu65816`, mirroring `dampf.emu.Cpu65816`.
- `src/bin/rust_emu.rs` — the `rust-emu` CLI.
- `tests/` — integration tests.

Files mirror the Java structure so a side-by-side read of `Cpu65816.java` and
`cpu.rs` lines up. Cycle updates and flag writes stay in the same order as
Java; Mesen-style cycle accuracy depends on it.

## Build

```
cargo build
cargo test
```

Or from the repo root:

```
./gradlew :rust-emu:build
```

## Reference

- `compiler/src/main/java/dampf/emu/Cpu65816.java` — the authoritative CPU.
- `compiler/src/main/java/dampf/emu/Bus.java` — the Bus interface.
- `compiler/src/main/java/dampf/target/MasterCycles.java` — speed tables.
- SingleStepTests 65816: https://github.com/SingleStepTests/65816
