# The studio's asset files

Status: version 1 of the formats, step 1 of the CatchMe slice ([studio-catchme-slice.md](studio-catchme-slice.md)):
the data. Animations, kinds of actor, the pools they live in, spawn points from the level file, variables
and the save RAM. States, events and scenes follow in steps 2 and 3, as new keys in these files and as new
files. The model behind them is [studio-assets.md](studio-assets.md) (ADR-6HCWVW94).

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
| `NAME.game.json` | the pools of actors and the kinds each holds, the variables, the save RAM's mark | one a project |
| `NAME.anim.json` | a sheet of sprites and the animations made of its cells | any |
| `NAME.actor.json` | a kind of actor: its fields, and which objects of which level files spawn it | any |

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
  "save": "CM"
}
```

| Key | Meaning |
| --- | --- |
| `pools` | the arrays the actors live in. A pool has its `size` (1 to 128, all pools together at most 128, the SNES's sprites) and the `kinds` it holds; a kind lives in one pool. The kinds of a pool share its struct, so a field two of them have must have the same type in both. The pools' order is the order of the sprites: the first pool's actors get the first slots of the sprite table, and the SNES draws a lower slot in front |
| `variables` | the game's numbers, as globals: `[smallest, largest]`, or an object with `range`, `start` (if not given 0, or the end of the range nearest to 0) and `saved` |
| `save` | the mark at the start of the save RAM, 1 to 8 letters: needed when a variable is saved, refused when none is |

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
    "mouse_right": { "frames": [0, 1] },
    "scared": { "frames": [16, 17] },
    "cheese": { "frames": [22] }
  }
}
```

| Key | Meaning |
| --- | --- |
| `sheet` | the PNG of the sprites, as `[graphics]` converts it into VRAM |
| `size` | a sprite's width and height in pixels: 8, 16, 32 or 64. A sheet of larger sprites than 8 x 8 is 128 pixels wide, as the SNES takes their tiles from rows of 16 |
| `first` | the sheet's first tile among the sprites' 512 (0 if not given): where the game copies it in VRAM |
| `animations` | name and `frames`: cells of the sheet, numbered row by row from 0, as the Map Lab numbers the blocks of a sheet |

How fast an animation plays comes with step 2. Until then the game's C chooses an actor's frame.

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

Every actor has `x` and `y` (`int16_t`, pixels: where its sprite's top left corner is), `kind` (`KIND_*`;
`KIND_NONE` is a free slot), `anim` (`ANIM_*`), `frame` (from 0), `palette` and `shown` (0 hides it), so a
kind's own fields have other names; `spare` is taken too.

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
| the sprites, when there is a pool | `void assets_sprites(int16_t dx, int16_t dy)`, `void assets_sprites_copy()` |

A pool's struct holds its kinds' fields, each once, ordered by size so that nothing lies between them: the
16-bit fields of every actor, the kinds' fields of 32 and 16 bits, every actor's bytes, the kinds' bytes. The
PC rounds a struct up to its widest field and dampf does not, so where the bytes do not add up to that, the
struct ends in `spare`, and `sizeof` is the same in both builds.

`NAME_spawn(number)` starts the level file's pools anew, every slot free and every field 0, then puts each
object of the level `number` (from 0, as the level file's macros count) into the next slot of its kind's
pool: the kinds in the pool's order, a kind's types of object in the order of its file, the objects of a type
in the level file's order. A spawned actor is shown unless its object says `"shown": false`. The build
checks that no level spawns more actors into a pool than it holds. The table it fills from is made of the
level file's macros (`MAZE_GINGER_LIST`).

The save RAM holds the mark, the saved variables in the order of the game file (little endian, as on both
the SNES and the PC), and a check byte, the sum of the bytes before it. `assets_load` reads the saved
variables when the mark and the check byte fit, and returns whether they did; otherwise it changes nothing,
and the variables keep their start values. The project's `sram` must be at least `ASSETS_SAVE_BYTES`.

`assets_sprites` draws every slot of every pool into the sprite table, once a tick after the game's own
work: a shown actor at (x + dx, y + dy) with the tile of its animation's frame and its palette, a small
sprite of priority 3; any other slot hidden. `assets_sprites_copy`, in `game_vblank`, copies those slots
into OAM and names them to the checks (`sdevkit_dbg_hash`). The game sets OBSEL, so that the small sprite
is the animations' `size`, and copies the sheet into VRAM itself.
