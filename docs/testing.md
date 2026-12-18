# Testing

Correctness is the biggest risk: a miscompile does not crash, it makes a bubble pass through a
wall in round 37, sometimes. So every optimization is checked automatically against a reference.
The Gradle calls and their properties are in the book, [docs/book/inside/testing.md](book/inside/testing.md).

## The principle

The reference is clang on the PC (ADR-6FD2DGP0). Each test program is compiled by clang with the
undefined behaviour sanitizer (UBSan: a program with undefined behaviour fails instead of passing
by luck) and once more, optimized, for the values; dampf compiles it into two ROMs, one from the
naive code generator and one from the code generator from MIR. The naive code generator stays as
an independent reference: both ROMs must give the PC's results, and a difference between them
points to the optimization that caused it. gcc and clang give the same results for the subset
(ADR-6F0R64GD); gcc's bounds sanitizer reported indexes that a program never computes, which
clang's does not.

The program also runs on the MIR level, in the MIR interpreter (`dampf.mir.Interpreter`): once
straight after the lowering from the AST, with the verifier (`dampf.mir.Verifier`) after it, and
once after the passes, with the verifier after every pass. A wrong lowering or pass shows up
there, independent of any 65816 code. The interpreter also checks the range analysis: every
value it computes, and every parameter's value on entry to its function, must lie in its
inferred interval (`Ranges.checker`), and a `DAMPF_RANGE` hint that does not hold stops it ("a
hint does not hold"). Every hint that states a fact is also an assertion in the PC and test
builds ([hints.md](hints.md)). A load or store outside the global or frame slot its address is
based on stops it too ("an access outside its object"): C makes it undefined, and the PC build's
UBSan finds most such accesses as well.

What is compared: the dampf runtime writes to `$21FB` when the entry function returns; the
emulator, or Mesen's Lua script, then reads every global. All globals, flattened into their
scalar elements (`a[2]`, `s.x`), must have the same values on both sides. Pointers are left out
(their values are addresses), and so is constant data in ROM.

## The layers

| Layer | What it compares | Runs in | Time |
| --- | --- | --- | --- |
| Unit tests | One pass or component against expected output | JVM | Milliseconds |
| Execution tests | `compiler/dampf/src/test/resources/exec/*.c` against clang | dampf's emulator, and Mesen when there is one | Seconds |
| Random programs | Generated programs against clang | dampf's emulator | Minutes for many |
| The preprocessor | dampf's preprocessor against `clang -E`: every C file dampf compiles in the repository, and random macro programs | JVM and clang | Seconds |
| Examples | Each example's `check.txt` played on the SNES, on the desktop and on the web, a checksum per tick, and the same DSP writes sent in the same ticks ([docs/sound.md](sound.md#the-checks)) | dampf's emulator, Rachael, and Rachael in headless Chromium (Playwright) when installed; Mesen in `dev/compare_example.sh` | Five minutes, two of them the web |
| The labs | Every use of `tools/brr_lab.html` and its bytes against `superdevkit sfx`; every setting of `tools/pixel_lab.html` and its PNG against `superdevkit png`; every use of `tools/map_lab.html`, the tiles it shows, and the looks `superdevkit map` chooses for the same level ([tools/lab_test](../tools/lab_test/README.md)) | Headless Chromium (Playwright), when installed | 30 seconds |
| Timing on the examples | Every call of every example against its static bounds | dampf's emulator | 20 seconds |

**Unit tests** cover the front end (`PreprocessorTest`, `ParserTest`, `AstBuilderTest`;
`ConversionWarningTest` compiles a file of constants that do not fit their type with dampf and
gcc and compares where each warns, and `ExamplesTest` fails if an example gets that warning), MIR
passes written as MIR text (`NarrowTest`, `GvnTest`, `InlineTest`, `LicmTest`, `RangesTest`,
...), timing and budgets (`TimingTest`, `BudgetTest`), the cycle table (`Cycles65816Test`) and the
target's facts against the runtime's own copies of them (`SnesTargetTest`).
`MirTextTest` prints the MIR of every execution program and of every example, parses it back
and checks that it verifies and prints to the same text. `StrengthReduceTest` compares every
reduced multiplication and division with the original in the interpreter (all 8-bit inputs,
many constants). `CountedLoopsTest` does the same for the loop analysis: random counting
loops run in the interpreter, which checks the number of head runs and every counter's value
against what the analysis claims.

**The preprocessor** (ADR-6FD4GDN5) has three tests of its own. `PreprocessTest` has the
examples of the C standard (C99 6.10.3.5), the arithmetic of `#if`, includes, line markers and
columns, and the features the subset rejects. `OracleTest` runs every C file dampf compiles in
the repository (the test programs, the examples, `lib/snes`) through dampf's preprocessor and
`clang -E`: the same tokens, each at the same file and line. `RandomMacrosTest` does the same
with random macro programs (`RandomMacros`: macros calling macros, macro names as arguments,
self-reference, `#` and `##` with empty arguments, variadic macros, invocations over several
lines, `#if` with `defined`), 300 in every build (`-PppRandom=N`, `-PppSeed=S`); there a
token may stand at a later line than clang's, since after an invocation or a comment over
several lines clang keeps the rest of the line where it began and dampf, like gcc, puts each
token at its own line. In dampfr, `frontend/tests/oracle.rs` holds its preprocessor to clang in the
same way, on the same 178 files, and `frontend/tests/random_macros.rs` on the same random programs, from
the generator ported to Rust, 300 in every build (`DAMPFR_PP_RANDOM=N`, `DAMPFR_PP_SEED=S`).
`frontend/tests/preprocess_cases.rs` holds the cases of `frontend/fixtures/preprocess/cases.txt`
(PreprocessTest's and every error the preprocessor has), with LF and CR LF line ends, to the text or
error dampf gave, byte for byte: a record written once from dampf (ADR-6HK7SJB9).

**Execution tests** (`ExecutionTest`) are small C programs, each on one area. Each runs on the
PC, in the MIR interpreter before and after the passes, and as both ROMs in dampf's emulator;
the naive ROM also runs headless in Mesen (`--testrunner` with a Lua script) when one is
there. A third ROM from MIR is built with arbitrary block counts (`--block-counts`, a third of
the blocks "never ran") and must still give the PC's results, since a profile changes only the
order of the blocks. The ROMs from MIR also check the static timing against the emulator
([timing.md](timing.md), "Checked against the emulator").

**The guides' tests.** `StyleGuideTest` checks the speed rules of the C style guide
(`lib/C_STYLE.md`): one file per rule in `compiler/dampf/src/test/resources/style/`, two functions that compute
the same thing and a `claim:` line (`slower`, `faster`, `same` within 5 %); it checks the claim on
the timing report's worst cases, runs the program like an execution test, and compares the guide's
table of measurements (`STYLE_GUIDE=update` writes it). `LibCostTest` builds a program that calls
every function of the console API and writes their best and worst cases into the table of
`lib/README.md` (`LIB_COSTS=update`). `SnesHardwareGuideTest` checks the feature table of
`lib/SNES_HARDWARE.md` against `lib/snes` and `lib/rachael`, and `RachaelTest` that Rachael counts
the register writes she does not draw. Each fails when its document is no longer true.
`RachaelTest` also runs her renderer's tests in C (`compiler/dampf/src/test/c/rachael_test.c`, from the
game's tests of its pseudo SNES): small scenes rendered and checked pixel by pixel.

**The spelling test** (`SpellingTest`) checks that the same work, written the ways a programmer
would write it, costs the same ([archive/compiler-flaws.md](archive/compiler-flaws.md), T1).
Each file in `compiler/dampf/src/test/resources/spelling/` is a family: its functions without
parameters are its members, with an optional `setup` and `check`. The test generates a
`test_main` that runs every member (after `setup`) on the PC and on the SNES, and requires the
same globals on both and the same result and `check` from every member. Then it builds one ROM
per member, with an entry that calls it, and measures its CPU cycles in dampf's emulator: a
member costs at most the family's `tolerance` (percent) more than its cheapest member, unless a
`gap:` line names it with the step of the plan that should close it and the cause. A gap that a
change closes fails the test until its line is removed. The costs are written to
`compiler/dampf/build/reports/spelling.txt`.

**Random programs** (`RandomProgramTest`) run like the execution tests, without the block counts
and without Mesen. Four generators make programs free of undefined behaviour (the first two by
construction: divisors made odd, shift counts masked, wide arithmetic in `uint32_t`) and favour
boundary values like −32768, where sign and overflow handling go wrong:

- `RandomProgram` (version 1): global scalars, expressions, `if` and short loops; seeds 1 to 50
  in every build, always the same programs.
- `RandomLoopProgram` (version 2): what the optimizer's loop and pointer passes work on. Arrays
  of bytes, words and a struct, and a local array; counted loops with every counter type, up
  and down, steps 1 to 5, the tests `<`, `<=`, `>`, `>=` and `!=`, as `for`, `while` and `do`,
  with up to 300 rounds, constant, global and local bounds, `break` and `continue`, nested,
  pair loops; helper functions, small (inlined) and large, with pointer parameters that get
  one array or two; pointer walks and `switch`. A loop is made from the values its counter
  takes, so it always ends and its counter never wraps; an index is a counter shifted into the
  array's bounds or an expression modulo its length; calls are whole statements, so no
  result depends on the order of evaluation. 50 seeds a build, new every day
  (`LocalDate.now().toEpochDay() * 1000` onwards).
- `RandomCountingProgram` (version 3): 24 small counting loops a program, each a function called
  with several starts and bounds. Where version 2 makes a loop from the values its counter shall
  take and steps at the end of the round, here counter, start, step, test and the place of the
  step are drawn freely: steps that pass the bound, counters that wrap, two steps in a round, no
  round at all, indexes `i - 1` and `(uint8_t)(i - 1)`, structs for which 255 times the size
  passes 16 bits. The generator runs every call itself and keeps those that end and stay inside
  their arrays. Seeds 1 to 50 in every build, always the same programs.
- `RandomCopyProgram` (version 4): struct copies of 3 to 300 bytes between constant data,
  variables and locals, among byte and word code in branches and loops: what a block move
  (`MVN`) overwrites, and the width of A around it. 20 seeds in every build, always the same.

The PC's side of 25 programs is built at once (`RandomReference`, `PcReference.runAll`): one C
file with all of them, each with its number after every name, so clang starts and links twice for
25 programs and not for each. The sanitized build of a batch traps without a message. If anything
goes wrong in a batch (undefined behaviour, a program that hangs, an error of clang), its programs
are built and run one by one, with the sanitizer's messages, and the test's output says "each
alone": a batch saves time and never decides. `PcReferenceTest` holds programs with undefined
behaviour against both, and checks that every generator's programs do run in a batch.

A failure names its seed and the command that runs that program alone (`-PrandomSeed=S
-Prandom=1`); `dev/bisect_passes.sh` with that command names the pass that broke it.
In dampfr, `codegen/tests/random.rs` runs the same programs, from generators ported to Rust that
`codegen/tests/random-programs.txt` holds to dampf's, seed for seed (ADR-6HH0NE0Y), with
`DAMPFR_RANDOM=N` and `DAMPFR_RANDOM_SEED=S`; its day for the loop programs is the day in UTC.
`dev/random_soak.sh` runs 5,000 of each before a release, through that test built in release
(as many at once as the machine has cores, `JOBS=n` to change it). One find of the soak is known and counted apart: `Licm`
hoists a load of a global out of a loop body that may not run, also where the index is then
outside the array. Nothing uses the value, but the MIR interpreter reports "an access outside its
object", and on the SNES such a read can also reach a hardware register. The soak prints it as
`KNOWN` only if the pass that brings it in is `Licm`, the values are right with any number in its
place and every other check passes (`HoistedLoad`); any other access outside an object fails.
The fixed seeds of the counting programs (4 and 33 have such a load) follow the same rule.

**The examples** (`ExamplesTest`, ADR-6F60Z67N) build each example in `examples/` for the SNES
and play the input of its `check.txt` in dampf's emulator, through the kit's own main loop; where
raylib was fetched, the same input is played on the desktop (Rachael). After every tick both
compute a checksum of the game's state: the bytes the game names with `sdevkit_dbg_hash` from the
end of one `game_tick` to the end of the next (the kit names nothing itself, so each example names
its sprite table and what its next picture depends on). The lists must be the same, so dampf's code and gcc's, `lib/snes` and Rachael
computed the same game, tick for tick; the test names the first tick that differs. On the SNES
the call only writes the address and size of the memory to a port (`$21FC`), and the checker
reads it, so the check costs the game about 80 cycles a call. The emulator's run also writes the
frames per tick (`build/emu-check/frames.txt`: on average and over the slowest 60 ticks;
`ticks.txt`: the cycles of every tick), close to Mesen's but not equal: a general DMA takes its
8 master cycles a byte there, HDMA nothing. A line `budget T1 T2` in `check.txt` makes it a measured budget: the test fails when
a tick from T1 to T2 - 1 took more than a frame (Er-Tüp's covers its busiest waves). Where the
time goes, the emulator says too: `dampf.emu.ExampleProfile` plays the same input and charges the
cycles of a range of ticks to the functions of the ROM, and with the ROM's `.dbg` beside it to
its C lines, which shows where in a function, and in the functions dampf inlined, the time goes. `dev/compare_example.sh` compares Mesen's checksums with the desktop's too,
with the pictures.

**How the kit's tests build.** The tests in dampf's test folder that build a project (`ExamplesTest`,
`DesktopIsolationTest`, `StudioExamplesTest`, the checks in `dev/` and the tests built on them) run the
installed command, `build/install/superdevkit/bin/superdevkit` (`superdevkit.bat` through `cmd` on
Windows), as a user does, and read what it prints and its exit status; they never call the command's
classes, and dampf's tests do not have them on their class path. So the program under them can change
from Java to Rust while they stay as they are ([command-in-rust.md](command-in-rust.md), step 1).
`installDist` runs before them, and the installation is an input of the task. `dampf.KitCommand` makes
the calls. The SNES build of a project is made once per test run, by the first class that needs it: the
others take its ROM and its argument file `build/snes/NAME.args`, from which the compiler's tests on the
examples (`BackendOutputTest`, `ExamplesTimingTest`, `ReferenceFunctionsTest`, `MirTextTest` and others)
take dampf's options and compile in their own JVM. The command's own tests in `cli/` still test its
classes; each moves to the program, or to Rust, with its class (command-in-rust.md, "The command's tests").

A game may build with dampfr (`compiler = "dampfr"`, ADR-6HB5FPXW). `DampfrBuildTest` builds a copy of every
example through `superdevkit build snes` with dampf, then with dampfr into the same folder: the same
output, and the same files in `build/snes` (the labels in any order, the debug file but for the time
the assembly beside the ROM was written). A game with a warning and then with errors prints the same
with both. Without dampfr built (no Cargo) it skips, in CI it fails; CI runs it on Windows too.
`dev/check_release.sh` and `dev/check_release.ps1` do the same with the zip's `hello`, and start the studio
on it with `superdevkit studio`: it must serve its page and find the zip's command (ADR-6HEFQG2N).

The examples made with the studio's assets (`examples/studio`, [studio-catchme-slice.md](studio-catchme-slice.md))
are played by `StudioExamplesTest` as `ExamplesTest` plays the others, with the asset compiler
`superdevkit-game` in their build; then the plain example of the same name is played from a copy in
`build/studio-examples`, and the desktop's screenshots of the two must be the same, pixel for pixel. Without
`superdevkit-game` built (no Cargo) it skips, in CI it fails.

Where emcc runs, raylib was fetched for the web and Playwright is installed in
[tools/web_check](../tools/web_check/README.md), each example is also built for the web and its
check played in headless Chromium: the web's `main` takes `--check` like the desktop's, and
`web_check.js` hands the page the file and fetches the results, into `build/web-check`. The test
compares them with the SNES's as it compares the desktop's, so emcc's WebAssembly (32-bit
pointers and `long`) computed the same game as gcc and dampf. The check has no window: the
browser's frames and the clock that steps the game by them (ADR-6FCVAA30) are not part of it.

`PublishedDataTest` plays `dev/publish_check`, a program of the kit's tests rather than an
example, the same way on all three: the data the tick publishes for interrupt code
(`sdevkit/easy/publish.h`, ADR-6FPV1EQV), which on the SNES the kit's NMI (in the game's vertical
blank, ADR-6FS0T4WB) and an IRQ on every line of the vertical blank and the tick in turn read and
check. Its checksums name what the interrupts found, so they are the same
on the desktop and the web, which have no interrupts, only when the SNES's never found torn data.

`IrqCheckTest` plays `dev/irq_check` the same way: the game's IRQ (`sdevkit/irq.h`,
ADR-6FRX1GYC) splits the screen twice with values the tick publishes, with short ticks, long ones
and ones longer than two frames, during which the kit's NMI runs the game's vertical blank again
(ADR-6FS0T4WB). Where Mesen is (`dampf.mesen`), it also plays the ROM there (`dev/check_example.sh` with
`NOBUILD=1`) and compares the pictures with the desktop's pixel for pixel, and the web's with the
desktop's: a register the handler writes too late shows a torn row on the SNES only. And it
builds the same game without `sdevkit_irq_wait_hblank`, whose desktop check must fail on the
writes before the wait, and one whose vertical blank writes a count of its own runs, whose desktop
check must fail on what the second run of the vertical blank changes (`repeated`). Mesen's shots
show the first frame after each tick's vertical blank, not a frame the NMI repeated during an
overrun; `exec/published.c` checks that the NMI runs the vertical blank in the middle of ticks. `dev/compare_example.sh dev/irq_check` does the Mesen part by hand.

