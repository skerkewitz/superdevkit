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
| Change a number of the level | the fields below the kinds; `Enter` takes it over |
| Undo, redo | `Ctrl+Z`, `Ctrl+Y` or `Ctrl+Shift+Z` |
| Grid on or off | `G` |
| Save | `Ctrl+S` |

Some kinds exist once in a level, such as the miner of Steinschlag. Painting one moves it, and its
count turns red when a level has none or several.

What it cannot do yet: add, remove or resize a level or change the kinds (edit the file for
that), and place objects that are not cells, such as the cats of CatchMe.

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
| `levels` | the levels; `rows` has one text a row, all of the same length |

The picture of a kind need not be the one of the game: Steinschlag shows the closed exit as steel, its
level file names the open one so that it can be found. A kind with neither `tiles` nor `edges` shows the backdrop. Keys not listed here are kept when the
page saves.
