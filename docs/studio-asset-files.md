# The studio's asset files

Status: version 1 of the formats, steps 1 to 3 of the CatchMe slice ([studio-catchme-slice.md](studio-catchme-slice.md)):
the data, the behaviour and the game. Animations, kinds of actor, the pools they live in, spawn points from the
level file, variables and the save RAM; a kind's states, its events of rows with formulas, its look, and the
behaviour "walk"; the screen, the fonts and the scenes, with their states, texts and events. The model behind
them is [studio-assets.md](studio-assets.md) (ADR-6HCWVW94); how behaviour is written, ADR-6HDA87MF; the
library of conditions and actions the rows call, ADR-6HDA8774; scenes, the events of changes and touches, and
the frame rhythm the build writes, ADR-6HDNJ4W5; sprite files, which the pixel art editor draws, ADR-6HE1YR61.

A project names the folders of its asset files in `superdevkit.toml`:

```toml
[assets]
folders = ["assets"]
```

`superdevkit build` then runs the kit's program `superdevkit-game` (the crate [server/game](../server/game/README.md))
before the compiler. It reads every asset file in those folders and their subfolders (a folder whose name starts
with a dot is skipped), checks them, and writes `build/gen/assets.h` and `assets.c`. The game includes
`assets.h`; the build compiles `assets.c` with the game's files. A game made of scenes needs no C of its own:
`assets.c` then has `game_init`, `game_tick` and `game_vblank`, and `sources` may be left out of
`superdevkit.toml`. A mistake stops the build with the file and the line:
`assets/cat.actor.json:12: dir is one of right, up, left, down, not north`.

The build finds a file by its second extension. The name before the extensions is the asset's, and must be a
C name: `cat.actor.json` is the kind of actor `cat`. Every file starts with its kind and the version of its
format, `"actor": 1`, so that a later kit can read an old file.

| File | Holds | How many |
| --- | --- | --- |
| `NAME.game.json` | the pools of actors and the kinds each holds, the variables and their events, the save RAM's mark, the game's headers; the screen, the fonts and the list of scenes | one a project |
| `NAME.sprite.json` | a sheet of sprites drawn in layers, its palette, and the animations made of its frames | any |
| `NAME.anim.json` | the animations made of the cells of a sheet of `[graphics]` | any |
| `NAME.actor.json` | a kind of actor: its fields, which objects of which level files spawn it, and its behaviour | any |
| `NAME.scene.json` | a scene: the map it plays, its texts, its variables, its events and states | any, each named in the game file |

## The game file

```json
{
  "game": 1,
  "screen": {
    "mode": 1,
    "bg1": { "tiles": "maze_gfx", "tiles_at": "0x0000", "map_at": "0x1000" },
    "sprites": { "tiles": "sprites", "at": "0x4000" },
    "palettes": { "bg": ["maze"], "sprites": ["sprites", "pal_ginger", "pal_black"] }
  },
  "fonts": { "white": { "tile": 32, "letters": " 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ!-:." } },
  "scenes": ["title", "play"],
  "pools": {
    "actor": { "size": 5, "kinds": ["mouse", "cat"] },
    "bonus": { "size": 1, "kinds": ["cheese"] }
  },
  "variables": {
    "score": [0, 99999999],
    "best": { "range": [0, 99999999], "start": 5000, "saved": true },
    "lives": [0, 9],
    "cats_frozen": { "range": [0, 1], "debug": "toggle" }
  },
  "on": {
    "change score": [{ "if": "score > best", "then": [{ "set": "best", "to": "score" }, { "do": "save()" }] }]
  },
  "save": "CM"
}
```

