# Brainstorm: the compiler explorer as a view of the studio

2026-12-17. The studio's list of next steps has "dampf's compiler explorer as a view": the explorer
in `explorer/` (C on the left, 65816 on the right, a Java server of its own) brought into
`superdevkit studio`. The session asked what that view is for and how it should work. Nothing in the
repository was changed during the session. The facts about the code were read from it, and one
measurement was made in a scratch folder with dampfr from develop at 1dc94493.

## Problem

In the studio, an experienced user wants to see the 65816 code dampfr made of one C function of the
project, compiled with the whole program, to judge whether the function can be made faster, or out of
curiosity. Unlike Compiler Explorer, it is not a place to write a new snippet: it shows the project's
current code.

What the user settled during the session:

- **dampfr**, not dampf in Java.
- **On save**: the view is brought up to date when a file is saved. The last build would also do.
- **All of the project's C**, the C the build writes from the asset files included. A studio project
  such as `examples/studio/catchme` has no C of its own; everything is generated.
- **One function at a time**, chosen from a list (a drop-down will do).
- The unsolved part: functions that dampfr inlined at every call, which have no code of their own.

### How fast dampfr is

dampfr alone, on scratch copies of the examples with `compiler = "dampfr"`, fastest of three runs (other
builds ran on the machine at the same time; the slowest runs were up to twice as long). Every run wrote
the same ROM as the build.

| Example | Lines of C | dampfr | Memory |
|---|---|---|---|
| Er-Tüp | 4,166 | 3.0 s | 250 MB |
| Schach | 3,574 | 1.1 s | 190 MB |
| CatchMe, hand-written | 1,063 | 1.2 s | 130 MB |
| CatchMe, the studio's (all generated) | about 1,000 | 0.7 s | 135 MB |

`superdevkit build snes` as a whole took 1 to 8 seconds (assets and the JVM's start included). On save is
realistic for games of this size. A much larger game, such as the kit's first user, was not measured.

## Who is affected

- **Someone who knows the 65816** (the user): reads the listing and sees a needless mask or a switch of
  the register width at once. The raw code with its cycles is enough.
- **A C programmer who does not know the 65816** (a reader of the book): cannot read the listing. Needs
  the cost per C line, and hints in C terms.
- **The pixel artist the studio is for**: does not open such a view. Would only see a cost if it were
  shown in the Game view, next to the rows they made.
- **The dampf developer**: the same view shows where dampfr is worse than hand-written code, which feeds
  M12 and `docs/optimizations.md`.

## Before the ideas: what a build already writes

Every dampfr build writes three files next to the ROM that hold most of what the view needs:

- `<rom>.s`, the listing of the whole program (1.4 MB for CatchMe). One section per function, starting
  `; ---- _cats_move (actors.c:301:6)`; inside it every C line as a header with its cost
  (`; actors.c:307 scatter = ... [ 262 mc + calls ]`), then its instructions with their master cycles in
  the right-hand column, each with the MIR it came from as a comment (`; %2 = urem i16 %1, 1620`). A
  `.dbg line` directive ties each instruction to its file and line.
- `<rom>.timing.txt`: every function's best and worst case, most expensive first, and under each its
  three most expensive C lines.
- An inlined function: `timing.txt` keeps its line, `inlined at every call, no code of its own`
  (ADR-6FVMCY48). The listing has no section for it; its copies are inside its callers, under its own
  source lines (CatchMe's `string.h:38` is inside `_collisions`, `_eat` and `_add_score`).

Three more facts the ratings rest on:

- The Java dampf can keep an inlined function's own body (`withInlinedCode`, the old explorer's
  "keep inlined code"); dampfr cannot yet.
- dampfr's emulator calls a hook before every instruction (`compiler/dampfr/emu/src/snes.rs`), so the
  cycles a game really spends can be measured.
- The generated C does not say which asset row a line came from: its functions are named after kinds
  and events (`cat_on_spawn`), without a reference to the row.
- The studio shows one view at a time, and the code editor is in the Project view: a lab is a view of
  its own, never an editor in a file's tab (the user's rule for the studio). A view cannot sit beside the
  editor and follow the cursor live; it can take the function the cursor was last in.

## Ideas

1. **The listing, with a list of functions.** On save, the studio runs the compile and cuts `<rom>.s`
   into its function sections. A list, by name or by worst case from `timing.txt`, chooses one; the view
   shows its section with the C lines as headers, the cycles, and switches for the MIR comments and
   the directives. An inlined function is listed as "inlined into A, B, C" and shows its copies, cut
   out of the callers. *Why:* almost no new compiler work, and it shows exactly what is in the ROM.

