# ADR-6HDA87MF: An actor kind's behaviour is states and events of rows, with formulas, compiled to C

**Context.** The studio's asset model (ADR-6HCWVW94) makes behaviour from choices, not code: state machines
as an actor kind's skeleton, filled with behaviours and rows of conditions and actions. Step 2 of the CatchMe
slice ([studio-catchme-slice.md](../studio-catchme-slice.md)) needed the form of those rows in the actor
files, before the studio's views exist. CatchMe's cats were the test: five modes, a way of chasing chosen by a
field, a door to leave the house by, a corner per cat, speeds that grow with the level, a palette that
flashes before the chili wears off. Writing them as rows showed two questions. What a number in a row may be:
the cats need "14 + level, at most 22", "three cells ahead of the mouse", "the corner's column, 15 or 0".
And how rows run, since the cat decides on each cell: "if scattering, to its corner, otherwise by its way of
chasing". The user decided both.

**Decision.**

- An actor kind's file has `states` (the first is the one an actor starts in), events in `on` for the kind
  and for each state, and a `look` (formulas for `anim`, `frame`, `palette`) for the kind and each state. The
  events are `spawn`, `tick`, `cell` (the behaviour "walk": on each cell) and the game's own, which its C
  sends. The kind's rows run first, then the state's.
- An event is rows. Every row whose `if` holds runs, top to bottom; a row marked `otherwise` runs only when the
  row before it did not, with an `if` of its own as the next test of the chain; a row marked `stop` ends the
  event when it ran, as a `return` ends an `if ... else if` in C. A row holds actions and rows of its own.
  The actions are `set` a field or a variable, `go` to a state, `do` an action of the library.
- A number or a condition in a row is a formula, as in a spreadsheet: numbers, names, arithmetic,
  comparisons, `and`, `or`, `not`, `if(c, a, b)`, `min`, `max`, and the library's conditions and values. A
  name means first a choice of what it is compared with or given to (`dir = up`, `state = chase`), then a
  field of the actor, then a variable. The studio's views will offer pickers for formulas; the file keeps
  the text.
- The behaviour "walk" (from cell to cell of a level file's map, at a speed in sixteenths of a pixel, with
  walls, doors a state passes, stopping at walls, wrapping round) is the first behaviour: the build writes
  its loop, its rows call the library's `grid.h`.
- A kind with one actor (`"one": true`) is named by its kind's name in formulas and in C (`mouse.x`), at a
  fixed slot that the build checks.
- An animation may have a `time`: it then plays by a clock the game counts, the same frame for every actor
  that shows it.
- The build writes each event as a C function, a `switch` on the state, a row an `if`, an otherwise an
  `else`, a stop a `return`, a formula as the expression a person writes. Nothing is interpreted while the
  game runs.

**Alternatives.**

- Only values in a row's slots, every calculation an entry of the menus ("speed by level, capped", "the cell
  ahead of an actor"): simpler to pick from, but CatchMe alone would need about eight one-off entries, and
  the menus would grow with every game.
- Rows as a `switch`, only the first that holds runs: flat and simple, but what should happen as well (count
  down a timer and turn) needs lists of its own, and nesting is missing.
- Conditions and actions as structured objects rather than formula text: what a view edits directly, but
  long for the simplest comparison, and harder to read in a diff and for an AI that writes rows.

**Consequences.** CatchMe's cats and mouse are rows (`examples/studio/catchme/assets`), and `actors.c` is
gone; their pictures match the hand-written CatchMe's. The game-wide clocks the cats go by (the phases of
chasing and scattering, the chili's time) and the map's cells stay C until scenes (step 3). A formula's names
have an order of meaning that the menus must show. Saved rows are part of the files' format and keep working
from one kit to the next, so the format's version (`"actor": 1`) now covers behaviour too. The rows'
formulas are C as written: a formula that overflows its type does in C what it does on the PC, bit for bit.
