# ADR-6HDRD33B: The Game view shows rows as sentences with formula fields and draws the states from their go actions

**Context.** After step 3 of the CatchMe slice ([studio-catchme-slice.md](../studio-catchme-slice.md)), a
whole game is asset files (ADR-6HDNJ4W5), but the studio showed them only as JSON text. Step 4 was to give
the studio views for actor kinds and scenes, for the person the studio is for: a pixel artist who does not
program. The rows (ADR-6HDA87MF) hold formulas as text, and that decision left open how a view edits them.
The user decided three things: actors and scenes come in one pull request; a row reads as a sentence whose
actions are picked from menus and whose conditions and values are short formula fields with completion; the
states are a list now, with a small drawing laid out by itself above it, and a graph to edit later.

**Decision.**

- The studio gets a Game view, a view of its own with an explorer (the game file, the scenes, the kinds of
  actor) and a page for the chosen file: a kind's pool, fields, hitbox, walk, look and spawn points; a scene's
  map, variables and texts; the game's scenes, pools, variables and change events; and, for a kind or a scene,
  its states and events.
- A row reads as a sentence: "if [condition] then", "otherwise if", "set [what] to [value]", "go to [state]",
  "for each [kind]". The kind of a row or an action, a state, a kind, a scene and an event are chosen from
  menus; a condition, a value, what a `set` sets and the action of a `do` are formula fields. A formula field
  offers the names the place may use as one types (the actor's fields, the variables, the states, the
  choices, the animations, the kinds of cell, the library's entries with what they do). The file keeps the
  formula's text, as ADR-6HDA87MF says.
- The states are a list beside the chosen state's settings and events, with a drawing above: a box for each
  state in the file's order, an arrow for each `go` of the rows with the condition of its row. The drawing is
  laid out each time it is shown; nothing of it is stored in the files.
- The page decides nothing the build decides. After each change the studio's server checks the files with the
  kit's asset compiler, the unsaved texts in place of the files (`POST /api/game/check`), and the page shows
  its first mistake on the row or the part it is in. The same answer gives the menus: the library's entries,
  the level files' kinds of cell and types of object, the songs and the pictures.
- The view writes an asset file in one form: JSON indented by 2, what is short on one line, and a line for each
  row of an event. The example's files are in that form, so a change in the view changes only the lines it
  changes.

**Alternatives.**

- Blocks to click together for formulas as well, with nothing to type: nothing to learn for the artist, but
  CatchMe's longer formulas (the cats' speed, the points for eating cats in a row) become large trees, and it
  is much more work.
- Text fields for everything, the file's own words with completion: the quickest to build and the closest to
  the file, but the least help for someone who does not program.
- The states as boxes and arrows to edit, the boxes placed by the person: more visual, but the places would be
  stored in the files and change in every diff, and it is the larger build. The drawing that lays itself out
  shows the same arrows now and leaves that step open.

**Consequences.** The view edits every part of CatchMe that steps 1 to 3 made files of, except the screen,
the fonts and the animations, which stay text until the build places the SNES's resources itself and the
pixel art editor comes. A mistake shows only the build's first one, as the build stops there. Renaming a state
changes the `go` actions of its file, not formulas that name it, nor other files; the check then names what
still uses the old name. The person the studio is for has not tried the view yet: what that shows goes into
the next step.
