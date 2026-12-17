# ADR-6HFKQTGA: A level's sheet may be a sprite file, whose colours and flattened layers it takes

**Context.** A level file names its pictures in `sheets`, PNGs the converters (`superdevkit map` in Java,
`superdevkit-map` in Rust, ADR-6HBMHPER) read for their size and colours, and the Maps view draws the cells,
the layer behind and the objects with. Since sprite files (ADR-6HE1YR61) a sheet of sprites is drawn in layers,
and the build makes its sheet by flattening the shown ones. CatchMe's level file named the art layer's PNG to
show its objects; with a second layer the Maps view would have shown only the first (ADR-6HEG22RP left this
for the fourth stage).

**Decision.** An entry of `sheets` may name a sprite file (`*.sprite.json`) instead of a PNG.

- The converters take of it what they take of a PNG: its colours (the file's `palette`, a sheet of its own
  colours) and its size, which is its first layer's; the asset compiler checks the rest of the file, as it does
  for the build. Both say the same when the file lacks a palette or layers, or a layer's PNG is missing.
- The studio's picture of a sprite file (`GET /api/map/picture`) is its sheet: the shown layers flattened as
  the asset compiler flattens them, in the file's colours. A test holds the two flattenings to each other.
- CatchMe's level file names `assets/sprites.sprite.json`; its header is unchanged.

**Alternatives.**

- The converters read the PNG the asset compiler writes into `build/gen/sprites/`: no reader of sprite files in
  the Java, but `superdevkit map` on its own and the studio before a build would find nothing.
- The level names the flattened sheet's place in `build/gen`: a level file that points into build output.

**Consequences.** `tools/map_lab.html` does not read sprite files; a level file that names one is edited in the
studio's Maps view. The Java converter has a small reader of sprite files next to the asset compiler's, held to
the Rust one by `studioMapDiff`, which now also runs on the studio's examples.
