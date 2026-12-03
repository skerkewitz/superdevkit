# Glossary

Terms the book uses, in alphabetical order. A page explains a term in a few words where it
first needs it and links here for the rest.

## 8-bit and 16-bit mode

The 65816 runs its accumulator and its index registers either 8 or 16 bits wide. The width is
processor state, set with `REP` and `SEP`, not part of the instruction: the same `LDA` loads one
byte or two depending on the [`M` flag](#m-and-x-flags). A compiler for the 65816 has to know
the mode at every instruction, and switching it costs cycles.

## Args file

A file of command-line arguments that dampf reads when the command line names it with `@`:
`dampf build @game.args`. A relative path in it is taken from the file's folder.
`superdevkit build snes` writes one for every game, `build/snes/<name>.args`, with what it
compiled and with absolute paths, so dampf's other commands can be run on the same files from
any folder. See [Command line](/reference/command-line).

## AST

Abstract syntax tree: the program as a tree of declarations, statements and expressions, built
from the parse. dampf's AST is typed and covers the whole program; the naive code generator
works directly on it, the optimizer lowers it to [MIR](#mir) first.

## Backdrop

The colour the SNES shows where no background layer and no sprite draws a pixel: colour 0 of
[CGRAM](#cgram).

## Bank

A 64 KB block of the 65816's 16 MB address space, numbered by the top byte of a 24-bit address:
`$7E` is the first bank of the SNES work RAM. An object never crosses a bank boundary in a ROM
built by dampf.

## Blubber Blasen

The game dampf was developed for, and its first user. Its game logic is C that also builds and is
tested on the PC. Until 2026-11-19 a copy of its code was dampf's main test case and benchmark;
since then the dev kit's examples are.

## ca65 and ld65

The assembler and linker of the cc65 suite. dampf writes its assembly in ca65's syntax and
assembles and links it with its own assembler and linker; with `--assembler ca65` it uses ca65
and ld65 instead, which give the same ROM. The debug file Mesen reads is in ld65's format.

## Calypsi

Another C compiler for the 65816. dampf was measured against it until 2026-11-19; the kit no
longer uses or measures it.

## CGRAM

The SNES's colour memory: 256 colours of 15 bits (5 bits each of blue, green and red, written
BGR 5:5:5), 512 bytes. Background layers and sprites take their colours from it in palettes of
16 or 4 colours. Like [VRAM](#vram) it is written only in the [vertical blank](#vertical-blank)
or with the screen off.

## Code generator from MIR

dampf's main code generator (`--backend mir`, the default): it translates optimized
[MIR](#mir) into 65816 assembly. Compare the [naive code generator](#naive-code-generator).

## Console API

The functions, types and constants a game calls to reach the console, declared in the kit's
`sdevkit/snes.h` (every name starts with `sdevkit_` or `SDEVKIT_`). On the SNES `lib/snes`
implements them, on the desktop and the web [Rachael](#rachael); a game calls nothing else. See
[The console API](/reference/console-api).

## CPU partner

The computer-controlled second player of Blubber Blasen. It plans by simulating moves ahead
every tick, which made *play with the CPU partner* the hardest part of the game's benchmark.

## DBR

Data bank register: the [bank](#bank) the 65816 uses for 16-bit data addresses. dampf keeps it
at `$7E`, where all RAM objects live.

## Dev kit

superdevkit, a development kit for SNES games: dampf as its compiler, a library with the console
API for the SNES and, through [Rachael](#rachael), for the desktop and the web, the
`superdevkit` command that builds a game for each [target](#target), and tools, all in
superdevkit's repository. Its library for the SNES is the [platform layer](#platform-layer) in
`lib/snes`.

## Direct page

A 256-byte window of bank 0 that the 65816 reaches with one-byte addresses, faster and shorter
than full addresses. Its position is set by the `D` register. dampf places the frames of
functions there.

## DMA

Direct memory access: the SNES copies bytes from memory into [VRAM](#vram), [CGRAM](#cgram) or
[OAM](#oam) without the CPU, at 8 [master clocks](#master-clock) a byte. A vertical blank has
room for about 6,300 bytes of it. The console API's `sdevkit_dma` and copies such as
`sdevkit_vram_copy` use it.

## Emscripten

The C compiler for the browser: its `emcc` turns C into WebAssembly, the code a browser runs, and
writes the page that loads it. `superdevkit build web` uses it. See [The web](/guide/the-web).

## Entry function

The C function the [runtime](#runtime) calls after start-up, `main` unless `--entry` names
another. It is `void name(void)`, or `int main(void)`, whose result is ignored.

## FastROM and SlowROM

The two speeds at which the SNES reads a cartridge's ROM. FastROM reads banks `$80` and up at
3.58 MHz, SlowROM at 2.68 MHz. dampf builds FastROM by default; `--slowrom` builds for a SlowROM
cartridge.

## Frame

One picture on the screen; the SNES shows 60 a second (NTSC). The speed of game code is given in
frames per [tick](#tick). Also, on the code side, the memory a function's locals and parameters
occupy; the book says *frame of a function* for that.

## Front end

The part of dampf that reads C: it preprocesses a file with its own preprocessor, parses it, checks it
against the [subset](#subset) and reports what is outside it. `dampf check` runs only the front
end. A [hint](#hint) becomes a built-in there, a name only the front end knows.

## HDMA

DMA during the picture: at the start of each line, a channel writes a few bytes from a table
into a [PPU](#ppu) register, so a scroll value or a colour can change from line to line (a wave,
a gradient). The kit's `sdevkit_hdma_set` and `sdevkit_hdma_enable` set it up.

## Hint

A macro from dampf's header `<dampf.h>` that tells dampf something it cannot infer, such as a
value range (`DAMPF_RANGE`), a cycle budget (`DAMPF_BUDGET`) or hand-written assembly in place of
a function's body (`DAMPF_ASM`). In the PC build a hint is a checked assertion or nothing. Three
hints are built; see [Hints](/reference/hints).

## Intrinsic

A function that gives C code access to SNES hardware, such as the hardware multiplier or DMA, and
is a plain function in the PC build. dampf has none, and none are planned: dampf uses the
hardware multiplier itself, and the console API reaches DMA and the registers.

## Joypad

The SNES's controller: a cross, A, B, X, Y, L, R, Start and Select. A game gets the state of each
joypad once a [tick](#tick) as 16 bits, one per button (`SDEVKIT_KEY_*`); on the desktop the
keyboard and a gamepad stand in for joypad 1.

## Krautrecker

A tracker for SNES music, a project of its own beside the dev kit, with the sound driver that
plays its songs on the SNES's sound CPU. A song exported from it for the SNES is a zip, which a
game lists as a track of music; the SNES plays it on Krautrecker's driver, and the desktop and
the web on the same driver in [Rachael](#rachael).

## LIR

dampf's low-level intermediate representation: each function as basic blocks of real 65816
instructions, each knowing the accumulator width it runs in. Its text is the assembly file dampf
writes. Its [passes](#pass) remove loads and stores that are not needed and choose the short
form of branches.

## M and X flags

The two bits of the 65816's processor status that set [8-bit or 16-bit mode](#_8-bit-and-16-bit-mode):
`M` for the accumulator and memory accesses, `X` for the index registers X and Y.

## Master clock

The SNES's base clock. A CPU cycle takes several master clocks, more for slow memory, so the
exact cost of code is counted in master clocks: one NTSC [frame](#frame) is 357,368 of them.
dampf's timing report, the cycles in its assembly and its benchmark count master clocks.

## Mesen

MesenCE (the continuation of Mesen 2), the SNES emulator and debugger dampf's ROMs are run and
debugged in. It reads the debug
file (in ld65's format) and shows the C source while stepping. dampf also has an emulator of its
own for the tests.

## MIR

dampf's middle-level intermediate representation: each function as a graph of basic blocks of
simple instructions in [SSA](#ssa) form. The optimizer's [passes](#pass) work on MIR; `dampf mir`
prints it.

## Naive code generator

The first code generator of dampf (`--backend naive`): it translates the [AST](#ast) directly,
doing almost everything in 32-bit `int` as C's promotions say. It stays as an independent
reference that the tests compare the [code generator from MIR](#code-generator-from-mir) with.

## OAM

The SNES's sprite table: position, tile, palette, priority and size of 128 sprites, 544 bytes. A
game keeps its own copy in RAM (or the sprite list of the optional layers) and copies it into OAM
in the [vertical blank](#vertical-blank) with `sdevkit_oam_copy`; the kit copies nothing itself.

## Pass

One step of the optimizer that reads [MIR](#mir) and writes better MIR, such as narrowing values
to 8 or 16 bits or removing a repeated computation.

## PC build

The same C source compiled for an x86-64 PC (by gcc or clang; the kit's tests use clang). It is
the reference: what dampf's code computes on the SNES must match it bit for bit.

## Platform layer

The C code that implements a game's console API on the real SNES: setting up the hardware, the
main loop and waiting for the [vertical blank](#vertical-blank). dampf compiles it together with
the game. The dev kit's is `lib/snes`, for the console API `sdevkit/snes.h` (the hardware at
once: registers, DMA and HDMA) and the main loop. A game calls nothing but the console API; on
the desktop and the web [Rachael](#rachael) implements the same API.

## Pointer compression

Replacing a pointer by a 16-bit offset into the one object it always points into, where dampf
can see that every value of the pointer points into the same object. Accesses through it then
index the object with the X register instead of going through a full address.

## PPU

The SNES's picture processing unit: it draws each picture line by line from [VRAM](#vram),
[CGRAM](#cgram), [OAM](#oam) and its registers (`$2100` to `$213F`), which a game sets through the
console API.

## Project file

`superdevkit.toml`, the file that makes a folder a game for the kit: its name, the version of
superdevkit it needs, its sources and include folders, its save RAM, and the pictures and sounds
the build converts. See [The superdevkit command](/reference/superdevkit#the-project-file).

## PVSnesLib

An SDK for SNES programming with the 816-tcc C compiler. Blubber Blasen uses its platform calls;
the benchmark stubs them out.

## Rachael

The SNES rebuilt in portable C, in the dev kit's `lib/rachael`: video memory, registers, DMA and
HDMA, and a renderer that draws the picture line by line as the PPU does. It runs no 65816 code:
the game is compiled for the PC and calls the same console API, and gives the same picture as on
the SNES, pixel for pixel. Rachael is the same on every PC target; what a target adds (the
window, the input, the frame rhythm) is its frontend: `lib/desktop`, and in the browser
`lib/desktop` with `lib/web`. The desktop and the web builds run on it. It is to the SNES what Winelib is to Windows: the
game's source is compiled against an implementation of its API on the PC, and the game's code
is not emulated, so it runs at the PC's speed, not the console's. Only the sound CPU is: Rachael
has an SPC700 and an S-DSP of her own, which run [Krautrecker](#krautrecker)'s driver for a
song as the SNES does. Named after the replicant of Blade
Runner who can hardly be told from the real thing.

## Runtime

The start-up code dampf links into every ROM: it sets up the processor and memory, calls the
[entry function](#entry-function), and writes to `$21FB` when it returns.

## SSA

Static single assignment: each value is assigned exactly once. Where control flow joins and a
variable may come from more than one place, a *φ* (phi) picks the value of the path taken.
SSA makes it simple for a pass to see where a value comes from.

## Subset

The part of C that dampf accepts. Anything outside it is rejected with a message; see
[The C subset](/reference/c-subset).

## Superdevkit home

The folder superdevkit is installed in: `bin/superdevkit` and `bin/dampf`, the kit's library
(`lib/`), the tools, the examples and this book (`docs/`). A game lives in a folder of its own,
and its [project file](#project-file) names the version of the kit it needs; the
`superdevkit` command it runs is the home's. See [Getting started](/guide/getting-started).

## Target

What `superdevkit build` builds a game for: `snes` (the ROM, with dampf), `linux` and `win64`
(a program for the desktop, with the PC's C compiler) and `web` (a page for the browser, with
Emscripten). The same game code builds for every target. See
[The superdevkit command](/reference/superdevkit#build).

## Tick

One step of a game's logic: the main loop calls `game_tick` once a tick, normally once a
[frame](#frame). A game's speed is measured in frames per tick, or in the work of a tick
(`dev/bench_examples.sh`); a tick that takes more than a frame makes the game slower. For
Blubber Blasen the goal was that the game logic of a tick fits in 60 % of a frame.

## Timing report

The file `<rom>.timing.txt` that `dampf build` writes next to the ROM: for every function, the
best and the worst case from its entry to its return, in [master clocks](#master-clock), calls
included; a function whose worst case dampf cannot bound says `unbounded` and names the loop or
call. A `DAMPF_BUDGET` is checked against it. See [Exact timing](/inside/timing).

## UBSan

The undefined behaviour sanitizer of clang and gcc. The tests build the PC side with clang's, so that a test program
whose result depends on undefined behaviour fails instead of passing by chance.

## Value range

The smallest and largest value a variable or an expression can have, which dampf infers. A value
that fits 8 or 16 bits lets dampf use the cheaper mode and instructions.

## Vertical blank

The time between two pictures when the SNES does not draw, about 60 times a second. Graphics
memory ([VRAM](#vram), [CGRAM](#cgram), [OAM](#oam)) may only be written then, or while the
screen is off. The kit's main loop waits for it after every tick and calls `game_vblank` in it.

## VRAM

The SNES's video memory: 64 KB, addressed as 32,768 words of 16 bits, which hold the tiles of the
background layers and sprites and the maps of the layers. The [PPU](#ppu) reads it while it draws,
so a game writes it only in the [vertical blank](#vertical-blank) or with the screen off, with
[DMA](#dma).

## WSL

The Windows Subsystem for Linux: Linux programs on Windows. The kit runs there as on Linux, and
its `win64` build uses the MSVC compiler of the Windows side. See [The desktop](/guide/the-desktop).

## Whole program

dampf always compiles all `.c` files of a program together, never one file at a time. Every pass
sees every call and every use of every variable.
