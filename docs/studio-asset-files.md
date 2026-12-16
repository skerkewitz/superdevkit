# The studio's asset files

Status: version 1 of the formats, steps 1 and 2 of the CatchMe slice ([studio-catchme-slice.md](studio-catchme-slice.md)):
the data and the behaviour. Animations, kinds of actor, the pools they live in, spawn points from the level
file, variables and the save RAM; a kind's states, its events of rows with formulas, its look, and the
behaviour "walk". Scenes follow in step 3, as new keys in these files and as new files. The model behind them
is [studio-assets.md](studio-assets.md) (ADR-6HCWVW94); how behaviour is written, ADR-6HDA87MF; the library of
conditions and actions the rows call, ADR-6HDA8774.

A project names the folders of its asset files in `superdevkit.toml`:

```toml
[assets]
folders = ["assets"]
```

`superdevkit build` then runs the kit's program `superdevkit-game` (the crate [server/game](../server/game/README.md))
before the compiler. It reads every asset file in those folders and their subfolders (a folder whose name starts
with a dot is skipped), checks them, and writes `build/gen/assets.h` and `assets.c`. The game includes
`assets.h`; the build compiles `assets.c` with the game's files. A mistake stops the build with the file and the
line: `assets/cat.actor.json:12: dir is one of right, up, left, down, not north`.

The build finds a file by its second extension. The name before the extensions is the asset's, and must be a
C name: `cat.actor.json` is the kind of actor `cat`. Every file starts with its kind and the version of its
format, `"actor": 1`, so that a later kit can read an old file.

| File | Holds | How many |
| --- | --- | --- |
| `NAME.game.json` | the pools of actors and the kinds each holds, the variables, the save RAM's mark, the game's headers | one a project |
| `NAME.anim.json` | a sheet of sprites and the animations made of its cells | any |
| `NAME.actor.json` | a kind of actor: its fields, which objects of which level files spawn it, and its behaviour | any |

## The game file

```json
{
  "game": 1,
  "pools": {
    "actor": { "size": 5, "kinds": ["mouse", "cat"] },
    "bonus": { "size": 1, "kinds": ["cheese"] }
  },
  "variables": {
    "score": [0, 99999999],
    "best": { "range": [0, 99999999], "start": 5000, "saved": true },
    "lives": [0, 9]
  },
  "save": "CM",
  "headers": ["catchme.h"]
}
```