| Key | Meaning |
| --- | --- |
| `pools` | the arrays the actors live in. A pool has its `size` (1 to 128, all pools together at most 128, the SNES's sprites) and the `kinds` it holds; a kind lives in one pool. The kinds of a pool share its struct, so a field two of them have must have the same type in both. The pools' order is the order of the sprites: the first pool's actors get the first slots of the sprite table, and the SNES draws a lower slot in front |
| `variables` | the game's numbers, as globals: `[smallest, largest]`, or an object with `range`, `start` (if not given 0, or the end of the range nearest to 0), `saved`, and `debug`: how the debug menu (`sdevkit/debug.h`) shows it, `toggle` or `action` for a range of `[0, 1]` (an action is set to 1 when chosen, and the rows set it back), `range` for a number the menu changes, which is then an `int16_t`. The menu's line is the name with spaces for `_` |
| `on` | the game's events: `change VARIABLE`, rows that run each time a row gives the variable a new value ([Scenes](#scenes)) |
| `screen` | how the SNES shows the game, needed when there are scenes: `mode` (1 if not given), `bg1` with the picture of its `tiles` (a name of `[graphics]`), where the tiles and its map of 32 x 32 go in VRAM (`tiles_at`, `map_at`, word addresses as a number or `"0x1000"`), `sprites` with their picture and its VRAM address `at` (a multiple of `0x2000`), and `palettes`: the background's from palette 0 (a picture's, or a level file's by its name, whose colours change with the level) and the sprites' from palette 0 of theirs |
| `fonts` | the fonts the texts are written in: `tile`, the background's tile of the first letter, and `letters`, the letters in the order of their tiles. The first font is the texts' if they name none |
| `scenes` | the scenes, by the names of their files: the game starts with the first |
| `save` | the mark at the start of the save RAM, 1 to 8 letters: needed when a variable is saved, refused when none is |
| `headers` | the game's own headers whose functions the rows may call ([the library](#the-library-conditions-values-actions)), as C includes them: found in the folders of the game's headers (`include` in `superdevkit.toml`, or the folders of its sources); `assets.c` includes them |

A pool's name starts with a small letter: its struct is the name with a capital (`actor`, `Actor`).

The range of a number chooses its C type, the smallest that holds it: `uint8_t`, `uint16_t`, `uint32_t`, or
the signed ones when the range goes below 0. Nothing checks the range while the game runs; the C keeps a
value inside it.

## Sprite files

A sprite file is the sheet of sprites the studio's pixel art editor draws ([studio-pixel-editor.md](studio-pixel-editor.md)),
with its palette and its animations:

```json
{
  "sprite": 1,
  "size": 16,
  "palette": [
    "#000000",
    "#18141e",
    "#606076"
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
| `size`, `first`, `animations` | as in an animation file, below |
| `palette` | the colours, `"#rrggbb"`, 1 to 16; colour 0 is the transparent one |
| `layers` | the layers, the bottom one first: `name`; `png`, an indexed PNG of the whole sheet, its pixels the numbers of the file's colours; `shown`, `false` to leave it out of the sheet |

All layers of a file have the same size. The build flattens the shown layers, the upper over the lower where
its pixel is not 0, into `build/gen/sprites/NAME.png`, with the file's colours (the layers' own palettes do not
count), and converts it as a picture of `[graphics] tiles` called NAME: the screen names it, `superdevkit.toml`
does not list it, and no picture of `[graphics]` may have its name. A pixel of a colour the palette does not
have is a mistake, with its place: `assets/sprites.png: the pixel at 5, 12 is colour 9, and the palette has 8
colours`. The sheet's size follows the rules of an animation file's `sheet`.

A level file may name a sprite file among its `sheets`, as CatchMe's does: the level takes the file's colours,
and its pictures are the flattened sheet (ADR-6HFKQTGA).

## Animation files

An animation file gives a sheet of `[graphics]`, drawn with any tool, its animations:

```json
{
  "anim": 1,
  "sheet": "assets/maze_gfx.png",
  "size": 16,
  "animations": {
    "mouse_right": { "frames": [0, 1], "time": 8 },
    "scared": { "frames": [16, 17], "time": 8 },
    "cheese": { "frames": [22] }
  }
}
```

| Key | Meaning |
| --- | --- |
| `sheet` | the PNG of the sprites, as `[graphics]` converts it into VRAM |
| `size` | a sprite's width and height in pixels: 8, 16, 32 or 64. A sheet of larger sprites than 8 x 8 is 128 pixels wide, as the SNES takes their tiles from rows of 16 |
| `first` | the sheet's first tile among the sprites' 512 (0 if not given): where the game copies it in VRAM |
| `animations` | name and `frames`: cells of the sheet, numbered row by row from 0, as the Map Lab numbers the blocks of a sheet; `time`, the ticks a frame shows (1 to 255), for an animation that plays by itself |

An animation with a `time` plays by the clock `assets_clock`: its frame is `assets_clock / time % frames`, the
same for every actor that shows it, so all of them step together, as CatchMe's do. With scenes the build
counts the clock, a tick at a time, and holds it at 0 in a tick that starts in a `still` scene or state
(CatchMe's "READY!"); a game without scenes counts it itself. An animation without a `time` shows the actor's
`frame`.

## Actor files

```json
{
  "actor": 1,
  "fields": {
    "dir": ["right", "up", "left", "down", "none"],
    "wait": [0, 3600],
    "corner": ["top_left", "top_right", "bottom_left", "bottom_right"],
    "chase": ["direct", "ahead", "wander", "shy"],
    "fur": [0, 7]
  },
  "spawn": {
    "maze": {
      "ginger": { "chase": "direct", "fur": 1 },
      "black": { "chase": "ahead", "fur": 2 }
    }
  }
}
```

| Key | Meaning |
| --- | --- |
| `fields` | what an actor of this kind keeps besides what every actor has: a range of numbers, or choices by name. Choices become constants, the field's name and the choice's in capitals (`CORNER_TOP_LEFT`), numbered from 0 in the order given; a field with choices has the same choices in every kind that has it |
| `spawn` | the level files (by their C name in `[levels]`) and the types of object in them that become actors of this kind. An object's own fields (the level file's `fields` of its type) go into the kind's fields of the same name, which must hold them; the object gives the rest here: a field's value, `anim` (an animation's name), `frame`, `palette` (0 to 7) and `shown` (`true` or `false`) |
| `hitbox` | `[x, y, width, height]` from the sprite's top left corner: the box that touches others (below). Without one, the whole sprite |
| `one` | `true`: the game has one actor of this kind, which formulas and C name by the kind's name (`mouse.x`; `#define mouse (actor_pool[0])`). Such a kind comes first in its pool's `kinds`, and every level that spawns into the pool spawns exactly one of it, so its slot is fixed |
| `walk` | the behaviour "walk": the actor goes from cell to cell of a level file's map (below) |
| `look` | how the actor looks: formulas for its `anim`, `frame` and `palette`, worked out just before it is drawn |
| `on` | the kind's events: lists of rows (below) |
| `states` | the states an actor of this kind is in, one at a time, the first when it is spawned: each with its own `look`, `on`, and for a walker `speed` and `passes` |

Every actor has `x` and `y` (`int16_t`, pixels: where its sprite's top left corner is), `kind` (`KIND_*`;
`KIND_NONE` is a free slot), `anim` (`ANIM_*`), `frame` (from 0), `palette` and `shown` (0 hides it), so a
kind's own fields have other names; `spare` is taken too, and so is `state`, the field of a kind with states
(`CAT_HOME` and so on, the kind's name and the state's). A walker has `dir` and `sub` as well.

## Behaviour

The cat of CatchMe, shortened:

```json
{
  "actor": 1,
  "fields": { "wait": [0, 3600], "chase": ["direct", "ahead", "wander", "shy"], "fur": [0, 7] },
  "walk": {
    "map": "maze",
    "walls": ["wall", "door", "house"],
    "wrap": true,
    "speed": "if((x < 16 or x > 224) and cell(0, cell_y) != wall, 8, min(14 + level, 22))"
  },
  "look": { "anim": "cat_right + dir", "palette": "fur" },
  "on": {
    "scare": [{ "if": "state = chase", "then": [{ "go": "scared" }, { "set": "dir", "to": "reverse(dir)" }] }],
    "touch mouse": [{ "if": "state != home and state != eyes", "then": [{ "go": "play.dying" }] }]
  },
  "states": {
    "home": {
      "speed": 0,
      "look": { "anim": "cat_down" },
      "on": { "tick": [
        { "if": "wait > 0", "then": [{ "set": "wait", "to": "wait - 1" }] },
        { "otherwise": true, "then": [{ "go": "leaving" }] }
      ] }
    },
    "chase": {
      "on": { "cell": [
        { "if": "scatter = 1", "then": [{ "set": "dir", "to": "towards(corner_x, corner_y)" }] },
        { "otherwise": true, "if": "chase = wander", "then": [{ "set": "dir", "to": "wander()" }] },
        { "otherwise": true, "then": [{ "set": "dir", "to": "towards(mouse.cell_x, mouse.cell_y)" }] }
      ] }
    }
  }
}
```

**Events.** `spawn` runs once the level's actors are all in their slots (a kind's, not a state's); `tick`
runs when the game calls the kind's tick; `cell` runs for a walker each time it stands exactly on a cell, where
it may turn. `touch KIND` runs when the actor's hitbox meets that of the one actor of KIND (a kind with `"one":
true`), once a tick for each actor that touches it, when a scene's row does `touches()`. Any other name is the
game's own event, which a row sends (`{ "send": "scare" }`) or C calls (`cat_scare(&cats[i])`). The kind's rows
of an event run first, then those of the state the actor is in at that moment: a row of the kind that changes
the state lets the new state's rows run.

**Rows.** An event is a list of rows and actions. A row has an `if` (a formula) and `then`, a list of actions
and rows of its own. Every row whose `if` holds runs, top to bottom. A row with `"otherwise": true` runs only
when the row before it did not: with an `if` of its own it is the next test, without one the last. A row with
`"stop": true` ends the event when it ran, the rows after it skipped. The actions:

| Action | Does |
| --- | --- |
| `{ "set": "wait", "to": "wait - 1" }` | a field of the actor, a field of a kind with one actor (`mouse.dir`), a variable, or a cell of the map (`cell(cell_x, cell_y)` to `empty`), to a formula |
| `{ "go": "leaving" }` | the actor into another of its kind's states; in a scene's rows the scene into another of its states; `play.dying` a scene's state from anywhere, when that scene is played. The new state's `enter` rows run at once |
| `{ "do": "spawn()" }` | an action of the library, or of the build (below) |
| `{ "each": "cat", "then": [...] }` | the rows for each actor of a kind, which is then the actor that acts |
| `{ "tick": "cat" }` | the kind's tick for each of its actors |
| `{ "send": "scare" }` | one of the acting actor's events |
| `{ "scene": "play" }` | the scene that follows when the tick's rows are done |

The build's actions: `spawn()` (the actors of the scene's map's level), `save()` (the saved variables into save
RAM), `touches()` (the touch events, see above; once the scene's state changes, no more this tick),
`map_colours()` (the level's palettes, from the next vertical blank on) and `colours(first, count, red, green,
blue)` (colours of the background's palettes in one colour, 8 bits a channel).

**Formulas.** The numbers and conditions are formulas, as in a spreadsheet: whole numbers, `+ - * / %`,
comparisons (`=` or `==`, `!=`, `<`, `<=`, `>`, `>=`), `and`, `or`, `not`, parentheses, and the calls
`if(condition, value, otherwise)`, `min(a, b)`, `max(a, b)` and the library's. A name is, in this order:

1. a choice of what it is compared with or given to: in `dir = up` and in `set dir to up`, `up` is `DIR_UP`;
   in `state = chase` the state, though the cat has a field `chase` too;
2. a field of the actor (every actor's, its kind's, `state`; a walker's `cell_x` and `cell_y`, its cell);
   in a scene's rows where no actor acts, `state` is the scene's and `time` the ticks since the scene or its
   state began;
3. `map_width` and `map_height`, the map's size in cells, `clock` (when an animation has a time) or a
   variable;
4. a choice, a state of the actor's kind or an animation, by its name alone, when every one of that name
   means the same number (`left` is `DIR_LEFT` and `WANT_LEFT`, both 2).

`mouse.cell_x` is a field of the one actor of a kind with `"one": true`. `cell(x, y)` is the kind of the
map's cell (x, y) now, compared with the map's kinds of cell by name: `cell(cell_x, cell_y) = house`; off the
map, the cell on the other side. `count(crumb)` is how many cells of that kind the map has now, `find_x(door)`
and `find_y(door)` where the first of them was when the level began (in reading order; -1 if none).
`min` and `max` take no calls, since C reads their values twice. A formula becomes C as written, in the
types of C: a value given to a field is cast to the field's type.

**Walk.** A walker goes from cell to cell of a level file's map, a pixel at a time. Its `speed` (a formula,
for the kind or for each state) is in sixteenths of a pixel a tick; what is left of a pixel carries over in
`sub`. Each time the actor stands exactly on a cell, its `cell` event runs, where it may change `dir`
(`right`, `up`, `left`, `down`, `none`). `walls` names the kinds of cell of the map it does not enter, and a
state's `passes` those of them it goes through in that state (a door). With `"stop_at_walls": true` it stops
on its cell in front of a wall until `dir` points somewhere open; with `"wrap": true` it leaves the map on one
side and comes back on the other. All walkers walk on the same map, which the scenes play. When a scene plays
it the build keeps its cells, which rows change (`set cell(x, y)`); otherwise the game defines `uint8_t
maze_cell(int8_t x, int8_t y)` (for the map `maze`), the kind of a cell now.

## The library: conditions, values, actions

The rows call C functions: those of the kit's `lib/include/sdevkit/game/` and those of the game's headers
the game file names. A function is an entry when its comment has a `@studio` line: a condition (it gives
`bool`), a value or an action, its name in formulas with the parameters a row gives, and what it does, for
the studio's menus.

```c
/**
 * @brief ...
 * @studio value towards(tx, ty): the way, never back, that leads nearest to the cell (tx, ty)
 */
static inline uint8_t sdevkit_grid_towards(int8_t cell_x, int8_t cell_y, uint8_t dir, uint8_t pass, int8_t tx, int8_t ty)
```

A parameter the `@studio` line does not name is the acting actor's value of that name: `cell_x`, `cell_y`,
`dir`, any other field, and `pass`, the walls of the state it is in. A parameter called as a field takes its
choices (`can_go(up)`); `button` takes the joypad's buttons (`start`, `a`, `left`, ...), `song` the songs of
`[sound]` by their names. The kit has, in `sdevkit/game/grid.h`, `random.h`, `pad.h` and `sound.h`:

| Entry | Gives |
| --- | --- |
| `can_go(dir)` | whether the next cell in that direction is open to the actor |
| `towards(tx, ty)` | the open direction, never back, that leads nearest to the cell (tx, ty) |
| `wander()` | an open direction at random, never back |
| `reverse(dir)` | the opposite direction |
| `step_x(dir)`, `step_y(dir)` | a step's change of a cell's x and y |
| `within(x1, y1, x2, y2, r)` | whether two cells are at most r cells apart |
| `pad_dir(pad)` | where a joypad's cross points, held now, or `none` |
| `random()` | a random number from 1 to 65535: a 16-bit shift register, whose state is `sdevkit_random_state` |
| `mix_random(value)` | an action: mixes a value into the random numbers that follow, as the time a player pressed Start |
| `pressed(pad, button)`, `held(pad, button)` | whether a button was pressed in this tick, or is held down |
| `play_song(song)`, `stop_song()` | actions: a song plays over and over, the music stops |

A game adds one by writing the function with its line in a header the game file names.

## Scenes

A scene is a part of the game with a screen of its own: CatchMe's title, and its play with a ready, a play,
a dying, a cleared and a game-over state. The play scene, shortened:

```json
{
  "scene": 1,
  "map": { "file": "maze", "level": "level - 1", "at": [0, 16] },
  "variables": { "eaten": [0, 255] },
  "text": [
    { "at": [1, 0], "text": "SCORE" },
    { "at": [7, 0], "number": "score", "digits": 6 }
  ],
  "states": {
    "ready": {
      "still": true,
      "text": [{ "at": [13, 19], "text": "READY!", "font": "yellow" }],
      "on": {
        "enter": [{ "do": "play_song(chase)" }, { "do": "spawn()" }],
        "tick": [{ "if": "time = 120", "then": [{ "go": "play" }] }]
      }
    },
    "play": {
      "on": { "tick": [{ "tick": "mouse" }, { "tick": "cat" }, { "do": "touches()" }] }
    }
  }
}
```

| Key | Meaning |
| --- | --- |
| `map` | the level file it plays (the one the walkers walk on): its `level`, a formula, the number taken modulo the levels the file has; `at`, where its top left corner is on the screen in pixels (multiples of 8), the actors' positions too; `drawn`, `false` for a scene that only uses its actors (the title's parade) |
| `variables` | the scene's own, as the game file's, set to their start each time the scene is entered |
| `text` | texts on BG1: `at`, the tile (x, y) from the screen's top left; `text` in a font, or `number`, a variable shown with `digits` digits; `font`; `shown`, a formula: the text shows while it holds, spaces in its font while not |
| `still` | the animations stand on their first frame while the scene, or a state, is played |
| `on` | `enter` when the scene is entered, `tick` each tick, `change VARIABLE` |
| `states` | the scene's states, the first the one it is entered in: each with `still`, `text` and `on` (`enter`, `tick`) |

When the game enters a scene it clears BG1, sets the scene's variables to their start, loads the level and draws
its map (the level file's `tiles` and `edges`; a kind drawn with `blocks` or `auto` is refused), sets the
level's colours, draws the texts, runs the `enter` rows, and enters the first state. Each tick runs the scene's
`tick` rows, then its state's. A text without `shown` is drawn when its scene or state is entered, a number
again whenever its variable changes; one with `shown` is tested after each tick's rows, from the first tick of
its scene or state on. When a state is left, the map's cells under its texts are drawn again.

**Changes.** A variable with an event `change VARIABLE` (in the game file or a scene), or one a text shows, is
set through a function of its own: a row that gives it a new value redraws its numbers and runs the game file's
change rows, then the played scene's. A change that would set the variable again, through others, is refused.
CatchMe turns its cats round on `change scatter`, and keeps the high score on `change score`.

**The frame rhythm.** With scenes, `assets.c` has the three functions `sdevkit/loop.h` calls. `game_init` sets up
the screen as `screen` says, copies the tiles and palettes, loads the saved variables, puts the debug variables
in the menu and enters the first scene. `game_tick` reads the joypads, runs the scene's tick, enters the scene a
row named, tests the texts, counts the clock and draws the sprites; what changed on BG1 and in the palettes is
queued for the vertical blank. `game_vblank` copies the sprites and commits.

## What the build makes

`assets.h` holds, in this order:

| What | For example |
| --- | --- |
| the animations, in the order of the files and within a file | `ANIM_MOUSE_RIGHT`, ..., `ANIM_COUNT` |
| the kinds, in the order of the pools and their lists | `KIND_NONE, KIND_MOUSE, KIND_CAT, KIND_CHEESE` |
| the choices of every field | `DIR_RIGHT`, ..., `CHASE_SHY` |
| each pool's struct, its size and its array | `Actor`, `ACTOR_POOL_SIZE`, `Actor actor_pool[ACTOR_POOL_SIZE]` |
| a spawn function for each level file a kind spawns from | `void maze_spawn(uint8_t number)` |
| the variables | `extern uint32_t score;` |
| the save RAM, when a variable is saved | `ASSETS_SAVE_BYTES`, `bool assets_load()`, `void assets_save()` |
| the behaviours: a walker's map, the states, the ticks and the game's events | `uint8_t maze_cell(int8_t x, int8_t y)`, `CAT_HOME`, `void cat_tick(Actor *a)`, `void cat_scare(Actor *a)` |
| the scenes and their states, and what is played now | `SCENE_TITLE`, `SCENE_PLAY_READY`, `assets_scene`, `assets_state`, `assets_time` |
| the sprites, when there is a pool; the clock, when an animation has a time | `void assets_sprites(int16_t dx, int16_t dy)`, `void assets_sprites_copy()`, `assets_clock` |

A pool's struct holds its kinds' fields, each once, ordered by size so that nothing lies between them: the
16-bit fields of every actor, the kinds' fields of 32 and 16 bits, every actor's bytes, the kinds' bytes. The
PC rounds a struct up to its widest field and dampf does not, so where the bytes do not add up to that, the
struct ends in `spare`, and `sizeof` is the same in both builds.

Each kind with a `tick` event or a walk has `NAME_tick(actor)`, which the game calls for each actor when it
should act, as CatchMe calls `cat_tick` for its cats only when the debug view does not freeze them: the
kind's and its state's rows of `tick`, then, for a walker, its steps of this tick at the speed of the state it
is in after those rows. Each of the game's own events is `NAME_EVENT(actor)`. The events are C functions with
a `switch` on the state, a row an `if`, an otherwise an `else`, a stop a `return`.

`NAME_spawn(number)` starts the level file's pools anew, every slot free and every field 0, then puts each
object of the level `number` (from 0, as the level file's macros count) into the next slot of its kind's
pool: the kinds in the pool's order, a kind's types of object in the order of its file, the objects of a type
in the level file's order. A spawned actor is shown unless its object says `"shown": false`. The build
checks that no level spawns more actors into a pool than it holds. The table it fills from is made of the
level file's macros (`MAZE_GINGER_LIST`). Then each actor's `spawn` event runs, in the order of the slots.

The save RAM holds the mark, the saved variables in the order of the game file (little endian, as on both
the SNES and the PC), and a check byte, the sum of the bytes before it. `assets_load` reads the saved
variables when the mark and the check byte fit, and returns whether they did; otherwise it changes nothing,
and the variables keep their start values. The project's `sram` must be at least `ASSETS_SAVE_BYTES`.

`assets_sprites` draws every slot of every pool into the sprite table, once a tick after the game's own
work: a shown actor, after its look has set its anim, frame and palette, at (x + dx, y + dy) with the tile of
its animation's frame and its palette, a small
sprite of priority 3; any other slot hidden. `assets_sprites_copy`, in `game_vblank`, copies those slots
into OAM and names them to the checks (`sdevkit_dbg_hash`). With scenes the build sets OBSEL, so that the small
sprite is the animations' `size` (all sprite and animation files have one size then); without, the game does, and copies
the sheet into VRAM itself.
