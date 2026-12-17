# Map Lab

The editor of a game's levels. Open `tools/map_lab.html` in a browser, click **Open game folder**
and choose the folder with the game's `superdevkit.toml`, for example `examples/catchme`. The page
finds every `*.map.json` in it (not in `build/`) and the pictures these files name.

Chrome and Edge save into the folder. Other browsers can only read it, so Save downloads the file.
When the file was changed on disk since it was opened, Save asks before it overwrites it.

| Action | Mouse or key |
| --- | --- |
| Paint with the chosen kind | left button |
| Erase (the first kind of the list) | right button |
| Take the kind under the pointer | middle button |
| Choose a kind | click it, or `1` to `9` |
| Paint, fill | `B`, `F` |
| Choose a layer: objects, level, behind | `O`, `L`, `K`, or click it |
| Show or hide a layer | its eye |
| Choose blocks for the layer behind | click one in the sheet at the left, or drag over several |
| Mirror them | `X` |
| Settings of the chosen kind, type of object or layer behind | `R` |
| The pictures | `P` |
| The colours | `C` |
| The brightness alone, as greys | `V` |
| Name and size of the level, a new one, a copy, delete | **Level...** |
| A new level file | **New file** (Chrome and Edge) |
| Choose a level | the list at the top, when the file has several |
| Place an object (a wave, a checkpoint) | in the layer Objects: its type, then click an empty place; the new one is like the last chosen. One that a level has exactly once (CatchMe's mouse) moves there |
| Choose, move an object | in the layer Objects: click it, drag it. Of several in one place the one of the chosen type; a type with one object has it chosen at once |
| Change a chosen object | its fields at the left |
| Delete an object | right button, or `Del` |
| Change a number of the level | the fields below the kinds; `Enter` takes it over |
| Undo, redo | `Ctrl+Z`, `Ctrl+Y` or `Ctrl+Shift+Z` |
| Grid on or off | `G` |
| Save | `Ctrl+S` |

Some kinds exist once in a level, such as the miner of Steinschlag. Painting one moves it, and its
count turns red when a level has none or several.

A picture changed in a paint program shows up when you come back to the page, and so does a level file
changed in a text editor, as long as the page has no unsaved changes (Chrome and Edge). Keep a picture
indexed, with its palette: `superdevkit build` reads that.

The layer behind a level moves as in the game while you scroll: the left edge of the view is the
camera. Er-Tüp's stage 3 is a mode 7 picture without cells, so its level file has waves and
checkpoints on empty ground. A wave comes in when the right edge of the screen reaches it; a
checkpoint is the camera's left edge.

CatchMe's objects are the mouse, its four cats and the cheese, each a type of its own with one object. `wait` is
how many frames a cat stays in the house, `corner` where it goes when it does not chase; one that starts
outside the house chases at once. The white and the brown cat start in the same place, and the cheese lies where
the mouse starts: choose a type at the left to see its object in front.

The rest of a maze follows from its cells, so it can be painted freely: the house is what lies
below the door, and a row that is open on both sides is a tunnel. The house needs walls around it and the door in
its roof. A second level is a second maze: they take turns. All have 16 x 13 cells.

## Layers

The list at the left has the layers of the level file, the one in front first: the objects, the level
with its kinds of cell, and the layer behind. One edits the chosen one; the others are dimmed where
they would be in the way. A hidden layer cannot be changed.

The layer behind is painted where it is seen, with blocks of its picture's sheet. A picture repeats, so
a block appears in every repetition at once. Several blocks chosen together are one stamp, and
dragging repeats it. The right button lays block 0, the middle one takes the block under the pointer.
Where the level has several pictures, a click on another one opens its sheet first and paints nothing.

## Auto-tiling

**Settings** shows how the chosen kind is drawn. "Draw it with rules" turns its blocks into rules that
draw the same; from there one adds corners, sides and variants. The first rule that fits a cell draws
it, so special cases stand above general ones; the status line names the rule of the cell under the
pointer.

A rule is a pattern of the cell and its eight neighbours. A click on a neighbour goes from anything
(blank) to one that joins (`+`) to one that does not (`−`). Beyond the level's edge the kind goes on. The
arrows `↔` and `↕` let the rule fit mirrored as well, and then draw the block mirrored, which costs no
tiles on the SNES: one corner block does for two corners, or four. A rule with several blocks
scatters them over its cells. "Joins also" lists other kinds that count as the same, such as the stone
a floor runs into.

Rules choose whole blocks. A wall like CatchMe's, whose 8 x 8 tiles each join on their own, has its
16 `edges` instead.

## Colours

On the SNES a tile holds numbers, and a palette of 16 colours says what they mean. So the same tiles make another
place with another palette, which costs 32 bytes.

**Colours** lists the palettes of the open level, named after the pictures they come from. "Change these"
gives the level a copy to change; the picture and the other levels keep theirs. The sliders change the hue,
saturation and brightness of all colours but 0, or of those marked by a click. One marked colour can be
chosen by itself. Every colour becomes one the SNES has (5 bits each for red, green and blue).

A kind of cell or a picture behind can have a palette of its own as well, in its settings under "Colours":
two kinds with the same blocks, one of them in other colours, or a second room with the same wall.
A layer on the SNES has eight palettes, so a game says how many it has room for.

**Greys** shows only how bright everything is. What the player can hit should still stand out from the wall
behind.

The colours of a picture itself are changed in a paint program. An object has the colours of its picture, or
those of another one: CatchMe draws four cats with one sprite and a PNG of colours for each. "Colours" in the
settings of its type or choice names that picture; it only has to hold the palette, so a strip of 16 x 1 pixels will do.

## New pictures, kinds, sprites and levels

1. **Pictures** lists the sheets of the level file. "From the game's folder" adds a PNG that is there;
   "From elsewhere", or dropping a PNG on the page, copies it into `assets/` first. The list says what the
   game could not use (no palette, a size that is no multiple of 8) and whether `superdevkit.toml` lacks
   the picture. The page does not write into `superdevkit.toml`.
2. **Add a kind**, in the layer Level, makes a kind of cell. Its sheet and block are chosen in the settings;
   it starts with the game's own keys of the kind chosen before, such as `solid`.
3. **Add a type**, in the layer Objects, makes a type of object with a sprite. A new enemy of Er-Tüp is a
   choice instead: the settings of `wave`, "Add a choice" at the field `enemy`, then its sheet and its
   blocks. Dragging over several blocks takes a larger sprite.
   A new file belongs into `superdevkit.toml` under `[levels]`; until it is there, the line at the top says so.
4. **Add a layer** is there while the file has no objects or no layer behind.

A deleted kind leaves the first kind in its cells, a deleted type takes its objects with it, and cutting a level
drops the objects outside. Undo brings all of it back. A change the format does not allow is refused, and the
status line says why.

The editor knows only how things look. A new enemy or kind does nothing in the game until the game's code
knows it.

What this page cannot do: add numbers every level has (`values`), make a wall of 16 `edges`, or order the
kinds. Edit the file for that, or use the Maps view of the studio (`superdevkit studio`), which does all of
it (its panel: Settings, Pictures, Colours, Level).

## From the level file into the game

`superdevkit.toml` lists the level files:

```toml
[levels]
maps = ["assets/stage1.map.json", { map = "assets/caves-2.map.json", name = "caves" }]
```

Save in the page, then `superdevkit run`: the build makes `build/gen/stage1.h` from each, and the game
its tables from that. `superdevkit map assets/stage1.map.json stage1 out_dir` converts one by hand.

The header has only macros, so a game pays for what it uses
([why](../docs/adr/6H6C4G77-superdevkit-build-makes-a-header-of-macros-from-a.md)). A grid is an
initializer; a list calls `X` once for each entry:

```c
#include "stage1.h"

static const uint8_t STAGE[STAGE1_LEVEL_COUNT][STAGE1_HEIGHT][STAGE1_WIDTH] = STAGE1_LOOKS;

#define WAVE(level, x, y, enemy, count, param, drop) { (x) / 16, E_##enemy, (y) / 16, count, param, I_##drop },
static const Wave WAVES[] = { STAGE1_WAVE_LIST(WAVE) };
```

| Macro | Holds |
| --- | --- |
| `STAGE1_WIDTH`, `STAGE1_HEIGHT`, `STAGE1_CELL` | the size of the grids in cells, the one of the largest level, and of a cell in pixels |
| `STAGE1_LEVEL_COUNT`, `STAGE1_LEVEL_LIST(X)` | the levels: name, width, height, their `values` |
| `STAGE1_KIND_COUNT`, `STAGE1_KIND_LIST(X)` | the kinds of cell: name, palette (`NONE` without a sheet), then the game's own keys (numbers, `true` as 1; a kind without the key has 0) |
| `STAGE1_CELLS` | the kind of every cell, `[level][row][column]`, a number into the kinds |
| `STAGE1_LOOK_COUNT`, `STAGE1_LOOK_LIST(X)` | every look that occurs: kind, sheet and palette (`NONE` for the backdrop), block, mirrored in x, in y, then the kind's own keys |
| `STAGE1_LOOKS` | the look of every cell, as the page shows it, a number into the looks |
| `STAGE1_WAVE_COUNT`, `STAGE1_WAVE_LIST(X)` | the objects of type `wave`: level, `x`, `y` (a `line` has none), their fields; from left to right in each level |
| `STAGE1_BEHIND_COUNT`, `STAGE1_BEHIND_LIST(X)` | the pictures behind: from which cell on, sheet, palette |
| `STAGE1_BEHIND`, `STAGE1_BEHIND_WIDTH`, `STAGE1_BEHIND_HEIGHT` | their blocks, `[picture][row][column]`, with bit 7 set for a mirrored one |
| `STAGE1_PALETTE_COUNT`, `STAGE1_PALETTE_LIST(X)` | the palettes the kinds and the pictures behind name, in this order |
| `STAGE1_PALETTES` | their colours in every level, `uint16_t [level][palette][16]`, ready for `sdevkit_cgram_copy`. Missing when a picture has no palette of 16 colours |

The comment above each macro names the arguments of its `X`. Names become identifiers in capitals, `beer tap`
`BEER_TAP`. A game that joins them to its own names (`E_##enemy`) does not compile with a name it does not
know, so after adding an enemy here, add `E_...` there. The looks are missing when a kind has `tiles` or `edges`:
CatchMe draws its walls itself, since it changes cells while it runs.

`CELLS` suits a game whose cells change (CatchMe, Steinschlag), `LOOKS` one whose level stays as it is (Er-Tüp).

## The level file

```json
{
  "map_lab": 1,
  "cell": 16,
  "sheets": { "maze": "assets/maze_gfx.png" },
  "kinds": [
    { "char": " ", "name": "empty" },
    { "char": "#", "name": "wall", "sheet": "maze", "edges": 1 },
    { "char": "o", "name": "chili", "sheet": "maze", "tiles": [20, 21, 22, 23] }
  ],
  "levels": [
    { "name": "maze", "rows": ["####", "#o #", "####"] }
  ]
}
```

| Key | Meaning |
| --- | --- |
| `map_lab` | the version of the format, 1 |
| `cell` | the width and height of a cell in pixels, a multiple of 8 up to 64 |
| `sheets` | the pictures with the tiles, by name; paths from the game's folder. Tiles are 8 x 8 and counted from 0 in reading order, as `superdevkit png tiles` does. Colour 0 of the first sheet is the backdrop. A sheet may be a sprite file (`*.sprite.json`): its shown layers flattened, in its colours (ADR-6HFKQTGA); this page does not read those, the studio's Maps view does |
| `kinds` | what a cell can be; the first one is what erasing leaves |
| `char` | the kind's character in `rows`, one of ASCII |
| `tiles` | a cell that always looks the same: its 8 x 8 tiles in reading order, `null` for none |
| `edges` | a cell that joins its neighbours: the first of 16 tiles of the sheet. Each 8 x 8 tile of the cell takes this number plus 1 when the tile above is of the same kind, 2 right, 4 below, 8 left. Outside the level nothing is of the same kind |
| `unique` | `true` for a kind that a level has exactly once |
| `palettes` | sets of up to 16 colours by name, `{ "moss": ["#08060c", "#101c14"] }`; colour 0 is transparent. The name of a sheet stands for its picture's own colours |
| `palette` | of a kind or a picture behind: its palette, when not its sheet's |
| `values` | the numbers every level has, each with its smallest and largest, such as `{ "seconds": [1, 255] }`; a level gives its own in its `values`, `{ "seconds": 150 }` |
| `blocks` | a cell that is one piece of the sheet as large as a cell, counted from 0 in reading order: `[7]`; or three, `[4, 5, 6]`: the top where the kind begins, the bottom where it ends, the middle between. Beyond the level's edge the kind goes on |
| `auto` | a cell drawn by rules, see below |
| `joins` | the names of other kinds that count as the same kind for `edges`, `blocks` and `auto` |
| `behind` | the layer behind: its `speed` (0.5: half the level's) and its `pictures`, each from a cell of the level on (`from`), with its `sheet` and `rows` of blocks, `m` for mirrored. A picture repeats |
| `objects` | the types of object, see below; a level lists its own in its `objects`, each with its `type`, `x` and `y` in pixels of the level, and its fields |
| `levels` | the levels; `rows` has one text a row, all of the same length. `palettes` puts other palettes in the place of some, `{ "cave_a": "moss" }` |

The picture of a kind need not be the one of the game: Steinschlag shows the closed exit as steel, its
level file names the open one so that it can be found. A kind with none of `tiles`, `edges`, `blocks` and `auto` shows the backdrop. Keys not listed here are kept when the
page saves.

A kind with rules, here a floor with a corner block that is mirrored for the right side, a top, and two
variants of its inside:

```json
{
  "char": "=", "name": "floor", "sheet": "stage_bar", "joins": ["stone"],
  "auto": [
    { "around": "?-? -+? ???", "blocks": [4], "mirror": "x" },
    { "around": "?-? ?+? ???", "blocks": [1] },
    { "around": "??? ?+? ???", "blocks": [2, 2, 2, 3] }
  ]
}
```

| Key | Meaning |
| --- | --- |
| `around` | the three rows of the pattern: `+` joins, `-` does not, `?` anything; the cell itself is the `+` in the middle |
| `blocks` | the block, or several to choose from; one that is listed more often comes more often |
| `mirror` | `x`, `y` or `xy`: the rule also fits mirrored left to right, top to bottom, or both ways, tried in the order plain, `x`, `y`, both |

The first rule that fits counts; where none fits the cell shows the backdrop. Which of several blocks a
cell gets depends only on its place, so it stays the same until the rule changes (`variant` in the page).

A type of object, here the waves of Er-Tüp, shortened:

```json
"objects": {
  "wave": {
    "snap": 16, "count": [1, 255], "picture": "enemy", "repeat": "count", "carries": "drop",
    "fields": {
      "enemy": { "fly": { "sheet": "sprites_b", "block": 12, "gap": 12 } },
      "count": [1, 10],
      "drop": { "none": {}, "sekt": { "sheet": "sprites_a", "block": 28 } }
    }
  },
  "checkpoint": { "snap": 8, "count": [5, 5], "line": true }
}
```

| Key | Meaning |
| --- | --- |
| `snap` | the grid objects of this type land on, in pixels; two numbers when it differs across and down, `[8, 16]` |
| `count` | how many a level may have, smallest and largest; outside it the count turns red |
| `line` | `true`: the object is a place along the level, with an `x` only |
| `fields` | the settings of an object: two numbers (smallest, largest), or the choices by name |
| `sheet`, `block`, `size`, `palette` | the picture of a choice, or of the type itself when no field is its `picture`: a block, or `size` blocks wide and high (`[2, 2]`). `palette` names another sheet whose colours it has. Only the page uses these: which tiles and palettes a sprite has is up to the game |
| `picture` | the field whose choice is the picture of the object |
| `repeat` | the field that says how often the picture is repeated to the right, `gap` pixels apart |
| `carries` | the field whose picture is shown above the object |

The page keeps the objects of a level in the order of their types, then from left to right.