2. **Side by side, from the editor's cursor.** Two columns: the function's C on the left, its code on the
   right, a hover on either side marking its partners. The view opens at the function the cursor was
   last in, so no searching is needed. An inlined function shows all its copies one below the other,
   each headed by its caller and its own cost (`in _collisions (game.c:200), 312 mc`). *Why:* the
   function being worked on is the one shown, and inlined functions get a natural answer: their code is
   their copies.

3. **C first, the cost as a heat map.** The C function with a bar per line for its share of the cost
   (its cost per visit times how often its block runs at most, as `timing.txt` computes it); a click on
   a line opens its code beneath it. *Why:* it works for the C programmer who cannot read the 65816, and
   shows the expert where to look.

4. **An inlined function's own body.** dampfr writes the body of a function inlined at every call as a
   section of its own, marked "not in the ROM", as the Java dampf can. *Why:* one answer to "what does my
   function look like", for every function.

5. **Measured instead of computed.** After the build, the studio runs the ROM headless in dampfr's
   emulator for a few hundred frames, with recorded inputs or the game's demo, and counts the cycles per
   function and per line with the instruction hook, and the calls per frame. The view shows "3.2 % of a
   frame, 41 calls a frame" beside the computed worst case. *Why:* the worst case may be a path that
   never runs; only what runs says whether speeding up is worth it.

6. **Hints in C terms.** The view marks patterns known to be costly in the function and links the rule
   of the C guide (`lib/C_STYLE.md`): a `%` by a constant that becomes a division routine (CatchMe's
   `phase % 1620` calls `dampf_udiv16`), a 16-bit counter where 8 bits would do, a pointer built for
   every access, masks. *Why:* "is there potential?" gets an answer for someone who cannot read the
   listing, and the C guide gets a place where it is read.

7. **Before and after.** The view keeps the last save's version of the function and, after the next
   save, shows the difference: instructions added and removed, "worst case 4,448 → 3,910 mc (−12 %)".
   *Why:* speeding up is trying things out; the view answers "did my change help?".

8. **No new view: the listing in the code editor.** The studio opens `<rom>.s` in its editor with an
   outline of the functions, and "Show the code" on a C function jumps to its section. *Why:* the least
   work, and the expert has the real file.

9. **Ask the AI** (dropped by the user). A button sends the function, its code and its cycles to Claude
   with the C guide as context, for what is costly and which change could help.

10. **The cost in the Game view.** The generator records which asset row became which C line; the Game
    view shows each row's cycles, with a link into the explorer. *Why:* for most of a studio project's
    users the generated C is all the C there is; the explorer reaches them in their own terms.

## Ratings

