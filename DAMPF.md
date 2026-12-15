# dampf

![dampf](docs/assets/Dampf.jpg)

The name: in German, *Dampf machen* ("make steam") means to get things moving fast. It also fits
the steam factory of Blubber Blasen.

dampf compiles all of Blubber Blasen and built a playable ROM of it, with the console API written
in C in [lib/snes](lib/snes/README.md) (save RAM and sound effects came after the game left,
[docs/sound.md](docs/sound.md)). During play the
game took 0.79 frames per tick ([docs/optimizations.md](docs/optimizations.md#where-things-stand)). Since
2026-11-19 the kit's own examples (`examples/`) are dampf's test cases and its benchmark
(`dev/bench_examples.sh`), and the game's code is no longer in this repository
([ADR-6F60Z819](docs/adr/6F60Z819-the-examples-replace-blubber-blasen-s-snapshot-as.md)). dampf computes a best and a
worst case in master cycles for every function, and a function over its cycle budget
(`DAMPF_BUDGET`) fails the build ([docs/timing.md](docs/timing.md)). The naive code generator,
straight from the AST, stays as an independent reference (`--backend naive`): every test program
is built with both and compared with the PC (clang).

## Why

The game's stage 3 needs a C compiler for the 65816 that makes fast code. Of the existing ones,
Calypsi makes faster code than 816-tcc, PVSnesLib's compiler, and dampf's code is faster than
Calypsi's. The other ways were no better:

| Way | Result |
| --- | --- |
| llvm-mos | Good 6502 code, but no native 16-bit 65816 code generation. LLVM is a poor fit: it assumes many uniform registers and fixed-width values, while on the 65816 the operand width (8 or 16 bit) is processor state set by `REP`/`SEP`. |
| Hand-written assembly for the whole game | Tried years ago and failed. Hand-written assembly for a few hot functions stays possible later, but should not be the plan. |

We do not need a general C compiler. We need a compiler that makes SNES games fast. That is a much
smaller and more focused problem, and it lets dampf make assumptions no general compiler can:

- One CPU, one target. No portability layers.
- A subset of C we define ourselves, and a checker that enforces it, so every assumption the
  optimizer makes is guaranteed.
- The whole program is always compiled at once, so every optimization sees everything (call
  graph, all uses of every variable).
- Hints in the source (as macros) give the compiler knowledge it cannot infer.
- C is only the contract that keeps the same source compiling on the PC with gcc or clang. That is
  what makes the code testable.

## Goals and non-goals

Goals:

1. Fast 65816 code for SNES game logic: the game logic of Blubber Blasen's busiest scene fits in
   at most 60 % of a frame.
2. The same source compiles on the PC with gcc/clang and behaves **bit-identically** on both sides.
3. Source-level debugging of the C code in Mesen.
4. Readable output: the generated assembly is commented so a human can follow what each part is
   meant to do.
5. Correctness first: every optimization is checked automatically against a reference.
6. Nothing to install for a SNES build. A release zip brings its own Java, and dampf preprocesses,
   assembles and links with its own preprocessor, assembler and linker.

Non-goals:

- Full C, or C standard conformance beyond the subset.
- Other CPUs or targets. The code keeps the 65816 core and the SNES target apart, but nothing is
  built for a second target.
- An own debugger. dampf uses Mesen.
- Floating point.
- Fast compilation. A game this size compiles in seconds either way.
