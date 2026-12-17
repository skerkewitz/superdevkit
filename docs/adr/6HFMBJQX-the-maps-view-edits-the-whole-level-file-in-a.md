# ADR-6HFMBJQX: The Maps view edits the whole level file in a panel and leaves the verdict to the server

**Context.** The fourth stage of the Map Lab in the studio (ADR-6HBMHPER) brings what was left in
`tools/map_lab.html`: the rules of auto-tiling, the colours, new pictures, kinds, types and levels. The page
also could not make three things, which had to be typed into the file: the numbers every level has (`values`),
a wall of 16 `edges`, and the order of the kinds. `tools/map_lab.html` checks every change with its own copy
of the converter's checks (`check`) and takes back one the copy refuses. The studio has no such copy: the
server answers every change with the kit's converter's verdict (ADR-6HBMHPER).

**Decision.**

- A panel at the right of the Lab (Settings, Pictures, Colours, Level; keys R, P, C) edits the whole file: the
  chosen kind (its name, character, keys of the game, colours, its place in the list, and how it is drawn:
  one block, rules of auto-tiling, 16 edges from a tile, or nothing), the chosen type of object (grid, count,
  line, picture, fields and choices with their pictures), the picture behind's colours, the file's pictures
  (from the project, or a PNG from elsewhere copied into the first folder of `[assets]`), the palettes of the
  open level, the level's name and size, new, copied, moved and deleted levels, and the numbers every level
  has. The explorer makes a new level file. V shows the level as greys.
- The panel refuses only what it knows to be wrong without the converter: a name or a character that is
  taken, a name that is no C name where the header needs one, the last level or the last choice deleted.
  Everything else becomes the file, one step of undo, and the converter's verdict above the level says
  whether the build takes it, with a link to the line, as for painting.
- The edits are functions on the document (`studio/src/mapEdit.ts`), tested without the page.

**Alternatives.**

- The page's own copy of the converter's checks, refusing a change as `tools/map_lab.html` does: a second
  copy of the rules, which ADR-6HB88C5F wants gone, and a change refused without the file showing why.
- Asking the server before a change is taken: a round trip for every click of a rule's pattern, for nothing
  the verdict above the level would not show a moment later.

**Consequences.** A change the converter refuses stays in the file until it is undone or corrected, and the
build says why, as a cell painted where the format does not allow it does. The studio makes everything a
level file holds; when `tools/map_lab.html` goes is still open: the release ships the studio
(ADR-6HEFQG2N), and the page still opens a game's folder in a browser without the kit.
