<!-- GENERATED from doc-specs/guide/compiling-a-game.spec.md by /docs-gen. Do not edit; change the spec or its sources. -->
# Compiling a game

A game is not one file but many, with headers in several directories, graphics converted into C
and a library it calls: Er-Tüp, the side-scrolling shooter in `<home>/examples/ertuep` and the
largest example of the [dev kit](/glossary#dev-kit), compiles 30 `.c` files into its ROM. This
page compiles Er-Tüp with dampf, finds what does not fit the [subset](/glossary#subset), and
measures where the cycles go. When you compile your own game, pass its paths instead.

A ROM of a game needs a [platform layer](/glossary#platform-layer) for the library the game
calls, compiled together with the game; Er-Tüp calls the dev kit's
[console API](/glossary#console-api), and its build compiles the platform layer in `lib/snes`
with it.

The page writes `dampf` and `superdevkit` for the launchers in `<home>/bin`, in the
[superdevkit home](/glossary#superdevkit-home) of [Getting started](/guide/getting-started),
with `<home>/bin` on your `PATH`. The home has the examples, but not what a build writes into
their `build/` folders, so the commands run in a copy of Er-Tüp of your own, which
`superdevkit init` makes in the folder `ertuep`:

```sh
superdevkit init ertuep --from ertuep
cd ertuep
```

## Many files, one call

dampf compiles the [whole program](/glossary#whole-program) at once, never one file at a time:
there are no object files to link afterwards. Put every `.c` file of the game on one command
line. Use `-I` for each directory the `#include`s are searched in and `-D` for each macro, as
with gcc (`-Dname` or `-Dname=value`). Use `--entry` to name the
[entry function](/glossary#entry-function), the function the [runtime](/glossary#runtime) calls
after start-up; without it, that is `main`.

A game written against the console API has no `main` of its own: the entry function is the
main loop of the platform layer, in `<home>/lib/snes/main.c`, which calls the game's functions.
Its call therefore names the home's headers with `-I <home>/lib/include` and compiles the `.c`
files of `<home>/lib/snes` with the game's. Name that folder with `--lib`, which marks the files
as a library's: dampf compiles them into the program like the others, but the `-D` defines,
which are meant for the game's own files, do not reach them. For a game of your own with its
`.c` files and headers in `src`, run in the game's folder, the shortest call is:

```sh
dampf build -I <home>/lib/include -I src -o build/mygame.sfc src/*.c --lib <home>/lib/snes
```

It prints one line, with the full paths of the ROM and of the debug file for
[Mesen](/glossary#mesen); a copy of the Mandelbrot example, made with
`superdevkit init mygame --from mandelbrot`, builds with it (path cut):

```
wrote .../mygame/build/mygame.sfc and .../mygame/build/mygame.dbg
```

You rarely need to type this: `superdevkit build snes` puts the same options into the argument
file it writes, below. A program that does not use the kit, such as the execution test of
[Getting started](/guide/getting-started), leaves out the home's include directory and
`lib/snes`, and names its entry function with `--entry`.

Er-Tüp is built with `superdevkit build snes`, from its [project file](/glossary#project-file)
`superdevkit.toml`. The build first converts the PNG files the project file lists, from
`assets`, into C in `build/gen`, and its three stages, the level files `assets/stage1.map.json`
to `stage3.map.json`, into the headers `stage1.h` to `stage3.h` there; then it compiles the game
with dampf. With `--plan` it shows these steps without running them, with the paths in the
game's folder relative to it (the home's written here as `<home>`, and most steps cut):

```sh
superdevkit build snes --plan
```

```
superdevkit build snes: ertuep (kit <home>)
  png    tiles assets/stage_bar.png stage_bar build/gen
  ...
  png    mode7 assets/karussell.png karussell build/gen 33
  map    assets/stage1.map.json stage1 build/gen
  ...
  dampf  build -I <home>/lib/include -I src -I build/gen --entry main -o build/snes/ertuep.sfc src build/gen/ --lib <home>/lib/snes/
  write  build/compile_commands.json
everything the build needs is there
```

Run it once without `--plan`. It prints only `built build/snes/ertuep.sfc`, and leaves the
graphics and stages converted into C in `build/gen` and the ROM in `build/snes`:

```sh
superdevkit build snes
```

Er-Tüp has three include directories: `<home>/lib/include` with the headers of the console API,
`src` with the game's own, and `build/gen` with the graphics and stages converted into C. Its
`.c` files are in the last two and in `<home>/lib/snes`; it needs no `-D`. Once a build has
converted them, the same compile on one command line is:

```sh
dampf build \
    -I <home>/lib/include -I src -I build/gen \
    --entry main -o build/ertuep/ertuep.sfc \
    src/*.c build/gen/*.c --lib <home>/lib/snes
```

It prints its line as well (path cut):

```
wrote .../ertuep/build/ertuep/ertuep.sfc and .../ertuep/build/ertuep/ertuep.dbg
```

A call this long belongs in a file. dampf reads its arguments from an
[argument file](/glossary#args-file) as well, and every `superdevkit build snes` writes one for
the game: `build/snes/<name>.args`, which names what the build compiled. It names every file on
its own line, with absolute paths in double quotes, so that a blank in a path does no harm, with
a `-D` for each macro the project file defines for the SNES, with `--sram` when the project file
asks for save RAM, and with `--lib` in front of each file of `lib/snes`.
Er-Tüp's, with the game's paths cut to `.../ertuep/`, the home's written as `<home>` and most of
its files left out:

```text [build/snes/ertuep.args]
# What superdevkit build snes compiles, for dampf (written by every build):
#   dampf build @build/snes/ertuep.args -o out.sfc [more options]
-I "<home>/lib/include"
-I ".../ertuep/src"
-I ".../ertuep/build/gen"
--entry main
".../ertuep/src/boss.c"
...
".../ertuep/build/gen/wall_kitchen.c"
--lib "<home>/lib/snes/irq.c"
--lib "<home>/lib/snes/layers.c"
--lib "<home>/lib/snes/main.c"
--lib "<home>/lib/snes/sfx.c"
--lib "<home>/lib/snes/snes.c"
```

The command line adds to the file, so the file leaves out the output and each call names its
own. The call below builds the same ROM as `superdevkit build snes` and prints dampf's single
line (path cut):

```sh
dampf build @build/snes/ertuep.args -o build/ertuep.sfc
```

```
wrote .../ertuep/build/ertuep.sfc and .../ertuep/build/ertuep.dbg
```

Options added after the file, such as another code generator or `--replace`, give a variant of
the same build.

You can also write an argument file by hand. `build`, `check` and `parse` read it when you name
it with `@file` or `--config file`, one file per call. The file holds one option with its value
per line, or one source file or folder; `#` starts a comment. Relative paths in it are taken
from the file's folder, so the file works from any folder, and a folder stands for the `.c`
files directly in it, not those in its subfolders.

A function can be given a [budget](/reference/command-line#budgets) in
[master clocks](/glossary#master-clock), the SNES's base clock (a CPU cycle takes 6, 8 or 12
of them by the memory it reaches, a frame 357,368), with `DAMPF_BUDGET` from `<dampf.h>`. Up to
dampf 0.10.1 the budget counted CPU cycles; a budget written then needs about 6.5 times its
number, which the error points out when a function is over a budget that may be such an old
one. When its worst case comes above
90% of the budget, a warning line comes before dampf's `wrote` line; when it is over the
budget, or has no worst case, the build fails.

Next to the ROM, dampf writes the generated assembly (`ertuep.s` and the runtime's
`dampf_runtime.s`), the label file (`ertuep.lbl`, the address of every label), and the
[timing report](/glossary#timing-report) `ertuep.timing.txt` with the best and worst case of
each function in master clocks. dampf assembles and links with its own assembler and linker;
with `--assembler ca65` it uses [ca65 and ld65](/glossary#ca65-and-ld65) instead, which build
the same ROM and also write a map file. A function without a worst case is marked `unbounded`,
with the loop or call that has no bound, such as `(loop at objects.c:877)`; a function that
never returns, such as the `main` of the platform layer, has `never` as its best case. A
function that the code generator from MIR inlined at every call keeps its line, with
`(inlined at every call, no code of its own; objects.c:22-30)`, since the ROM has no code of it.
The file and lines at the end, from its definition to the end of its body, say where to look:
its copies stand in the assembly of its callers under these C lines. Every option of `build` is
on [Command line](/reference/command-line).

## Find what does not fit first

A game written for gcc on the PC uses some C that dampf does not accept. Before the first build,
run [`dampf check`](/reference/command-line#check) over all the files, with the same `-I` and
`-D` options. It runs the [front end](/glossary#front-end) on each file on its own and reports
every problem of each file, at most one per top-level declaration, so one unsupported construct
does not hide the others. Then it takes the files that passed
together and looks for what only the whole program shows: a recursion, a function that is called
but defined in none of the files, a function defined in two files.

With the kit, use the argument file instead of typing the options again.
`superdevkit build snes` writes it before dampf compiles, so even a first build that dampf's
errors stop leaves it behind, and `check` reads it as `build` does. For Er-Tüp every file
passes, alone and together (paths cut as above, files left out):

```sh
dampf check @build/snes/ertuep.args
```

```
ok      .../ertuep/src/boss.c
ok      .../ertuep/src/bossmap.c
...
ok      <home>/lib/snes/sfx.c
ok      <home>/lib/snes/snes.c
30 of 30 file(s) pass the front end
the 30 file(s) together: ok
```

A file that does not fit is marked `FAILS`, with the position and the message, and `check`
exits with 1. Here a game of your own has, in `src`, one file that uses `float`, and one,
`countdown.c`, whose function calls itself:

```c [src/physics.c]
#include <stdint.h>

float player_speed;

void move_player(int16_t *player_x)
{
    *player_x = (int16_t)(*player_x + player_speed);
}
```

```sh
dampf check -I src src/*.c
```

```
ok      src/countdown.c
FAILS   src/physics.c:3:1: error: 'float' is not supported: dampf has no floating point
        src/physics.c:7:39: error: 'player_speed' is not declared
ok      src/score.c
2 of 3 file(s) pass the front end
FAILS   src/countdown.c:5:25: error: recursion is not supported: countdown → countdown   (the 2 file(s) together)
note: dampf accepts a subset of C: docs/subset.md
```

The indented line under `physics.c` follows from the one above it: the declaration of
`player_speed` is rejected, so its use in `move_player` finds no variable. It goes away with the
first.

For each report, change the game's code so that it fits the subset, in a way that the
[PC build](/glossary#pc-build) still compiles and computes the same results: the same source
is meant to build with gcc and with dampf, and dampf's code must match gcc's bit for bit. Here
that means integer or fixed-point arithmetic instead of `float`. Run `check` again until every
file passes. [The C subset](/reference/c-subset) lists what dampf accepts.

The last line comes from the files taken together. On its own `countdown.c` passes, but its
function calls itself, which only the call graph of the whole program shows; `build` rejects it
with the same message:

```c [src/countdown.c]
#include <stdint.h>

uint8_t countdown(uint8_t n)
{
    return n == 0 ? 0 : countdown(n - 1);
}
```

```
src/countdown.c:5:25: error: recursion is not supported: countdown → countdown
```

Only the files that pass alone go into this second round, so fix those first: a function
defined in a failing file can show up here as called but never defined.

Where gcc warns by default, `check` prints a warning too, indented under the file's `ok` line,
and the file still passes; `build` prints the same warnings before its `wrote` line. A constant
that does not fit the type it is converted to is one:

```c [src/lives.c]
#include <stdint.h>

uint8_t lives = 300;
```

```sh
dampf check -I src src/lives.c
```

```
ok      src/lives.c
        src/lives.c:3:17: warning: unsigned conversion from 'int32_t' to 'uint8_t' changes value from '300' to '44' [-Woverflow]
1 of 1 file(s) pass the front end
the 1 file(s) together: ok
```

## Where the time goes

Once the game builds, the next question is which functions take the cycles. The examples answer
it in dampf's own emulator, without Mesen: `dampf.emu.ExampleProfile` plays the ROM with the
joypad input of the example's `check.txt`, the file its checks play, and charges the
[master clocks](/glossary#master-clock) of every instruction between two
[ticks](/glossary#tick) to the function the instruction belongs to. It finds the functions by
the label file and the timing report next to the ROM. A call is charged to the function called,
not to the caller, and the wait for the [vertical blank](/glossary#vertical-blank) to the
function that waits. When the debug file lies next to the ROM, it also charges the cycles to C
lines, which shows where inside a function the time goes, also inside the functions dampf
inlined.

There is no launcher for it; run it with the classes of the home, giving the ROM, its label
file, the input, the first tick and the tick after the last. Er-Tüp's README profiles ticks
5,700 to 5,731, the fight against the brew kettle of stage 2. The ROM and its label file are
the ones `superdevkit build snes` wrote into `build/snes` above; the copy has no `build/` folder
before that build:

```sh
java -cp '<home>/java/*' dampf.emu.ExampleProfile \
    build/snes/ertuep.sfc build/snes/ertuep.lbl check.txt 5700 5732
```

A number after the ticks sets how many rows each table has (25 without it). The output
starts like this (each table cut, the path of the home's file cut to `.../lib/`):

```
ticks 5700 to 5732: 1.000 frames per tick
  67.0 %      239351  sdevkit__frame
   5.7 %       20501  kettle_update
   4.2 %       14954  collide
   3.0 %       10706  effects
   2.8 %        9954  play
   2.2 %        7856  draw_player
   2.1 %        7532  player_update
...
C lines:
  65.8 %      235214  .../lib/snes/snes.c:203
   2.5 %        8817  src/boss.c:333
   1.1 %        3936  src/stage.c:305
   1.0 %        3511  src/game.c:323
...
```

The first line repeats the two numbers of the call, so its `5732` is the tick after the last
measured, and gives the [frames](/glossary#frame) the ticks took on average. A tick ends by
waiting for the next vertical blank, so a tick whose work fits in a frame takes exactly one.
Each row then gives the share of the measured ticks and the master clocks per tick, the most
expensive first. Here the time in `sdevkit__frame`, the platform layer's step after each tick,
is almost all line 203 of `<home>/lib/snes/snes.c`, the loop that waits for the vertical blank:
nearly two thirds of each frame are left. Of the game's own work, the kettle's `kettle_update`
takes the most, and line 333 of `src/boss.c`, with lines 331 and 334 to 336 further down the
list, is the loop that moves the kettle's tentacles.

## Replacing a function with assembly

When the profile points at a function where dampf's code is far from what a person would write
by hand, you can write that function in 65816 assembly and keep its C body. Put the
[hint](/glossary#hint) `DAMPF_ASM` from `<dampf.h>` after the parameter list of the function's
definition, with the assembly file, whose path is taken from the C file's folder. For Er-Tüp's
random generator `random16`, with the file in `src/asm`:

```c [src/objects.c]
uint16_t random16(void) DAMPF_ASM("asm/random16.s")
{
    uint16_t x = rnd;
    ...
}
```

dampf links the assembly in place of the code it would compile from the body, while the PC
build compiles the body as before, so the same source still builds with gcc. The assembly has
to keep dampf's convention for such functions, which says where the parameters and the result
are and how the function is called and returns; [Hints](/reference/hints) lists it.

In every build with the [code generator from MIR](/glossary#code-generator-from-mir), the
default, dampf times the file and checks it against the C body. The function's line in the
[timing report](/glossary#timing-report) gives its best and worst case in master clocks, says
`assembly` and names the file:

```
         446          446  _random16   (assembly, .../ertuep/src/asm/random16.s)
```

The check runs the assembly and the C body on 256 inputs in dampf's emulator, and a difference
for any input stops the build, also for an input the game never passes. A version of
`random16` with one shift missing fails like this (paths cut):

```
.../ertuep/src/objects.c:22:10: error: the assembly does not compute what the C body of 'random16' computes: for rnd = $142A, the C body returns 11050 ($2B2A), the assembly 10795 ($2A2B) (.../ertuep/src/asm/random16.s, DAMPF_ASM)
```

The [naive code generator](/glossary#naive-code-generator) (`--backend naive`) links the file as
well, but writes no timing report and runs no check.

To try a hand-written version without touching the source, use
[`--replace`](/reference/command-line#replace) with the C name of the function and the
assembly file. It does what `DAMPF_ASM` does, with the same convention and checks, and overrides
a `DAMPF_ASM` the function has; the function must exist in the C source. The folder
`reference/` of superdevkit's repository holds such versions of functions of the examples, as
the yardstick for dampf's code, such as Er-Tüp's `random16` in `reference/ertuep_random16.s`;
the home has no `reference/`, so this needs a checkout of the repository. In the copy of Er-Tüp,
with `<repo>` for the folder of the checkout, the option is added to the argument file of the
build:

```sh
dampf build @build/snes/ertuep.args \
    --replace random16=<repo>/reference/ertuep_random16.s -o build/ref.sfc
```

For `random16` the two versions are equally fast: 68 CPU cycles a call each, on the inputs of
the check, as measured on 2026-11-24. In the game the code generator from MIR inlines `random16`
into its callers; with both of Er-Tüp's reference functions linked, its benchmark does 131,922
master clocks of work a tick against 131,906 for dampf alone, so dampf's inlined code is a
little faster than calls of the hand-written functions. `reference/README.md` in the
repository lists the functions and how the examples' tests check each of them.

How the examples check dampf against the PC is on [Testing](/inside/testing).
