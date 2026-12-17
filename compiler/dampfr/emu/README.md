# dampfr-emu

Rust port of dampf's SNES emulator (`compiler/dampf/src/main/java/dampf/emu`).

## Goal

Cycle-for-cycle equivalent to the Java emulator on every ROM dampf produces, so
the compiler's execution tests can run in either. Validated against the
SingleStepTests 65816 suite, as the Java emulator is (ADR-6F3CK1V6).

This port is Track B of the Java-to-Rust rewrite; the frontend (Track A) and
MIR interpreter (Track C) run independently. See `docs/roadmap.md`.

## State

Complete: every 65816 instruction, interrupts, the SNES around the CPU as far as
dampf's emulator has it (timing, H/V-IRQ, NMI, DMA, multiplication and division,
the joypads), and the sound side: the boot code's protocol, the SPC700 with all
256 opcodes cycle by cycle, its timers and I/O registers, the DSP's registers.
`dampfr` runs functions written in assembly against their C bodies in it.

Not ported is what dampf's emulator gives the desktop's sound check
(`Apu.uploadHash`, its message listener and `SoundLog`), which only
`dampf.emu.ExampleCheck` uses.

How it is checked:

- `tests/single_step.rs` runs the SingleStepTests 65816 suite at the commit in
  `single-step-suites.txt`, which the build downloads once into
  `~/.cache/dampf/single-step` (`./gradlew dampfrSingleStepSuites`, ADR-6HED5ARN):
  registers, memory and cycles of each test. A `cargo test` of its own without the
  files says so and passes; in the build a missing suite fails.
- `tests/spc700_single_step.rs` does the same for the SPC700 suite (registers,
  flags, memory and every bus cycle in order; 161,095 tests, all pass).
- The unit tests of `src/apu.rs` are those of dampf's `ApuTest`: timers, the
  boot code's registers, CONTROL, the DSP's registers and the boot ROM.
- `tests/interrupts.rs` (dampf's `InterruptTest`): the NMI, the V and H timers,
  RDNMI and TIMEUP, the I flag and the entry's 8 cycles, on hand-assembled ROMs,
  through `Snes::run_with`, which calls a hook before every instruction, and the
  bus's `scanline()` and `vblanks()`.
- `tests/multiplier.rs` (dampf's `MultiplierTest`): the multiplier's timing.
- `tests/mapping.rs`: LoROM and the save RAM.
- In dampfr-codegen, `tests/cycle_table_against_emulator.rs` and
  `tests/master_cycles_against_emulator.rs` check the compiler's cycle table and
  access model against this CPU, opcode by opcode.
- `tests/registers.rs`: the console around the CPU as programs use it: the end at
  `$21FB`, WRAM in banks `$7E`/`$7F` and its mirror, each region's speed with and
  without FastROM, the sound ports, SLHV/OPVCT/STAT78, HVBJOY against the master
  clock, the registers that are not modelled, the time of a DMA and the divider.
  Until then `dampfrEmuDiff` compared the end state of every execution test's ROM
  with dampf's emulator; it is gone.

## Layout

- `src/lib.rs` — crate root and re-exports.
- `src/bus.rs` — `Bus` trait, mirroring `dampf.emu.Bus`, and `master_cycles`
  constants from `dampf.target.MasterCycles`.
- `src/cpu.rs` — `Cpu65816`, mirroring `dampf.emu.Cpu65816`.
- `src/snes.rs` — `Snes`, mirroring `dampf.emu.Snes`: the memory map, the registers,
  the clock and what it triggers.
- `src/apu.rs` — the sound side, mirroring `dampf.emu.Apu`: the four ports, the boot code's
  protocol, the audio RAM, the timers and I/O registers, and the SPC700 run up to the CPU's clock.
- `src/spc700.rs` — `Spc700`, mirroring `dampf.emu.Spc700`, with the `SpcBus` trait.
- `src/bin/dampfr_emu.rs` — the `dampfr-emu` CLI; `dampfr-emu state <rom>...` prints how a
  ROM ends (`dampfrCoverage` runs the execution tests' ROMs through it).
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
- `compiler/dampf/src/main/java/dampf/emu/Spc700.java`, `Apu.java` — the sound side.
- SingleStepTests 65816: https://github.com/SingleStepTests/65816
- SingleStepTests SPC700: https://github.com/SingleStepTests/spc700
