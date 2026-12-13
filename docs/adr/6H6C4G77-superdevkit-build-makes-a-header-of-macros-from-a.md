# ADR-6H6C4G77: superdevkit build makes a header of macros from a level file, and the game its tables from them

**Context.** The Map Lab edits level files ([ADR-6H5QC81Y](6H5QC81Y-a-level-is-a-json-file-that-the-map-lab-edits-a.md)),
and the games kept a second copy of the same levels in C. The build had to carry the levels into the
game. Each of the three examples wants them in another form: CatchMe and Steinschlag copy kinds of cell into
RAM and change them while they run, Er-Tüp reads map entries column by column from the ROM and
has waves as small structs. dampf keeps a constant table in the ROM even when nothing reads it.

**Decision.**

- `[levels] maps` in `superdevkit.toml` lists the level files. The build converts each into one
  header in `build/gen`, `stage1.map.json` into `stage1.h`; `superdevkit map` does one by hand.
- The header has macros only. Grids are initializers: the kind of every cell (`STAGE1_CELLS`), its
  look (`STAGE1_LOOKS`) and the pictures behind (`STAGE1_BEHIND`). Everything else is a list with
  one `X(...)` an entry: kinds, looks, levels with their numbers, each type of object, the pictures
  behind, the palettes. The game defines `X` and gets the table it needs, in its own types.
- The build applies the rules of the kinds (`blocks`, `auto`, `joins`) and numbers the looks that
  occur. A game that does not change its cells needs no code for auto-tiling. A file with a kind of
  8 x 8 tiles (`tiles`, `edges`) gets no looks: such a cell is no single block of a sheet.
- Names of the file become identifiers in capitals (`beer tap`: `BEER_TAP`), which the game joins to its
  own (`E_##enemy`). A name the game does not know is an error of the compiler, at the list's line.
- The converter checks what the page checks and stops with the file and the line.

**Alternatives.**

- C tables in a fixed form (`stage1.c`): every game pays ROM for the tables it does not use, and
  copies the others into its own form at run time.
- A binary file for `#embed`: the numbers of kinds, sheets and fields would be an agreement
  between file and code that nothing checks.
- The game's layout described in `superdevkit.toml` or the level file (which fields, which types,
  which order): a second language for what C initializers say already.
- The kit plays the level, with a library for maps and scrolling: the three games draw and scroll in three
  ways, and the kit's core is the hardware, not an engine.

**Consequences.** The levels are no longer in the C source, and a level saved in the Map Lab is in
the game with the next build. The three examples play as before, tick for tick, and need slightly
less time per tick: Er-Tüp's columns look up one number a cell, where they compared each with its
neighbours. The rules exist twice, in the page and in `MapToC`; a test of the Lab
compares them over levels without any order. A grid has the size of the largest level of its file, and a
smaller level is filled with the first kind. At most 256 looks fit into a file, and 128 blocks of a sheet into the layer behind.
