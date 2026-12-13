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
| Choose a level | the list at the top, when the file has several |
| Place an object (a wave, a checkpoint) | `O` or its button, then click an empty place; the new one is like the last chosen |
| Choose, move an object | with that button on: click it, drag it |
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

What it cannot do yet: add, remove or resize a level or change the kinds (edit the file for
that), and change the layer behind.

`superdevkit build` does not read the level files yet. The game's own source still holds the level
it plays, so a level changed here has to be carried over by hand; a test fails while the two differ
([why the file comes first](../docs/adr/6H5QC81Y-a-level-is-a-json-file-that-the-map-lab-edits-a.md)).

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
| `sheets` | the pictures with the tiles, by name; paths from the game's folder. Tiles are 8 x 8 and counted from 0 in reading order, as `superdevkit png tiles` does. Colour 0 of the first sheet is the backdrop |
| `kinds` | what a cell can be; the first one is what erasing leaves |
| `char` | the kind's character in `rows`, one of ASCII |
| `tiles` | a cell that always looks the same: its 8 x 8 tiles in reading order, `null` for none |
| `edges` | a cell that joins its neighbours: the first of 16 tiles of the sheet. Each 8 x 8 tile of the cell takes this number plus 1 when the tile above is of the same kind, 2 right, 4 below, 8 left. Outside the level nothing is of the same kind |
| `unique` | `true` for a kind that a level has exactly once |
| `values` | the numbers every level has, each with its smallest and largest, such as `{ "seconds": [1, 255] }`; a level gives its own in its `values`, `{ "seconds": 150 }` |
| `blocks` | a cell that is one piece of the sheet as large as a cell, counted from 0 in reading order: `[7]`; or three, `[4, 5, 6]`: the top where the kind begins, the bottom where it ends, the middle between. Beyond the level's edge the kind goes on |
| `behind` | the layer behind: its `speed` (0.5: half the level's) and its `pictures`, each from a cell of the level on (`from`), with its `sheet` and `rows` of blocks, `m` for mirrored. A picture repeats |
| `objects` | the types of object, see below; a level lists its own in its `objects`, each with its `type`, `x` and `y` in pixels of the level, and its fields |
| `levels` | the levels; `rows` has one text a row, all of the same length |

The picture of a kind need not be the one of the game: Steinschlag shows the closed exit as steel, its
level file names the open one so that it can be found. A kind with none of `tiles`, `edges` and `blocks` shows the backdrop. Keys not listed here are kept when the
page saves.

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
| `snap` | the grid objects of this type land on, in pixels |
| `count` | how many a level may have, smallest and largest; outside it the count turns red |
| `line` | `true`: the object is a place along the level, with an `x` only |
| `fields` | the settings of an object: two numbers (smallest, largest), or the choices by name |
| `sheet`, `block`, `size` | the picture of a choice: a block, or `size` blocks wide and high (`[2, 2]`) |
| `picture` | the field whose choice is the picture of the object |
| `repeat` | the field that says how often the picture is repeated to the right, `gap` pixels apart |
| `carries` | the field whose picture is shown above the object |

The page keeps the objects of a level in the order of their types, then from left to right.
