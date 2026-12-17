# ADR-6HEG22RP: The Maps view draws the objects and the layer behind itself and names the actors the objects spawn

**Context.** The third of the Map Lab's four stages in the studio is the layer behind and the objects
(ADR-6HBMHPER); it waited for the asset model (ADR-6HCWVW94), whose kinds of actor are spawned from the objects
of level files (`spawn` in an actor file, [studio-asset-files.md](../studio-asset-files.md)). ADR-6HBMHPER has
the server choose the look of every cell, with the kit's converter, so that the page keeps no copy of the
rules of auto-tiling. The layer behind and the objects have no such rules: a block of the layer behind is a
number of its sheet, mirrored or not, and an object's picture is a block of a sheet named in its type or its
choice (tools/map_lab.md). The game, not the header, decides how an object looks while it runs.

**Decision.**

- The page draws the layer behind and the objects itself, from the level file and the sheets' pixels it
  already has. The server checks the file, as for the cells, and its verdict is shown as before.
- The Lab has the layers of tools/map_lab.html: objects, level, behind, each chosen to be edited, each with an
  eye. The layer behind is drawn as the game shows it, moving at its speed while the view scrolls.
- Objects are placed, moved, given their fields and removed; the layer behind is painted with stamps of its
  sheet's blocks, mirrored, filled, and given its speed, its pictures and their sizes; a level file without a
  layer behind gets one. A type of object that a level has once moves where it is placed, as a unique kind does.
- Each type of object names the kinds of actor it spawns in the game, from the project's actor files, by the
  level file's C name; the chosen object says so too, or that no kind spawns from it.
- New types of object and their pictures, the palettes of the pictures behind, and a sheet that is a sprite
  file (ADR-6HE1YR61) belong to the fourth stage.

**Alternatives.**

- The server answers with the looks of the layer behind and the objects too: one place for every look, but a
  request for what is a block's number, and the answer would have to follow a dragged object.
- The objects edited in the Game view, as the spawn points of a kind of actor: the kind's view of them, but
  without the level they lie in.

**Consequences.** A sprite file named as a level file's sheet still shows only the PNG of one layer: the
converters take PNGs. `tools/map_lab.html` keeps what the fourth stage brings (rules, colours, new pictures,
kinds, types and levels) until then. The Maps view reads the actor files when it is shown, as the Game view does.
