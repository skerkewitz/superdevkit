# ADR-6HDA8774: The studio's conditions and actions are annotated C functions in sdevkit/game/

**Context.** The asset model (ADR-6HCWVW94) and its brainstorm decided that the entries of the studio's
menus are C functions with a comment that declares them, so that a programmer adds an entry by writing one
function, and the kit's entries and a game's work alike. Step 2 of the CatchMe slice needed the first
entries (which way leads to a cell, a random way, whether a cell is open, where the joypad points) and a
place for them. The kit's headers have three tiers (ADR-6GEZY5ZV): the hardware (`sdevkit/`), conveniences
with a faster direct path (`sdevkit/easy/`), and reference implementations (`sdevkit/optional/`). The
entries are none of these: they exist for the rows of the asset files, though a game written in C may call
them too.

**Decision.**

- The kit's entries are headers of a fourth tier, `lib/include/sdevkit/game/`: `grid.h` (walking on a grid
  of cells, the joypad's direction) and `random.h` (a 16-bit shift register). This amends ADR-6GEZY5ZV.
  Nothing in the other tiers depends on them; they may use `sdevkit/easy/`.
- An entry is a function whose comment has a line `@studio condition|value|action name(parameters): what
  it does`: the kind of entry (a condition gives `bool`), its name in formulas, the parameters a row gives,
  and the text of the menu. A parameter of the function that the line does not name is the acting actor's
  value of that name (its cell, its direction, the walls of its state). Doxygen shows the line as a
  paragraph of its own.
- A game's own entries are functions with the same line in the headers its game file names
  (`"headers": ["catchme.h"]`); the asset compiler reads them as it reads the kit's, and the generated C
  includes them.
- Small entries are `static inline`, so a condition costs what the same test written by hand costs, and a
  behaviour's open question (which cells are open) is a function the file that includes the header defines,
  which the asset compiler writes from the asset files.

**Alternatives.**

- The entries in `sdevkit/optional/`: it holds reference implementations a game picks, and these are made
  for the rows; a newcomer would not tell the two apart.
- A list of entries in the asset compiler, in Rust, the C written from templates: no C to read and test as
  C, and a game could not add its own.
- Entries that take the actor itself (a pointer to its struct): every game's struct differs, so the C would
  need macros or a struct of the kit's, both worse to read than plain parameters.

**Consequences.** `lib/include/sdevkit/game/` grows with each behaviour and kind of game the studio learns;
each entry is measured as the console API's functions are. The `@studio` line is a format the studio's views
read (step 4), so its form is kept from one kit to the next. A header that uses the game's random numbers
needs the state defined once: `assets.c` defines it, a game without asset files defines it itself.
