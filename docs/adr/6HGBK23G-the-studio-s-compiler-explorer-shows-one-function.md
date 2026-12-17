# ADR-6HGBK23G: The studio's compiler explorer shows one function of the last build, from the listing and the timing report

**Context.** A person writing C for the SNES wants to see how one function of their game came out: because it
is slow, or out of curiosity. A general compiler explorer (Compiler Explorer, `explorer/` of this repository)
compiles a snippet on its own; in the studio the question is about the project's current code, compiled
with the whole program, the inlining across files included. `superdevkit build snes` already writes what
answers it: the listing (`build/snes/NAME.s`, one section a function with its C lines, their cycles and the
MIR) and the timing report (`NAME.timing.txt`, each function's best and worst case). dampfr compiles the
examples in 0.7 to 3 seconds. A function inlined at every call has no section; its copies are in its
callers under its own source lines, and the report named it without saying where it is. The session that
weighed the ways of doing it: [the brainstorm's summary](../archive/brainstorm/studio-compiler-explorer_2026-12-17.md).

**Decision.** The studio gets an Explorer view (a view with its list in the sidebar, as the others). It
shows one function of the last SNES build: its C lines beside its code, a line and its code lit together,
the cycles of each line and instruction, its bounds from the timing report. It opens at the function the
editor's cursor was last in; the list has all functions by their worst case. While the view is shown, a
change of a source starts the ordinary `superdevkit build snes`, quietly: the Output panel does not open for
it. When another job runs, the view shows its build as out of date and builds when the job ends. After a
build the view marks the function's instructions that are new, counts those that went, and shows the change
of the worst case.

The server reads the build's files (`server/src/explorer.rs`, `GET /api/explorer`, `GET
/api/explorer/function`); nothing is compiled for the view alone. For a function inlined at every call,
dampf and dampfr write its file and lines into the report's note (`inlined at every call, no code of its
own; assets.c:261-285`), and the view shows each run of those lines in its callers as a copy, with the
caller. Paths reach the page as the project's, or the kit's from `lib/` or `include/` on, never as paths of
the machine.

**Alternatives.** A compile of the one function on demand (the kit's compilers have no such entry, and it
would not show the inlining of the whole program); compiling on every keystroke (a build takes seconds,
and every half-typed line is an error); the copies of an inlined function found from the labels of their
blocks (`b71_mouse_tick128_...`, which only dampf's naming guarantees) or by the server reading the C
(which repeats the compiler's knowledge of where a function ends). Measuring the function in the emulator
is the brainstorm's step 2, a decision of its own.

**Consequences.** The view is as current as the last build; a build that fails leaves the one before
shown, with the end of its output. The listing does not say which inlined function called which: two copies
of one function with a line of their inlined caller between them show as one copy. Each request reads the
listing again (5 MB for Er-Tüp, 0.1 s). The timing report's note is longer; `dampfrTimingDiff` keeps the two
compilers' reports equal.
