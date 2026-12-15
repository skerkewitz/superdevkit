# ADR-6H6H47N1: A level file has palettes of its own, and a level can show the same tiles in other colours

**Context.** A picture of tiles brought its colours along: one sheet, one palette. On the SNES the
two are apart: a tile holds numbers from 0 to 15, and the map entry says which palette they mean. A game gets a
second place out of the same tiles for 32 bytes. In the Map Lab that was neither to be seen nor
to be made.

**Decision.**

- A level file can hold palettes by name (`palettes`), each up to 16 colours as `#rrggbb`. The name
  of a sheet stands for the colours of its picture, so nothing changes for a file without any.
- A kind of cell and a picture behind can name a palette. Without one they have their sheet's.
- A level can put one palette in the place of another (`"palettes": { "cave_a": "moss" }`). Its kinds
  stay the same, so a whole level gets another look with one line.
- An object's picture can have the colours of another sheet, as CatchMe's cats have: one sprite, a PNG of
  colours each. It cannot name a palette of the level file, and a level replaces none: sprites have
  palettes apart from the layers', which the game loads from its PNGs, so the page would show colours the game does not.
- The page recolours by the colour numbers of the PNG, which it reads itself, and changes only
  palettes of the level file. It does not write into pictures.
- The build resolves it ([ADR-6H6C4G77](6H6C4G77-superdevkit-build-makes-a-header-of-macros-from-a.md)): the
  header lists the palettes in use and has their colours for every level (`NAME_PALETTES`), and each look
  names its palette. Where a palette goes in CGRAM is the game's business.

**Alternatives.**

- A PNG for every set of colours: the same tiles would be in the ROM, in VRAM and in the paint program
  several times.
- Palettes as files of their own (`.png` strips, `.pal`): good for sharing between level files, but the page would have
  to edit several files at once, and undo and saving would span them. A later version can add it.
- A palette for each cell, as the SNES can have: one would paint colours cell by cell. A second kind
  with another palette does the same and has a name.

**Consequences.** Steinschlag's caves 2 and 3 have colours of their own with the same tiles. CatchMe, Steinschlag and
Er-Tüp load their palettes from the level file's header, so a colour changed in the page is in the game with the next
build. Er-Tüp numbers its palettes in the order of the list, up to seven a stage; its boss uses palette 7.
Only indexed PNGs with
colours 0 to 15 can be recoloured.
