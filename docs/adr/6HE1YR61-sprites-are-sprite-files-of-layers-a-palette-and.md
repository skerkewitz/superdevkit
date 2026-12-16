# ADR-6HE1YR61: Sprites are sprite files of layers, a palette and animations, which the asset compiler flattens into the sheet

**Context.** The studio gets a pixel art editor after the asset model's first slice (ADR-6HCXJQ9H), which said
its files are the studio's own: PNG for the pixels, text for layers, frames and tags. After the slice, CatchMe's
sprites are a picture of `[graphics]` (an indexed PNG of 16 x 16 cells) and an animation file
(`sprites.anim.json`) that names animations as lists of its cells. The editor needed a place for layers, and a
choice of how it handles colours. The user decided both, and that the first pull request holds the plan, drawing,
and the frames and animations ([studio-pixel-editor.md](../studio-pixel-editor.md)).

**Decision.**

- A sprite file, `NAME.sprite.json`, is an asset file of its own: the sprites' size, their palette (`"#rrggbb"`,
  1 to 16 colours, colour 0 the transparent one), the layers, the bottom one first, each an indexed PNG of the
  whole sheet with a name and whether it is shown, and the animations as an animation file has them.
- The asset compiler reads it with the other asset files, flattens the shown layers (the upper over the lower
  where its pixel is not 0) into `build/gen/sprites/NAME.png` with the file's colours, and the build converts that
  as a picture of `[graphics] tiles` called NAME, which the screen names and `superdevkit.toml` does not list. So
  the asset compiler runs before the pictures are converted.
- The editor draws indexed, as every picture of the kit is: a pixel is the number of a colour, and a colour is
  set in the SNES's 5 bits a channel. A sheet can be shown in another palette strip of the project. The SNES's
  other rules (16 colours for a 4-bit tile, tiles, VRAM) stay the build's to check, as ADR-6HCXJQ9H says.
- Animation files stay, for a sheet of `[graphics]` drawn with any tool. CatchMe's sprites are a sprite file of
  one layer, the old picture.

**Alternatives.**

- The sheet stays the file the build reads, with the editor's layers in a folder beside it and the animations
  in the animation file: nothing in the build changes and other tools keep working on the sheet, but the
  flattened sheet and its layers are two copies of the same pixels, which can drift apart when one is edited
  elsewhere.
- Free colours (RGBA), reduced to the SNES's by the build or by an export: freer for sketching, but the files
  stop being the indexed pictures the build takes, and the reduction surprises the artist.

**Consequences.** The build of a project with sprite files writes a picture of its own into `build/gen` and
converts it; a sprite file's name is a picture's name, so no picture of `[graphics]` may have it. CatchMe's
sprites are called `sprites` now, not `sprites_gfx`, and its C names them so; the pictures the game shows are the
same. The layers' PNGs carry the file's palette too, so other tools show them, but the build takes the colours
from the file. A level file still names PNGs as its sheets, so the Map Lab shows a sprite file's objects with one
of its layers. Aseprite's files come in by import (ADR-6HCXJQ9H), into a sprite file.
