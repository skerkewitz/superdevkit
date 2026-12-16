# CatchMe made with the studio: the plan of the first slice

Status: plan, 2026-12-16; step 1, the data, done (what it found is [below](#what-step-1-found)). The studio's asset model (ADR-6HCWVW94, [studio-assets.md](studio-assets.md))
is tried first on one small game, made again through every layer of the model: CatchMe, next to
the hand-written one. This page says what each part of CatchMe becomes, which files the studio
version has, what the build makes of them, and in which steps it is built.

## The goal, and how it is checked

`examples/studio/catchme/` is CatchMe made from asset files; `examples/catchme/` stays as it is.
The two are the same game when they show the same pictures for the same input:

- The studio version's `check.txt` is the hand-written one's input and screenshots (the save RAM at
  power-on aside, whose layout is the asset files'). Both play it on the desktop, and
  `StudioExamplesTest` compares the screenshots pixel for pixel on every build. The
  random numbers are CatchMe's (a 16-bit shift register), drawn in the same order, so the cats
  wander alike.
- `dev/bench_examples.sh` measures both (the studio one as `studio-catchme`): the work per tick on the SNES and its busiest second.
  The ROM's size is compared too. Where the studio version is slower or bigger, the page that
  reports the slice names the reason.
- Where the model cannot say what CatchMe does, the gap is written down, not worked around in C.
  Finding those gaps is the slice's purpose.

## What CatchMe is made of, and what each part becomes

| In CatchMe today | Where | In the studio version |
| --- | --- | --- |
| The pictures: background tiles with the font, the sprites, six palettes | `assets/*.png`, `[graphics]` | the same pictures, converted as now: the slice pins the SNES's resources (decision 2 of ADR-6HCWVW94); the build making them by itself is a later step |
| The maze, where the mouse, the cats and the cheese start, each cat's corner and wait | `assets/maze.map.json` | the same file: a map, its kinds as tile kinds, its objects as spawn points |
| The mouse and the four cats | `Actor mouse`, `cats[4]` (`actors.c`) | actor kinds `mouse` and `cat`, in pools of 1 and 4; a cat's colour, corner, wait and way of chasing are fields its spawn point sets |
| Their pictures: two steps a direction, the scared cat, the eyes, the cheese | tile numbers in `actors_draw` | animations made of the sprite sheet's frames |
| A cat's modes: home, leaving, chase, scared, eyes | `CAT_*`, `decide` | the cat's state machine |
| Moving cell by cell at sixteenths of a pixel, turning only on a cell, the tunnel | `mouse_move`, `cats_move`, `step` | one behaviour, "walk the grid", with the speed as a number |
| How each cat chooses its way: at the mouse, three cells ahead of it, at random, from afar and shy close by; going to its corner in the scatter phases | `chase`, `towards`, `wander` | rows of events in the chase state, choosing a target by the cat's field |
| Eating a crumb or a chili | `eat` | events on the tile kinds `crumb` and `chili`: when the mouse enters one |
| A cat touching the mouse, the cheese | `collisions` | events "touches" |
| Title, ready, play, a life lost, level cleared, game over | `state` in `game.c` | scenes `title` and `play`, the play scene with states of its own |
| Score, lives, level, the high score, the chili's time | globals in `game.c` | variables; the high score marked as saved |
| The status line, "READY!", "GAME OVER", the title's text | `text`, `number`, `hud` | a status line with fields tied to variables, and text |
| The chase music | `sdevkit_music_play` | the play scene's song |

## The files

```
examples/studio/catchme/
  superdevkit.toml          the project, its pinned pictures, [assets]
  check.txt                 the hand-written one's input and screenshots
  assets/
    maze_gfx.png sprites_gfx.png pal_*.png maze.map.json   as in examples/catchme
    catchme.game.json       the pools of actors, the variables (score, lives, level, best: saved), the save RAM
    sprites.anim.json       the animations, made of the cells of sprites_gfx.png
    mouse.actor.json        the actor kinds: fields and spawn points,
    cat.actor.json            and (from the second step) states and events
    cheese.actor.json
    title.scene.json        the scenes (third step)
    play.scene.json
```

The files are JSON, as the level files and `sfx.json` are. The build finds them by their second
extension (`.game.json`, `.anim.json`, `.actor.json`, `.scene.json`) in the folders that
`[assets]` in `superdevkit.toml` names; a file's name without its extensions is the asset's name,
and a C name. Each file starts with its format and version (`"actor": 1`), as level files start
with `"map_lab": 1`, so a later version of the studio can read an old file. The formats are in
[studio-asset-files.md](studio-asset-files.md).

The plan had a file of variables (`.vars.json`); step 1 made it the game file, since the pools belong
to the game as the variables and the save RAM do: how many actors the game has at once, and in which
order the SNES draws them.

## What the build makes

A crate in Rust, `superdevkit-game`, in the studio's workspace (`server/`), reads the asset files
and writes C into `build/gen`: a header the game's code may include, and the C it compiles. The
build (`superdevkit build`, still Java) runs it as it runs dampfr for a project with `compiler =
"dampfr"` (`Kit.java`); the studio uses the same crate for its checks, as it uses
`superdevkit-map`. New converters are not written in Java any more, since Java leaves the kit
(ADR-6HBNK8N7).

The C it writes looks like what a person writes for the SNES:

- each pool a struct of exactly its fields, and an array of the pool's size, in WRAM;
- the animations as tables in ROM, and the sprites of the pools written into fixed slots of the
  sprite table once a tick, from the actors (`assets_sprites`), as CatchMe's `sprite_set` does;
- each actor kind a function for a tick, a `switch` on its state, the events of a state as `if`s;
- the events' conditions and actions as C functions of a library in the kit
  (`lib/include/sdevkit/game/`), each with a comment that declares it for the studio's menus;
  small ones `static inline`, so that a condition costs what the same test written by hand costs;
- the variables as globals, those of a scene sharing memory with the other scenes', and the saved
  ones laid out in save RAM with a check byte, as CatchMe does by hand.

## The steps

Each step is a pull request, and after each the two CatchMes show the same pictures.

1. **The data** (done). The asset files for animations, actor kinds (pool, hitbox, fields, animations),
   spawn points from the level file, variables and save data; `superdevkit-game` and its call from
   the build; the sprites drawn from the pools. The behaviour and the game's course stay C, written
   against the generated header: an actor kind written in C, which the model allows.
2. **The behaviour.** States and events in the actor files, the behaviour "walk the grid", the
   library of conditions and actions. `actors.c` goes.
3. **The game.** Scenes, the play scene's states, variables in events, the status line, text, the
   song. `game.c` and `maze.c` go.
4. **The studio.** Views for actor kinds (states and events) and scenes, shaped with the person the
   studio is for.

Then the slice is measured and reported, and the pixel art editor follows (ADR-6HCXJQ9H).

## What is likely to show up

- CatchMe animates by one counter for all actors (`frame >> 3`) and shows the first step while
  "READY!" stands. An exact copy may need an animation clock that is the scene's, not the actor's.
- The phases of chasing and scattering run on a game-wide counter, and every cat turns round when
  the phase changes: a variable counted each frame, and an event on its change.
- The title's parade sets positions from a timer: a timeline, or an expression in an event.
- How deep conditions nest before rows become hard to read: the brown cat chases from afar and turns
  shy close by, a condition inside a state.

## What step 1 found

The studio CatchMe shows the plain one's pictures at every screenshot of the check. Played 8,000 ticks
with random input, 7,993 of the 7,999 pictures are the same, byte for byte. The other six are each the first
frame of "READY!", after Start on the title or after a lost life. There the plain CatchMe still shows the last
picture of the state before for one more frame, the parade or the spun mouse, since its sprites keep what was
set last. The studio one draws the actors once at the end of the tick from what they are now, and shows the
new start at once. That frame is the model's, and stays.

| | plain | studio |
| --- | --- | --- |
| work per tick (master cycles, the check's 1,500 ticks) | 45,352 | 48,084 (+6.0 %) |
| busiest 60 ticks | 142,068 | 145,376 (+2.3 %) |
| ROM, bytes used | 41,624 | 41,187 |
| RAM, bytes | 4,199 | 3,732 |

- The drawing the build makes costs less than the plain one's (10,643 cycles a tick against 11,323): the
  bits of the high table come from a table, not a shift by a variable. The cost is in the C: it writes each
  actor's animation, frame, palette and `shown` (3,067 cycles), which the drawing then reads. In step 2 an
  animation changes when a state does, and that work becomes the drawing's.
- The ROM and the RAM are smaller: the generated sprite table has the six slots, not the whole OAM.
- CatchMe animates every actor by one counter (`frame >> 3`) and shows the first step while "READY!"
  stands, so the format has no time for an animation yet. Step 2 brings it.
- A cat's palette changes with its mode, so its own colour is a field (`fur`) that the C copies into
  `palette`. An animation with a palette of its own (the scared cat, the eyes) would leave only the
  cat's own colour to the actor.
- The title's parade needs the actors before a maze is played: the title spawns the first maze
  (`maze_spawn(0)`) for its cast.
- The save RAM has the build's layout (mark, saved variables, check byte), 7 bytes against CatchMe's 8.
