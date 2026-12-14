# dampfr-emu

Rust port of dampf's SNES emulator (`compiler/dampf/src/main/java/dampf/emu`).

## Goal

Cycle-for-cycle equivalent to the Java emulator on every ROM dampf produces, so
the compiler's execution tests can run in either. Validated against the
SingleStepTests 65816 suite, as the Java emulator is (ADR-6F3CK1V6).

This port is Track B of the Java-to-Rust rewrite; the frontend (Track A) and
MIR interpreter (Track C) run independently. See `docs/roadmap.md`.

## State

Complete except for the sound processor: every 65816 instruction, interrupts, and
the SNES around the CPU as far as dampf's emulator has it (timing, H/V-IRQ, NMI,
DMA, multiplication and division, the joypads). `dampfr` runs functions
written in assembly against their C bodies in it.

The SPC700 is missing. `src/apu.rs` answers a program's upload to it as its boot
code does; a program that starts code there stops with `Stop::SoundProcessor`.

How it is checked:

- `tests/single_step.rs` runs the SingleStepTests files that dampf's own test has
  downloaded to `~/.cache/dampf/65816-tests` (registers, memory and cycles of each
  test); without them it says so and passes.
- `./gradlew dampfrEmuDiff` runs dampf's ROMs of all execution tests in both
  emulators and compares clock, cycles, accesses, interrupts, registers and RAM.

## Layout

- `src/lib.rs` — crate root and re-exports.
- `src/bus.rs` — `Bus` trait, mirroring `dampf.emu.Bus`, and `master_cycles`
  constants from `dampf.target.MasterCycles`.
- `src/cpu.rs` — `Cpu65816`, mirroring `dampf.emu.Cpu65816`.
- `src/snes.rs` — `Snes`, mirroring `dampf.emu.Snes`: the memory map, the registers,
  the clock and what it triggers.
- `src/apu.rs` — the four ports to the sound processor and its boot code's protocol.
- `src/bin/dampfr_emu.rs` — the `dampfr-emu` CLI; `dampfr-emu state <rom>...` prints how a
  ROM ends, `java-side/EmuState.java` does the same in dampf's emulator.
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
./gradlew dampfrEmulatorTest
```

## Reference

- `compiler/dampf/src/main/java/dampf/emu/Cpu65816.java` — the authoritative CPU.
- `compiler/dampf/src/main/java/dampf/emu/Bus.java` — the Bus interface.
- `compiler/dampf/src/main/java/dampf/target/MasterCycles.java` — speed tables.
- SingleStepTests 65816: https://github.com/SingleStepTests/65816