`MusicCheckTest` plays `dev/music_check` the same way: a song of Krautrecker's on its driver, two
sound effects through it, a stop, the same song again and a track the SNES does not play
([sound.md](sound.md#music), ADR-6G3HKN6P). The three `sound.txt` must be the same, with the
loads, plays and stops in the ticks the check expects; where Mesen is, `dev/compare_example.sh`
compares Mesen's too. And it runs the ROM in dampf's emulator and reads the DSP's registers after
tick 31: the song plays, DIR is its directory, and the gem's key on reached voice 6 with the
effects' first directory entry, whose samples lie where the song leaves the audio RAM free.
`KrautreckerTest` checks what the build reads from a zip and what it refuses.

`ModesPictureTest` does the Mesen part for `examples/modes`, which shows every picture mode
Rachael draws (modes 0, 2, 3 and 4, offsets per tile, direct colour, mosaic, mode 7's EXTBG, and
VRAM, CGRAM and OAM read back; ADR-6FSHCP06): where Mesen is, its eleven pictures must be the
desktop's pixel for pixel. A mode drawn wrong shows there only, since dampf's emulator draws no
picture.

**Recordings.** Every session in the desktop's window is recorded, the joypad and the checksum of
every tick; F11 saves it in the format of `check.txt` (with `mark` and `hash` lines, which the
other players skip), so a bug seen on the desktop can be played again: in the window
(`--replay`, which pauses at the marks and at the first tick whose checksum differs from the
recorded one), and on the SNES side (`dev/replay.sh` in dampf's emulator for any ROM, which can also write the ROM's checksums and sound to compare with the desktop's; `dev/replay_example.sh` for an example, also in Mesen).
When the ROM from MIR differs and the naive one does not, `dampf.emu.RomDiff good.sfc bad.sfc
recording.txt` plays both and names, tick by tick, the globals that differ (the video queues first,
which depend on speed; then the one the miscompiled code writes).
`ExamplesTest` has every example's check written as a recording too (`--record`) and requires the
same buttons and the SNES's checksum for every tick in it.

**The examples' benchmark** (`dev/bench_examples.sh`) plays every example's `check.txt` and
measures the work of each tick: its master cycles without the main loop's waiting, so an example
that does the same work every tick (Mandelbrot) shows a faster compiler as less work, not as
fewer frames. The work includes the DMAs the game starts, at 8 master cycles a byte (since
2026-11-25; before, a DMA took no time in the emulator, and the kit's copy of the whole sprite
table in every vertical blank went uncounted). Its table has one line an example (on average, in the busiest 60 ticks, the share
of dampf's runtime), and with `BASELINE=` the ratio to an earlier table and their geometric
mean: an optimization or a tuned parameter is judged on all examples, not on one program. On
2026-11-20, before the runtime used the CPU's multiplier, the naive code generator did three
times the work on the geometric mean, between 1.3 times (Mandelbrot, whose time was the
runtime's multiplication) and 6.4 times (Er-Tüp).
A game outside the repository measures itself the same way: `dampf.emu.ExampleBench rom.sfc
rom.lbl recording.txt`, from any folder (it finds the kit's `lib/snes/snes.c` through the debug file). With a fourth argument, `work.txt`, it also writes the work of every tick, one line `tick cycles` each.

**The static timing on the examples** (`ExamplesTimingTest`) runs every example for 3,000 frames
without input in dampf's emulator (the titles' demos, Mandelbrot computing, Schach playing) and
measures every call of every function, from its first instruction to the instruction after the
JSL that called it: each must lie within the function's static bounds ([timing.md](timing.md)).

**The reference functions** (`ReferenceFunctionsTest`): an example with hand-written functions in
`reference/` is built with the code generator from MIR and them in place of the compiled ones
(`--replace`), which runs each against its C body (the check of `DAMPF_ASM`, [hints.md](hints.md));
then it plays its `check.txt`, and every tick's checksum must be the normal build's. The test
prints each function's cycles per call, by hand and by dampf.

**Functions written in assembly** (`DAMPF_ASM`): the execution test `asm_functions.c` (with
`asm/asm_functions.s`) calls them with 8-, 16- and 32-bit and pointer parameters, from a loop, in
both code generators, and its timing check measures their calls against their bounds;
`AsmFunctionTest` checks the analysis (cycles, locals, and each thing it rejects) and
`AsmDeclarationTest` the declaration, the timing report and the check against the C body
(a wrong result, a wrong write to memory, a bound comment set too low).

Until 2026-11-19 a copy of Blubber Blasen's code was a layer of its own: its benchmark of 3,610
ticks against a PC build, its recorded games played on both sides and through the platform layer
in Mesen, the static timing checked on every call of the benchmark. The examples took those jobs
over when it left ([ADR-6F60Z819](adr/6F60Z819-the-examples-replace-blubber-blasen-s-snapshot-as.md)).

## Supporting pieces

- **dampf's emulator** (`dampf.emu`: 65816 CPU, LoROM, WRAM, the SPC700's boot protocol, the SPC700 itself with its timers and I/O registers, the time a DMA takes but not what it copies, no graphics or sound output) runs the
  execution and random-program tests and the examples inside the JVM, and counts master cycles with the memory speeds of the SNES (WRAM and SlowROM 8, I/O 6,
  internal cycles 6, DRAM refresh 40 per scanline). Of the picture it has the timing the kit's
  main loop polls: the line counter, the vertical blank flag, the automatic joypad read and the
  joypads. It has the interrupts too: the NMI at the vertical blank and the H/V timer IRQ
  (`NMITIMEN`, `HTIME`, `VTIME`, `RDNMI`, `TIMEUP`; `InterruptTest`), with the cycles spent inside
  interrupts counted apart, so the timing checks can leave them out. It is validated
  - against the SingleStepTests 65816 suite (github.com/SingleStepTests/65816,
    `CpuSingleStepTest`, `-PcpuTests`): native mode, all 256 opcodes, about 300 random tests
    each (76,059 in all); registers, flags, memory, CPU cycles and the number of memory accesses
    match. Emulation mode is only modelled as far as the start-up needs it;
  - against the SingleStepTests SPC700 suite (github.com/SingleStepTests/spc700,
    `Spc700SingleStepTest`, the same `-PcpuTests`): all 256 opcodes, 300 tests each by default,
    and with `-PcpuTests=1000` every test in the first 200 KB of each opcode's file (161,095 in
    all); registers, flags, memory and every bus cycle in order (read, write or idle, with its
    address) match. The boot ROM stays behaviour, since its code is Nintendo's. Rachael's SPC700
    (`lib/rachael/spc700.c`, a port in C for the desktop, ADR-6G3QXFJ0) passes the same suite
    (`RachaelSpc700Test` with `-PcpuTests`, 161,095 of 161,095), and in every build runs 200 random
    states per opcode as dampf's does, the registers, the memory and every bus cycle the same
    (51,200 tests; a half carry broken on purpose fails 26 opcodes); her APU (`apu.c`) runs small
    programs for the timers, the DSP's registers, the ports and the boot ROM's area;
  - Rachael's S-DSP (`lib/rachael/dsp.c`, a port of ares's) against blargg's accurate SPC_DSP
    (snes_spc 0.9.0, fetched and built by the test, `RachaelDspTest` with `-PdspTests`): 200
    random scenarios of 3,000 samples, random audio RAM and every register, writes at random
    steps of a sample, every sample the same; every build checks the hashes of 20 of them
    (`compiler/dampf/src/test/resources/rachael/dsp-scenarios.txt`, written by `-PdspTests=update`);
  - Krautrecker's driver on Rachael against Mesen (`RachaelDriverTest`, every build): the song
    of `examples/music`, started through `lib/rachael/sfx.c` as a game starts it (the driver
    uploaded, the song loaded with its LOAD and played with PLAY, all through the ports), makes
    the same 15,189 DSP writes in 3,112 ticks of the driver as Mesen did, each in the same tick,
    the loop back included; a write changed on purpose fails it, named. Mesen's writes are a
    recording (`compiler/dampf/src/test/resources/rachael/sprite_run-mesen.txt`), which
    `dev/record_mesen_dsp.sh` makes from the song's export with its `.spc` (`dev/mesen_dsp.lua`:
    Mesen calls the script on the SPC700's writes only when it plays a `.spc`, not in a ROM);
  - against Mesen on Blubber Blasen's benchmark, while it was here: the same checksums on all
    3,610 ticks, and the same master cycles per tick within a few cycles out of millions
    (`dampf bench`); and on every example's check, the same checksums every tick; and on
    `exec/interrupts.c`, whose handlers check the line they run on, the same lines in both (Mesen
    showed that a write of `VTIME` that makes the current line its own fires the IRQ at once).
- **GitHub Actions** (`.github/workflows/build.yml`) runs `./gradlew build` for every pull
  request (ADR-6FB9QJ3R), with JDK 25 on Ubuntu, the
  runner's cc (the desktop library's tests), clang, python3 and node, and Ubuntu's cc65 (ca65 and ld65 for `BackendOutputTest`). Mesen, raylib, Emscripten and Playwright are not there: the execution
  tests run in dampf's emulator only, `ExamplesTest` plays the SNES only, and `DesktopIsolationTest`, the symbol check of WebAssembly
  objects (`ProjectTest`) and the labs' browser tests skip. A second job runs on Windows (ADR-6HBAH9FZ):
  dampfr's path tests, whose Windows rules the Linux build checks too but here as the host's, and
  `DampfrBuildTest`, every example with both compilers. A pull request is merged only when this build passes.
- **Parallel test JVMs.** The compiler's test classes run in several JVMs at once, one per core
  and at most 4 (`maxParallelForks`; `-PtestForks=n` sets the number, 1 runs them one after
  the other). So a test class that writes files writes them where no other class does: into
  its `@TempDir`, or into a folder of its own (`build/backend-output`, an example's
  `build/timing/` and `build/reference/`). The one exception is what the command writes into a
  project's `build/`, which several classes build: `KitCommand` holds a lock on the project's
  `build/.kit-command.lock` while the command runs, across the JVMs, and builds a project for the
  SNES once per run (Gradle names the run in `SUPERDEVKIT_TEST_RUN`; a test started without
  Gradle builds once per JVM). The conversions into `build/gen/` still replace each file
  atomically (`superdevkit.AtomicWrite`), so a class compiling from it never reads a file half
  written.
- **Mesen** (MesenCE in `.mesen/`, from `dev/fetch_mesen.sh`, or `-Pmesen=<path>`) runs the execution
  tests, the examples in `dev/compare_example.sh`, `dev/irq_check` in `IrqCheckTest` and
  `examples/modes` in `ModesPictureTest`; the random
  programs run in dampf's emulator only.
- **Cycle table:** `CycleTableAgainstEmulatorTest` checks the cost model
  (`dampf.target.Cycles65816`) against the emulator for every opcode in dampf's processor state;
  `Cycles65816Test` spot-checks it against the W65C816S data sheet.
- **The pass limit** (`dampf.util.PassLimit`, as LLVM's `-opt-bisect-limit`): `dampf build
  --opt-limit n`, `-PoptLimit=n` for the tests, or `DAMPF_OPT_LIMIT=n`, stops the MIR and LIR
  passes after n applications that changed something (one pass on one function; inlining one
  call; one place put in a register; two places coalesced; the passes on the whole module once). `dev/bisect_passes.sh <command>` runs a check
  command with smaller and smaller limits and names the application that breaks a program, for
  example `dev/bisect_passes.sh ./gradlew -q :dampf:test --tests dampf.exec.ExecutionTest
  -Pexec=loops` (`-Pexec` runs one execution program). Selection and its decisions are not
  counted. With a limit, the tests' emulator allows 6,000 frames (code without the passes is up to
  ten times slower) and a budget the timing cannot guarantee is a warning. `PassLimitTest` checks
  the counting; the execution tests pass with any limit.
- **Mutation checks:** deliberately broken code generation must make tests fail. When one did
  not (a 32-bit arithmetic shift whose high bits no test observed), a test was added.
- **Smaller tests:** `MappingTest` (where the cartridge's ROM appears, LoROM and HiROM; dampfr's
  `emu/tests/mapping.rs` has its LoROM and save RAM cases, since dampfr-emu maps only LoROM, ADR-6HBXCFGN);
  `ConstAddressTest` (pointers made from numbers, `REG8(0x210B + i)`, cannot run on the PC, so
  it runs them in dampf's emulator on WRAM addresses and compares with what C says).
- **`BackendOutputTest`** freezes the back end's output: a hash of the assembly and the static
  timing of every execution test, 20 random programs and every example (Er-Tüp also with its
  hand-written reference functions), with both code generators. A step that only moves code must keep every
  hash; one that changes code records new ones (`-PbackendOutput=update`, which also keeps a copy
  of the assembly in `build/backend-output-ref/` for diffing) together with the examples'
  benchmark (`dev/bench_examples.sh`) in [optimizations-log.md](optimizations-log.md), and never in the same step as a move (ADR
  [ADR-6F3CJR10](adr/6F3CJR10-a-refactoring-step-may-cost-about-1-speed-if-the.md)). It also reads every assembly file back as LIR
  (the same text again, and the LIR verifier passes), and builds every ROM with ca65 and ld65 and
  with dampf's own assembler and linker: the images must be the same byte for byte, the label
  files must name the same addresses, and the debug files must say the same (`DbgMeaning`: the
  bytes of every line, symbols, segments, scopes, C symbols). Beside the hashes it keeps the
  static worst case of every function of every example and of every spelling member
  (`compiler/dampf/src/test/resources/cost-baseline.txt`, written by the same update): a hash says the
  code changed, the diff of that file says which functions got slower.
- **`LirTest`**: blocks, printer, parser and verifier of LIR on small hand-written pieces;
  **`PlaceCheckTest`** the check of the frame places (no read of a byte not written, no write
  over another value's live byte) that runs in every compile.
- **`BookSourcesTest`** checks the bookkeeping of the generated book pages: the lock, the
  specs' sources, the pages' markers. Whether the pages are current is `./gradlew checkBook`,
  run before a release and not part of `build` (ADR-6F60ZB4N).
- **Coverage and static analysis**, not part of `./gradlew build`: JaCoCo coverage
  (`-Pcoverage`, off by default because it slows the emulator), PMD (findings do not fail the
  build) and CPD for copied code.
- **dampfr's own checks**, part of `./gradlew build` next to the `dampfr...Diff` tasks (all of them in
  `compiler/dampfr/gates.gradle.kts`): `dampfrTest` runs
  its unit tests with the checks of a debug build, where Rust checks every calculation for an
  overflow, but optimized a little (`opt-level = 1`, four times faster; `compiler/dampfr/Cargo.toml`) (with
  dampfr's emulator against the SingleStepTests suites of the 65816 and the SPC700, which
  `dampfrSingleStepSuites` downloads once, about 100 MB, at the commits in
  `compiler/dampfr/emu/single-step-suites.txt` into `~/.cache/dampf/single-step`, and CI keeps in its cache,
  ADR-6HED5ARN; the tests that run programs share `codegen/tests/runner`, whose PC side builds a program with
  clang as the PC reference does, with UBSan at -O0 and for the values at -O1, many programs in one batch, and
  whose SNES side builds it with `dampfr build` and runs it in dampfr-emu; `codegen/tests/exec.rs` holds every
  execution test's globals on the SNES and in dampfr-mir's interpreter, before and after the passes, to the
  PC's, with dampfr's only code generator, ADR-6HFM8VQA, no access outside its object and every value of the
  optimised run in the range the analysis gives it, ADR-6HGKHPAH, and
  every call measured in the emulator to its static bounds and DAMPF_BUDGET, and with `runner/interrupts.rs`
  no interrupt may touch what the main code holds), and
  `dampfrClippy` lets no warning of clippy through; `dampfrOwnCoverage` fails when the share of a crate's
  lines that these unit tests run, without the programs of the `dampfr...Diff` tasks, falls below its floor
  in `compiler/dampfr/coverage-floors.txt` (ADR-6HBRXJ9A; it needs `llvm-profdata` and `llvm-cov`, which CI
  installs with rustup's `llvm-tools`). Where those are there, the tests run once for both: `dampfrTest` runs
  them with counters and unoptimized (the profile `coverage`: optimized, which lines count as run depends on
  how the code is split and inlined), and `dampfrOwnCoverage` reads the counts. It counts no test code: the files of the tests, `tests.rs` and
  `tests/`, are left out, and `dampfrTestsApart` fails when a test module in `src` is a block inside its source
  file instead of a `tests.rs` of its own (ADR-6HDA8QTS). `dampfrVersion` checks that dampfr's version in
  `compiler/dampfr/Cargo.toml` is the one of `build.gradle.kts`. The rules and the ones switched off are in
  `compiler/dampfr/Cargo.toml` (`unsafe` is forbidden), the Rust version CI uses in
  `compiler/dampfr/rust-toolchain.toml`. Without Cargo all tasks of dampfr are skipped; in CI that is an
  error.
- **Reports on dampfr**, run by hand: `./gradlew dampfrCoverage` (which lines the unit tests and the
  programs of the `dampfr...Diff` tasks run) and
  `./gradlew dampfrCpd` (copied code; it names the files PMD cannot read), and `./gradlew dampfrMutants`
  (mutation testing with cargo-mutants, ADR-6H9CK2D1: which small changes of dampfr's code neither the unit
  tests nor the comparison of 30 programs with dampf notice; the lines changed since `origin/develop`, or
  `-PmutantsCrate=dampfr-mir`, or `-PmutantsFile=mir/src/passes/licm.rs`). All write to `build/reports/`.
- **Reference assembly benchmarks:** hand-written versions of the examples' functions as the
  yardstick ([optimizations.md](optimizations.md), [reference/README.md](../reference/README.md)):
  Er-Tüp's `random16` and `sine`, linked with `--replace` into the build from MIR.
- **Performance tracking** per commit is planned; today the numbers are written down by hand in
  [optimizations.md](optimizations.md).

## What the IR levels bring for testing

Every IR level ([architecture.md](architecture.md)) is to have a text format that parses back
(pass tests as IR text in, IR text out, like LLVM's), a verifier run after every pass, and, for
HIR and MIR, an interpreter, so a wrong result can be pinned to the lowering between two levels.
MIR has all three; LIR has the text format and the verifier (`LVerifier`, after every code
generation: labels, branch targets, known opcodes, the accumulator width on every path) and the
place check (`PlaceCheck`: whether every place is written before it is read, before the choice
of registers, which could hide such a read in a transfer from an unset register, and the whole
check after the places are assigned); its
meaning is checked by running the code. HIR is not built; its interpreter would be a second
definition of what the program means, next to the PC's compiler.

## When something hangs

A test must fail, not wait forever. Every program test (execution tests, random programs, the
MIR round trips) runs under a hard time limit (`assertTimeoutPreemptively`: 3, 2 and 2 minutes
per program), because
JUnit's default timeouts do not cover dynamic tests. External programs (the C compilers, the PC builds,
and ca65 and ld65 where the tests use them) run through `dampf.util.Processes` with a time limit and are killed when it runs
out. The emulator stops after 600 frames in the execution tests and 2,000 in the random programs
(6,000 with a pass limit), after a limit per example in its
checks, and after 200,000 frames in `dampf bench`; the MIR interpreter counts its steps. The Gradle test task has an
overall limit of 2 hours as a last resort. A program that loops forever fails in about a minute
with "did not finish within 60 s and was stopped (does it hang?)".
