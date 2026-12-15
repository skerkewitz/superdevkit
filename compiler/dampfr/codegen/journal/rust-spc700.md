# rust-spc700: the sound processor in dampfr-emu

## The gap

`dampfr-emu` had the SPC700's boot code and nothing after its jump, so the check of an assembly function
against its C body (`src/asm_check/`) stopped where a function started the sound processor: "not ported",
exit 2. It was the last thing dampfr did not compile as dampf does.

## What was ported

| dampf | dampfr-emu |
|---|---|
| `dampf.emu.Spc700` | `src/spc700.rs`: all 256 opcodes, every bus cycle in Java's order, `SpcBus` for the bus |
| `dampf.emu.Apu` | `src/apu.rs`: the boot code, the audio RAM, CONTROL, the timers, the DSP's registers, the ports, the catch-up to the CPU's master clock |

Not ported: `Apu.uploadHash`, the message listener and `SoundLog`. Only `ExampleCheck` uses them, the desktop's
sound check, which dampfr does not have.

Java throws an `IllegalStateException` where the SPC700 reads the boot ROM, whose code is not in the kit; Rust
panics with the same message. Neither catches it: a driver that does so is a fault of the program that the kit
cannot emulate, in both compilers alike.

The SPC700 keeps its state from one call of the check to the next, as in Java: `Check` keeps one `Snes`, and
the master clock goes on. So the C body's first call starts a driver, and the assembly finds it running.

## How it is checked

| Compared | Result |
|---|---|
| SingleStepTests SPC700, `~/.cache/dampf/spc700-tests` (`tests/spc700_single_step.rs`) | 161,095 tests, all pass, with every bus cycle; a carry of CMP changed on purpose fails 18 opcodes |
| dampf's `ApuTest`, and the programs of `RachaelSpc700Test` that apply to dampf's APU (the DSP's registers) | the unit tests of `src/apu.rs` |
| `fixtures/rom/asm_sound.c`, an assembly function that uploads a driver and talks to it | dampfr before: `skip: the check of the assembly of 'spc_answer' against its C body: they start the SPC700`, exit 2. Now: the same ROM and timing report as dampf |
| the same fixture with its assembly made to return a wrong answer | both compilers: `the assembly does not compute what the C body of 'spc_answer' computes: for v = 0 ($00), the C body returns 166 ($A6), the assembly 167 ($A7)` |
| `dampfrEmuDiff`, now with the audio RAM in the state | the fixture ends in the same state in both emulators, audio RAM included |

`RachaelSpc700Test`'s comparison on random states compares Rachael's C with dampf's Java; the suite above
covers what it would add for dampfr.

## Why the test program is a fixture

No execution test, program or example started the sound processor in an assembly function, so no gate skipped
for this reason before; the fixture is the first such program. It is not an execution test: the MIR
interpreter of `ExecutionTest` reads 0 from every I/O register, so its wait for the driver never ends, and
only programs with interrupt handlers skip the interpreter.
