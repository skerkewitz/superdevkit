# ADR-6H5QC81Y: A level is a JSON file that the Map Lab edits, a grid of kinds of cell with the rule how each is drawn

**Context.** The examples with levels each keep them in their own way: CatchMe's maze and
Er-Tüp's stages are text in C, Steinschlag's caves come from a fixed seed plus lists of walls and
beetles. Their code picks the tiles: CatchMe's walls by their four neighbours, Er-Tüp's blocks by
the cell above and below, Steinschlag's cells one tile a kind. The kit had no editor for levels.

**Decision.**

- `tools/map_lab.html` edits levels: a page without network or libraries, as the other labs are.
- The source of a level is a file `*.map.json` in the game's folder. The page loads it and saves
  it; it exports nothing else. A level is a list of texts, one character a cell, so a person
  and an agent can read and change it without the page, and a diff shows the changed row.
- The file holds what a cell is (its kind), and the kind holds the rule how it is drawn. The
  level does not hold tiles. The page applies the rule, so it shows what the game draws.
- A kind can be drawn by rules (`auto`), as LDtk's auto-layers are: the first pattern of the cell and its
  eight neighbours that fits chooses the block, mirrored where the rule allows it, and one of
  several by the cell's place. The patterns know only "joins" and "does not join", and the kind lists which
  others it joins.
- The page keeps the keys it does not know, so that a game or a later version can add to the file.
- `superdevkit build` makes the game's data from the file; the form is a decision of its own
  ([ADR-6H6C4G77](6H6C4G77-superdevkit-build-makes-a-header-of-macros-from-a.md)).
- Steinschlag's caves are fixed maps, the ones its seeds gave.

**Alternatives.**

- The page exports C: the level would be there twice, and the page could not read back reliably
  what was changed in the C file.
- Using LDtk itself: it has layers, auto-tiling and objects, and is the better editor for large worlds.
  It knows nothing of 8 x 8 tiles, palettes and VRAM, its files are hard to read in a diff, and a user of the kit
  would have to install it. The Map Lab takes over its layer list and its rules.
- The level holds the tile of every cell, as tile editors do: a wall would be drawn piece by piece,
  and the game, which changes cells while it runs, needs the kinds and the rules anyway.

**Consequences.** The levels of CatchMe, Steinschlag and Er-Tüp are level files. The format grows with the
games: Steinschlag brought kinds a level has once and numbers per level; Er-Tüp blocks with a top,
middle and bottom, the layer behind, and objects with fields (waves, checkpoints), whose meaning only
the game knows; CatchMe objects a level has once, the mouse, its cats and the cheese. Steinschlag no longer shows how a cave is made from a seed; Gruft has random levels.
The editor for smart objects off the tile grid ([proposal](../studio-editor-proposal.md)) stays a
separate, later idea.
