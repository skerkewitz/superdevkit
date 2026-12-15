<!-- GENERATED from doc-specs/guide/debugging.spec.md by /docs-gen. Do not edit; change the spec or its sources. -->
# Debugging in Mesen

A ROM built by dampf can be debugged at the level of its C source in
[Mesen](/glossary#mesen) (MesenCE; Mesen 2 works the same): Mesen shows the C file, stops on
a C line and steps from one C statement to the next. Beside it, the assembly dampf writes tells
you what each C line became on the 65816. dampf brings no debugger of its own; it writes the
files Mesen needs.

## Set up Mesen

Build the program with `dampf build`. This page uses
`compiler/dampf/src/test/resources/exec/calls.c`, one of dampf's execution tests and a single C
file that builds without the [kit](/glossary#dev-kit). The tests exist only in a checkout of the
repository, so run the command from its top folder. The program's [entry
function](/glossary#entry-function) is `test_main`:

```sh
build/install/superdevkit/bin/dampf build --entry test_main -o build/calls.sfc compiler/dampf/src/test/resources/exec/calls.c
```

Next to the ROM `calls.sfc`, dampf writes the generated assembly `calls.s` and the debug file
`calls.dbg`, together with a label file. Every C line in the assembly carries a `.dbg line`
directive, and dampf turns those into the table Mesen uses to map an address back to a file
and a line. It writes the debug file in the format of [ld65](/glossary#ca65-and-ld65), which
Mesen reads; with `--assembler ca65`, ld65 writes it instead. The debug file also records
each C function and its local variables in `.dbg func` and `.dbg sym` entries, with the C type
encoded in cc65's hex format (for example, `82` for `uint16_t`, `81` for `uint8_t`, `91` for
`int8_t`), so Mesen can show the type of each variable alongside its value. This encoding is
written by the [naive code generator](/glossary#naive-code-generator); see `--backend naive`
below. [The generated files](/reference/output-files) describes each file.

A game gets the same files from the kit: `superdevkit build snes` writes the ROM, its assembly
and its debug file into the game's `build/snes/`, and `superdevkit run snes` builds the game
and opens the ROM in Mesen. It starts the program the environment variable `MESEN` names, or
else the Mesen in the `.mesen/` folder of the
[superdevkit home](/glossary#superdevkit-home), and waits until you close it.
[The superdevkit command](/reference/superdevkit#run) has the details.

Open the ROM in Mesen with the `.dbg` file next to it. In the debugger's integration settings,
let Mesen load `.dbg` files automatically; then it reads the debug file every time you open
the ROM.

The debug file names the C sources relative to itself, as the path from the folder of the ROM to
the source file. For the build above that is
`../compiler/dampf/src/test/resources/exec/calls.c`; for a game it is the path from
`build/snes/` to its `src/` folder, such as `../../src/hello.c` in `examples/hello`. Mesen finds
the sources as long as they keep their place relative to the ROM, so move the ROM and the
sources together or not at all.

If you build in [WSL](/glossary#wsl) and run the Windows Mesen, open the ROM through
`\\wsl.localhost\...`. The relative paths in the debug file then lead to the sources in the
same file system.

## Step through C

Once the debug file is loaded, Mesen shows `calls.c` instead of the bare instructions. A C
line covers every instruction from its `.dbg line` directive up to the next one. A breakpoint
on a C line stops at the first of them, and a step to the next C line runs them all and stops
at the first instruction there.

Expect fewer stops than the C source has lines. dampf compiles the
[whole program](/glossary#whole-program) at once and the optimizer computes what it can at
compile time: in the default build, `test_main` calls none of the three small functions,
because their results are known constants (`result` is 3003, `small_result` is 0). A
breakpoint in `add3` is never reached, and stepping through `test_main` passes each line in a
few instructions. To see every call run as the C source shows it, build with
`--backend naive`, the [naive code generator](/glossary#naive-code-generator), which
translates each statement as written. Its options are on
[Command line](/reference/command-line).

## Read the assembly beside it

Every C line in the `.s` file starts with a header: the file name, the line number, the C
source of the line and, for straight-line code, the sum of its master cycles in brackets, as
`[ 44 mc ]`. Then follow the `.dbg line` directive for Mesen, the instructions of the line and,
in a column on the right, the master cycles of each instruction. Master cycles are the ticks
of the SNES's [master clock](/glossary#master-clock); an access to slow memory takes more of
them, so dampf counts each instruction by the memory it reaches, with the code in FastROM by
default ([FastROM and SlowROM](/glossary#fastrom-and-slowrom)); the first lines of the file say
which. A conditional branch shows two numbers, not taken and taken, and an access through a
pointer its best and worst case. A line with branches or jumps gets no sum, because its cost
depends on the path; a line that calls a function gets the sum of its own instructions marked
`+ calls`.

This is line 30 of `calls.c` as the default build writes it:

```asm
; calls.c:30   small_result = inc8(-1);                                         [ 44 mc ]
        .dbg    line, "../compiler/dampf/src/test/resources/exec/calls.c", 30
                                    ; store i8 @_small_result, 0
        sep     #$20                ;                                                          18
        stz     _small_result       ;                                                          26
```

The comment line `; store i8 @_small_result, 0` is the [MIR](/glossary#mir) instruction the
following code comes from: `inc8(-1)` has been reduced to storing the byte 0. Here the
comment column after the instructions stays empty; in a build with `--backend naive` it says
what each instruction does, such as `; A = a + b`.

The processor state is stated once at the top of the file:
`A/X/Y are 16 bit (A goes to 8 bit where SEP #$20 says so), DBR = $7E` (the
[DBR](/glossary#dbr) is the [bank](/glossary#bank) for data addresses). Where a line needs the
accumulator in [8-bit mode](/glossary#_8-bit-and-16-bit-mode), as for the byte
`small_result` above, `sep #$20` switches it, and the cycles of the instructions after it are
counted for 8 bits. `rep #$20` switches back where code needs 16 bits again; dampf leaves it
out as long as the following lines can stay in 8-bit mode, so here it comes in line 32, the
closing brace, before the function returns. The naive code generator also writes the state
under every C header, as `; M=16 X=16`.

The [timing report](/glossary#timing-report) next to the ROM (`calls.timing.txt`) shows each
function's best and worst case. After each bounded function it lists the top three C lines by
their upper-bound contribution to the worst case — the per-visit cost of the line multiplied
by the maximum visits of its block across all enclosing loops. For `calls.c` the report shows,
under `_test_main`:

```
         246          246  _test_main
                       60    calls.c:32   }
                       52    calls.c:28   result = add3(1000, 2000, 3);
                       52    calls.c:29   nested = add3(add3(1, 2, 3), add3(10, 20, 30), add3(100, 200, 300));
```

These are the lines where there is most to save. See [Exact timing](/inside/timing) for the
full account of the timing report.

## When the PC and the SNES disagree

The [PC build](/glossary#pc-build) is the reference: what the program computes on the SNES must
match what gcc on x86-64 computes, bit for bit. So when a result on the SNES looks wrong, first
find out whether the PC build gives the same result, before you look for the error in the
assembly.

Narrow the difference down in steps:

1. **The same input on both sides.** Write a small entry function that calls the code in
   question with fixed values and stores the results in globals, as `test_main` does in
   `calls.c`. Call the same function from a `main` on the PC and print the globals. For
   `calls.c`, gcc gives `result` 3003, `nested` 666, `small_result` 0 and `signed_result` -127.
2. **Compare the globals.** The [runtime](/glossary#runtime) writes to `$21FB` when the entry
   function returns; stop there in Mesen and read the globals from memory. The label file
   next to the ROM gives the address of each global under its C name with a leading
   underscore, such as `_small_result`. Then go to the first global that differs and step
   through the C lines that write it.
3. **Try `--backend naive`.** The naive code generator works directly from the C source and
   stays as an independent reference. If the naive build matches the PC build and the default
   build does not, the difference comes from the
   [code generator from MIR](/glossary#code-generator-from-mir) or its optimizer, and the
   C line where the two builds part is the one to report.

dampf's own tests compare every test program this way. Their PC side is clang, which gives the
same results as gcc for the [subset](/glossary#subset), built with the
[undefined behaviour sanitizer](/glossary#ubsan): a program whose result depends on undefined
behaviour can differ between the two sides without either being wrong, and the sanitizer
reports it on the PC.