| Key | Meaning |
| --- | --- |
| `pools` | the arrays the actors live in. A pool has its `size` (1 to 128, all pools together at most 128, the SNES's sprites) and the `kinds` it holds; a kind lives in one pool. The kinds of a pool share its struct, so a field two of them have must have the same type in both. The pools' order is the order of the sprites: the first pool's actors get the first slots of the sprite table, and the SNES draws a lower slot in front |
| `variables` | the game's numbers, as globals: `[smallest, largest]`, or an object with `range`, `start` (if not given 0, or the end of the range nearest to 0) and `saved` |
| `save` | the mark at the start of the save RAM, 1 to 8 letters: needed when a variable is saved, refused when none is |
| `headers` | the game's own headers whose functions the rows may call ([the library](#the-library-conditions-values-actions)), as C includes them: found in the folders of the game's headers (`include` in `superdevkit.toml`, or the folders of its sources); `assets.c` includes them |

A pool's name starts with a small letter: its struct is the name with a capital (`actor`, `Actor`).

The range of a number chooses its C type, the smallest that holds it: `uint8_t`, `uint16_t`, `uint32_t`, or
the signed ones when the range goes below 0. Nothing checks the range while the game runs; the C keeps a
value inside it.

## Animation files

```json
{
  "anim": 1,
  "sheet": "assets/sprites_gfx.png",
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

An animation with a `time` plays by the clock `assets_clock`, which the game counts: its frame is
`assets_clock / time % frames`, the same for every actor that shows it, so all of them step together, as
CatchMe's do. The game holds the clock at 0 to show the first frame (CatchMe does while "READY!" stands); in
step 3 the scenes count it. An animation without a `time` shows the actor's `frame`.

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
    "speed": "if((x < 16 or x > 224) and maze_tunnel(cell_y), 8, min(14 + level, 22))"
  },
  "look": { "anim": "cat_right + dir", "palette": "fur" },
  "on": {
    "tick": [{ "if": "state = scared and scared_left = 0", "then": [{ "go": "chase" }] }],
    "scare": [{ "if": "state = chase", "then": [{ "go": "scared" }, { "set": "dir", "to": "reverse(dir)" }] }]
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
it may turn. Any other name is the game's own event, which its C sends to an actor (`cat_scare(&cats[i])`). The
kind's rows of an event run first, then those of the state the actor is in at that moment: a row of the kind
that changes the state lets the new state's rows run.

**Rows.** An event is a list of rows and actions. A row has an `if` (a formula) and `then`, a list of actions
and rows of its own. Every row whose `if` holds runs, top to bottom. A row with `"otherwise": true` runs only
when the row before it did not: with an `if` of its own it is the next test, without one the last. A row with
`"stop": true` ends the event when it ran, the rows after it skipped. The actions:

| Action | Does |
| --- | --- |
| `{ "set": "wait", "to": "wait - 1" }` | a field of the actor, a field of a kind with one actor (`mouse.dir`), or a variable, to a formula |
| `{ "go": "leaving" }` | the actor into another of its kind's states |
| `{ "do": "eat(cell_x, cell_y)" }` | an action of the library |

**Formulas.** The numbers and conditions are formulas, as in a spreadsheet: whole numbers, `+ - * / %`,
comparisons (`=` or `==`, `!=`, `<`, `<=`, `>`, `>=`), `and`, `or`, `not`, parentheses, and the calls
`if(condition, value, otherwise)`, `min(a, b)`, `max(a, b)` and the library's. A name is, in this order:

1. a choice of what it is compared with or given to: in `dir = up` and in `set dir to up`, `up` is `DIR_UP`;
   in `state = chase` the state, though the cat has a field `chase` too;
2. a field of the actor (every actor's, its kind's, `state`; a walker's `cell_x` and `cell_y`, its cell, and
   `map_width`, `map_height`, its map's size in cells);
3. `clock` (when an animation has a time) or a variable of the game file;
4. a choice, a state of the actor's kind or an animation, by its name alone, when every one of that name
   means the same number (`left` is `DIR_LEFT` and `WANT_LEFT`, both 2).

`mouse.cell_x` is a field of the one actor of a kind with `"one": true`. `cell(x, y)` is the kind of the
walker's map's cell (x, y) now, compared with the map's kinds of cell by name: `cell(cell_x, cell_y) = house`.
`min` and `max` take no calls, since C reads their values twice. A formula becomes C as written, in the
types of C: a value given to a field is cast to the field's type.

**Walk.** A walker goes from cell to cell of a level file's map, a pixel at a time. Its `speed` (a formula,
for the kind or for each state) is in sixteenths of a pixel a tick; what is left of a pixel carries over in
`sub`. Each time the actor stands exactly on a cell, its `cell` event runs, where it may change `dir`
(`right`, `up`, `left`, `down`, `none`). `walls` names the kinds of cell of the map it does not enter, and a
state's `passes` those of them it goes through in that state (a door). With `"stop_at_walls": true` it stops
on its cell in front of a wall until `dir` points somewhere open; with `"wrap": true` it leaves the map on one
side and comes back on the other. All walkers walk on the same map. Which cells are open is the game's: it
defines `uint8_t maze_cell(int8_t x, int8_t y)` (for the map `maze`), the kind of a cell now, which lets the
game clear crumbs and open tunnels; in step 3 the scenes own the map.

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
choices (`can_go(up)`). The kit has, in `sdevkit/game/grid.h` and `random.h`:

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

A game adds one by writing the function with its line in a header the game file names; CatchMe's `catchme.h`
has `eat(x, y)` and `maze_tunnel(y)`.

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
into OAM and names them to the checks (`sdevkit_dbg_hash`). The game sets OBSEL, so that the small sprite
is the animations' `size`, and copies the sheet into VRAM itself.