| Idea | Realistic? | Cost (time) | Fragility | Fully solves it? | Works for others? | New problems | Reversible? | Fits the plans? |
|---|---|---|---|---|---|---|---|---|
| 1 Listing + list | Yes: the section markers cut the listing cleanly; `.dbg line` finds an inlined function's copies. | 2–4 days: compiling on save in the server, the parser, the view. | Medium: it reads a text format meant for people. A change of dampfr's comments breaks it; a test on the examples is a must. | Mostly: what is in the ROM, with static cycles; inlined functions as copies. | Experts fully; C programmers see cycles but cannot read the code; the artist not. | Compiling on save for large games (unmeasured); a save's compile and "Build" must not get in each other's way. | Easy: one view. | Yes: a view, dampfr. |
| 2 Side by side, from the cursor | Partly: side by side yes, following live no (one view at a time); "the function at the last cursor" yes. | 2–3 days more than 1. | Low over 1. | Yes, inlined functions included (copies stacked). | Whoever comes from the code; whoever browses needs 1's list. | None beyond 1. | Easy. | Yes, as "last cursor", not live. |
| 3 Heat map in C | Partly: the sums per line are in the listing; "times its visits" only for the top 3 lines, so dampfr would have to write all. | 2–3 days and dampfr output. | Medium: the static worst case shown as the truth. | Where, not why. | C programmers best; experts too. | "Unbounded" loops make the heat meaningless where it matters; paths that never run glow. | Easy. | Yes (timing.md ranks lines already). |
| 4 Inlined body | Yes, in dampfr: the option ported from the Java, with the comparison test. | 1–3 days in dampfr. | Low. | Partly: the body is code that is not in the ROM; the real copies may be cheaper. | Experts. | A second compile per save, or a listing unlike the ROM; may mislead about the real cost. | Easy. | Yes (ADR-6FVMCY48 allows it; the old explorer had it). |
| 5 Measured in the emulator | The hook yes; what drives the game (inputs, a demo) is open. | A week or more: runner, inputs, addresses to functions and lines via `.lbl`/`.dbg`, the view. | Medium: the result depends on what was played. | Best of all for "is it worth it"; with 1/2 also "where". | Everyone, the artist too ("3 % of a frame"). | Time per save (the emulator's speed unmeasured); a way to record inputs. | Easy. | Very well: the roadmap's explorer list has running the code in the emulator; only the SNES's cycles count. |
| 6 Hints in C terms | Partly: patterns can be found; the link to the guide's rules is handwork. | Open-ended: days per batch of rules. | High: once dampfr improves, a hint is false advice; every rule needs a test. | Partly. | C programmers; noisy for experts. | Upkeep, false positives, overlap with `StyleGuideTest`. | Easy. | Partly: a second home for the C guide. |
| 7 Before/after | Yes, cheap on top of 1/2. | About a day. | Low (a renamed function loses its "before"). | The "did it help" part, the core of speeding up. | Everyone who tries things out. | Hardly any. | Easy. | Yes. |
| 8 Listing in the editor | Yes, trivially. | Hours. | Low. | No: no choosing, no help with inlined functions, 1.4 MB of the whole program. | Experts only. | A large file in the editor; against the rule that a lab is a view, not an editor in a file's tab. | Easy. | No: against that rule. |
| 10 Cost in the Game view | Only once the generator writes the link from row to C line. | A week or more (generator, map, view). | Medium: the map follows every change of the generator. | Not the expert's problem; another person's. | The artist. | Cycle numbers may confuse more than help someone who does not program. | Easy. | Fits the asset model ("never slower than hand-written"), but a project of its own. |

## Recommendation

Ideas 1, 2 and 7 as one view first, then idea 5.

**Step 1, from what the build writes.** On save the studio runs the compile and reads `<rom>.s` and
`timing.txt`. The view opens at the function the cursor was last in; a list in its sidebar, sorted by
worst case, chooses any other. C on the left, the code on the right, a hover between them, cycles per
instruction and per line. An inlined function shows its copies one below the other, each with its caller
and its own cost: the copies are the real code in the ROM, and whether one caller made its copy cheaper
is what an expert wants to see. After every save the view shows how the function changed: the worst case
before and after, instructions added and removed. That is the loop of speeding up: change, save, see.

**Step 2, measured.** Only measuring says reliably whether speeding up is worth it; the static worst
case marks paths that never run, and "unbounded" says nothing. It is the larger piece and brings its own
question, what drives the game while it is measured, which deserves a session of its own once step 1 is
in use.

Left out for now: 8 (against the rule that a lab is a view), 3 (without measured values it would show
the static worst case as the truth; worth another look as the way to show measured cost per line after
step 2), 4 (the copies answer the question better, and it costs work in dampfr), 6 (high upkeep, and
false advice once dampfr improves), 10 (a project of its own for another person).

The trade-off: step 1 serves the expert and, through the cycle sums, the curious C programmer. A C
programmer who cannot read the 65816 gets cycles per line but no explanation; the artist gets nothing.
Two risks stay: compiling on save for a much larger game is unmeasured (the view keeps the last result
while the next is made), and the view depends on dampfr's comment format (a test that runs the parser on
every example in the build catches a change).

Size: step 1 about a week, one pull request or two (compiling on save and the parser, then the view);
step 2 a week or more.

## Decision

Settled by the user: dampfr; on save; all of the project's C, the generated included; one function
chosen from a list; idea 9 dropped. The ratings were confirmed. After the session the user confirmed
the recommendation: **step 1 is built now**: ideas 1, 2 and 7 as one view (compile on save, the
function at the last cursor or from a list sorted by worst case, C beside its code, inlined functions as
their copies, before and after). Step 2 (idea 5, measuring) is a later session. Ideas 3, 4, 6, 8 and 10
are not built.

## Open questions

- How long dampfr takes on a much larger game: measure it on the first user's game in a copy outside its
  folder, with the game project's consent.
- Whether a compile on save runs the whole build (assets and all) or only the C step, and how it shares
  `build/` with the user's own "Build".
- What drives the game while it is measured (step 2): recorded inputs, the game's demo, the replay files
  the kit's tests use.
- How fast dampfr's emulator runs a few hundred frames with a hook on every instruction.
- Whether the listing's format should become a stated interface (a JSON of the sections, lines and
  cycles written by dampfr) instead of a text the view parses.
