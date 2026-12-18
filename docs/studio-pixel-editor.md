# The studio's pixel art editor: the plan

Status: plan, 2026-12-16; stages 1 and 2 done, in one pull request (what they found is
[below](#what-stages-1-and-2-found)), stage 3 ([what it found](#what-stage-3-found)) and stage 4
([what it found](#what-stage-4-found)). The studio gets a pixel art editor of its own (ADR-6HCXJQ9H), after the asset model's first slice ([studio-catchme-slice.md](studio-catchme-slice.md)), with
Aseprite's features as its model and the studio's look. This page says what it draws, which files it keeps,
what the build makes of them, and the stages it is built in.

## What it draws

- **Sprites:** a sprite file holds a sheet of frames of one size, drawn in layers, with the animations made of
  its frames. CatchMe's mouse, cats and cheese are one sprite file. The build flattens the layers into the
  sheet the SNES gets and takes the animations from the file; a sprite file is today's animation file
  (`NAME.anim.json`) with its pictures inside.
- **Pictures:** any indexed PNG of the project, drawn as one layer with its own palette: a background's tiles
  (CatchMe's maze with its font), a palette strip (`pal_ginger.png`).

The colours are indexed, as in Aseprite's indexed mode and in every picture the build takes today: a pixel is a
number into the picture's palette, and a colour of the palette is picked in the SNES's colours, 5 bits a
channel. A sheet can be shown in another palette of the project (a palette strip), as the SNES shows one sheet
in several palettes. Drawing is free otherwise: the editor does not hold the artist to the SNES's rules; the
build checks them and says where a picture breaks one (ADR-6HCXJQ9H).

## The sprite file

The format is in [studio-asset-files.md](studio-asset-files.md#sprite-files) with the other asset files
(ADR-6HE1YR61). In short:

```json
{
  "sprite": 1,
  "size": 16,
  "palette": [
    "#000000",
    "#f8f8f8"
  ],
  "layers": [{ "name": "art", "png": "assets/sprites.png" }, { "name": "shadow", "png": "assets/sprites.shadow.png" }],
  "animations": {
    "mouse_right": { "frames": [0, 1], "time": 8 },
    "cheese": { "frames": [22] }
  }
}
```

| Key | Meaning |
| --- | --- |
| `size` | a frame's width and height in pixels: 8, 16, 32 or 64, as an animation file's `size` |
| `first` | the sheet's first tile among the sprites' 512 (0 if not given), as an animation file's |
| `palette` | the colours, `#rrggbb`, colour 0 the transparent one; at most 16 for the SNES's sprites (the build checks) |
| `layers` | the layers, the bottom one first: `name`, `png` (an indexed PNG of the whole sheet of that layer, its path relative to the project's folder, as every path of the asset files), `shown` (`false` leaves it out of the sheet) |
| `animations` | as an animation file's: `frames`, cells of the sheet numbered row by row from 0, and `time` |

Every layer's picture is the sheet, as high as its rows of frames; a sheet of sprites larger than 8 x 8 is 128
pixels wide, as the SNES takes their tiles from rows of 16 tiles. All layers of a file have the same size. A
pixel is its colour's number; 0 is transparent, and a layer's pixel that is not 0 covers the layers below it.
The layers' PNGs carry the file's palette too, so any tool shows them right, but the build reads the colours
from the file. The palette and the animations are text, so a change shows in a diff; the pixels are PNGs.

## What the build makes

The asset compiler (`superdevkit-game`) reads the sprite files with the other asset files, checks them, and
writes each one's sheet, the shown layers flattened, as an indexed PNG with the file's palette into
`build/gen/sprites/NAME.png`. The build then converts it as a picture of `[graphics] tiles` called NAME: the
game file's screen names it (`"sprites": { "tiles": "sprites" }`), and `superdevkit.toml` does not list it.
The animations are the file's, as an animation file's are. So the asset compiler runs first, before the
pictures are converted (`superdevkit build --plan` shows the order), and a sheet's conversion needs the sprite
file, not the PNG, for `--dry-run`. CatchMe's sheet of one layer is the picture it was made of, so its tiles and
palette are the same bytes as before.

## The editor

A tab of the Project view for each sprite file or picture, opened from the project's assets, which list them
(ADR-6HJ8MJZV; until then a view of the studio, Pixels, with its own explorer), in the studio's style:

- the canvas: a sprite's frame, or the whole picture, zoomed by whole steps, with a grid of pixels when it is
  large, and one of 8 x 8 tiles; the frames of the animation before and after it faintly (onion skin);
- the tools: pencil (B; a stroke keeps lines a pixel wide, as Aseprite's pixel-perfect mode), eraser (E), fill
  (G), line (L), rectangle (U), picker (I); the left button draws with one colour, the right one with another
  (X swaps them);
- the palette: the colours as swatches, each changed in SNES colours (0 to 31 a channel), one added or the last
  unused one taken away; the palette strip of the project the sheet is shown in;
- the frames: the sheet's frames in a strip below the canvas, the one drawn chosen there or with `,` and `.`;
  a row of frames added;
- the animations: their list, the frames of the chosen one marked in the strip, its frames and time changed
  beside, and it played as the game plays it, 60 ticks a second;
- the layers: their list, the one drawn on, shown or hidden, added, moved, taken away (its PNG stays on disk);
- undo and redo of every stroke and change (Ctrl+Z, Ctrl+Y), and Save (Ctrl+S), which writes the sprite file
  and the layers' PNGs that changed.

The Game view's page of a sprite file lists its animations and opens its tab. Whether the build takes the file is
that view's check: the editor checks nothing the build checks.

## The stages

Each stage is a pull request.

1. **Drawing** (done, with 2 in one pull request). The plan, the sprite file in the build (CatchMe's sprites
   are one, its other pictures stay the plain CatchMe's), the Pixels view (now a tab for each file, ADR-6HJ8MJZV): pictures and sprite files drawn with
   the tools, the palette, zoom and grids, undo, save.
2. **Frames and animations** (done). The frame strip, the animations of a sprite file edited and played, onion
   skin, the layers.
3. **Aseprite's files** (done). An `.aseprite` file imported as a sprite file: its layers, frames, tags and
   palette, its colours kept as they are (ADR-6HE5WV09).
4. **Selections and the rest** (done): selecting, moving and flipping pixels, copy and paste, shading, a pencil
   of more than one pixel, frames moved and removed, the animation played on the canvas.

What the artist who tries it asks for decides what comes after stage 4.

## What is likely to show up

- How a 128-pixel sheet of frames feels to someone used to Aseprite's timeline, where a frame is not a place
  on a sheet.
- Whether one palette per sprite file is enough: CatchMe's cats are one sheet in five palettes, which the game
  file chooses, not the sprite file.
- What becomes of the Pixel Lab, which converts a finished picture into an indexed one; ADR-6HCXJQ9H decides
  that once the editor exists.

## What stages 1 and 2 found

- CatchMe's sprites moved into a sprite file without a change to what the build makes, but for the picture's
  name (`sprites`, before `sprites_gfx`): the sheet of one layer is the old picture, and `StudioExamplesTest`
  still finds the plain game's pictures.
- A level file's `sheets` name PNGs, and the Map Lab shows its objects with them. CatchMe's named the art
  layer, `assets/sprites.png`: with more layers the Map Lab would show only that one. Since then a sheet may be
  a sprite file, flattened as the build flattens it, and CatchMe's level file names its sprite file
  (ADR-6HFKQTGA).
- The palette strips (`pal_*.png`) are pictures of their own, 16 x 1 pixels. The editor shows a sheet in any
  of them, and draws on them as on any picture, a pixel a colour: a palette of the game's own, with names,
  would be easier for the artist, and belongs to the build making the SNES's resources itself.
- Renaming an animation does not follow its uses in the actor files; the Game view's check names them, as for
  a state.
- The editor takes the colours of a sprite file from the file, not from its layers' PNGs; it writes the file's
  palette into every layer when the colours change, so that any tool shows the layers right.
- The person the studio is for has not drawn with it yet.

## What stage 3 found

- The project's assets list its Aseprite files (the Pixels view did until ADR-6HJ8MJZV); opening one shows what it becomes (the files, the
  sprites' size, the colours, the animations, the frames) and what changes on the way, before anything is
  written. Aseprite's own test sprites (indexed, RGBA, groups, linked cels, tags in every direction, a tilemap)
  read as Aseprite shows them.
- The first try made sprites of the smallest size the frames fit in: 8 x 8 for a sprite of 4 x 4, and the
  Game view's check refused the game, whose sprites are 16 x 16. The size is chosen now, the game's first.
- An import is made once; making it again over the sprite file it made is refused. If the artist keeps drawing
  in Aseprite, importing again into the same sprite file (keeping its animations' uses) is the next thing to
  build.
- Frame times differ within a tag in Aseprite and not in a sprite file; the commonest wins, and the page says
  so.

## What stage 4 found

- The tools and keys are Aseprite's where it has them: select (M), move (V), Ctrl+C, X, V, A and D, Delete,
  Esc, Shift+H and Shift+V to flip, Enter to play. Shading (D) and the pencil's size (`[` and `]`) have no
  plain key in Aseprite; they took free ones.
- Pasted or moved pixels float over the layer as it was beneath them, as in Aseprite: moved again, they leave
  it as it was. A selection is a rectangle of the frame and stays where it is from frame to frame; it is not
  in the undo history.
- Shading steps along the palette between the first and the second colour, so it needs a palette in the order
  of a ramp; CatchMe's runs dark to light. Aseprite's shading takes any colours the artist picks: if the
  artist asks for it, the ramp becomes a choice of colours.
- A frame moved or removed takes the animations with it. An actor that shows an animation without `time` by
  its own `frame` counts within the animation: a frame removed from such an animation moves what it shows, and
  the Game view's check does not see it. The editor says so before it removes a used frame.
- The tool bar is longer now and wraps on a narrow window.
