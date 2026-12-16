# ADR-6HE5WV09: Aseprite's files are imported into sprite files without reducing their colours

**Context.** The pixel art editor's third stage (ADR-6HCXJQ9H, [studio-pixel-editor.md](../studio-pixel-editor.md))
brings Aseprite's files into the studio. An artist who draws in Aseprite has frames, layers in groups, tags with
directions, frame times in milliseconds, and colours that are indexed, RGBA or grey, with up to 256 of them.
A sprite file (ADR-6HE1YR61) has a sheet of frames 128 pixels wide, layers of one level, animations of
frames and ticks, and at most 16 colours, colour 0 transparent.

**Decision.** The Pixels view reads an `.aseprite` or `.ase` file itself, in the page, and makes a new sprite
file of it once; the Aseprite file stays as it was. The sprite file is the source from then on.

- The frames are the cells of the sheet, in their order, in sprites of a size the artist chooses among the
  ones the frames fit in (the game's other sprites' size first, the one the build takes).
- The image layers are the layers, bottom first; a layer in groups is named after them (`player/body`) and is
  shown when it and its groups are. Tilemap and reference layers are left out.
- The colours are kept exactly. An indexed file keeps its palette, the transparent colour swapped with colour
  0, or, with more than 16 colours, the ones its pixels use; an RGBA or grey file keeps the colours its pixels
  use, in its palette's order. More than 15 besides the transparent one is refused, with what to do in
  Aseprite (Sprite > Color Mode > Indexed with a palette of 16 colours).
- What a sprite cannot show is changed, and the page says so before the file is made: partly transparent
  pixels are opaque, a layer's or a cel's opacity and blend mode are dropped.
- The tags are the animations, their frames in the order the tag's direction plays them once (ping-pong goes
  there and back); a frame's time is its milliseconds in ticks of 1/60 s, the commonest of the tag's frames for
  all of them. A tag's name becomes a name C takes. A file without tags has one animation of all its frames,
  named after the file.

**Alternatives.**

- Aseprite's command line (`aseprite -b --sheet`) exporting the sheet: needs Aseprite on every machine that
  builds, and leaves the layers, tags and palette to a second file.
- The build reading `.aseprite` files as it reads sprite files: two sources for one sprite, and one the
  editor cannot draw on; a reader in the asset compiler and in the page.
- Reducing the colours to 16 on import: the artist's colours change without the artist choosing; the Pixel Lab
  converts finished pictures, and Aseprite reduces better and shows what it did.

**Consequences.** A change made in Aseprite after the import needs a new import, under a new name: making a
sprite file over an existing one is refused. The reader is the page's own (`studio/src/aseprite.ts`), tested
on files its tests write, and was tried on Aseprite's own test sprites, which are not in the repository. Frame
times that differ within a tag become one; the sprite file has one time an animation.
