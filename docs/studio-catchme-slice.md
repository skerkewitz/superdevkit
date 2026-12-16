# CatchMe made with the studio: the plan of the first slice

Status: plan, 2026-12-16; all four steps done: the data, the behaviour, the game and the studio (what they
found is [below](#what-step-1-found)). The studio's asset model (ADR-6HCWVW94, [studio-assets.md](studio-assets.md))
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
    maze_gfx.png pal_*.png maze.map.json   as in examples/catchme
    catchme.game.json       the pools of actors, the variables (score, lives, level, best: saved), the save RAM
    sprites.sprite.json     the sprites: their palette, one layer (sprites.png, examples/catchme's sprites_gfx.png)
                            and the animations made of its frames (ADR-6HE1YR61; at first sprites.anim.json)
    mouse.actor.json        the actor kinds: fields and spawn points,
    cat.actor.json            and (from the second step) states and events
    cheese.actor.json
    title.scene.json        the scenes (third step)
    play.scene.json
```

The files are JSON, as the level files and `sfx.json` are. The build finds them by their second
extension (`.game.json`, `.sprite.json`, `.anim.json`, `.actor.json`, `.scene.json`) in the folders that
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
- the variables as globals, a scene's own set to their start when it is entered, and the saved ones
  laid out in save RAM with a check byte, as CatchMe does by hand.

## The steps

Each step is a pull request, and after each the two CatchMes show the same pictures.

1. **The data** (done). The asset files for animations, actor kinds (pool, hitbox, fields, animations),
   spawn points from the level file, variables and save data; `superdevkit-game` and its call from
   the build; the sprites drawn from the pools. The behaviour and the game's course stay C, written
   against the generated header: an actor kind written in C, which the model allows.
2. **The behaviour** (done). States and events in the actor files, the behaviour "walk the grid", the
   library of conditions and actions. `actors.c` goes.
3. **The game** (done). Scenes, the play scene's states, variables in events, the status line, text, the
   song. `game.c` and `maze.c` go.
4. **The studio** (done). Views for actor kinds (states and events) and scenes, shaped with the person the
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
  stands, so the format has no time for an animation yet. Step 2 brings it: `time`, by the clock
  `assets_clock` the game counts.
- A cat's palette changes with its mode, so its own colour is a field (`fur`) that the C copies into
  `palette`. An animation with a palette of its own (the scared cat, the eyes) would leave only the
  cat's own colour to the actor.
- The title's parade needs the actors before a maze is played: the title spawns the first maze
  (`maze_spawn(0)`) for its cast.
- The save RAM has the build's layout (mark, saved variables, check byte), 7 bytes against CatchMe's 8.

## What step 2 found

The mouse and the cats are rows now (ADR-6HDA87MF), and `actors.c` is gone. The studio CatchMe still shows the
plain one's pictures at every screenshot of the check. In 8,000 ticks of random input, the only pictures that
differ are the first frames of "READY!" that step 1 already found. Three longer runs had copies of both games
patched so that no cat catches the mouse: 30,000 ticks from level 1 (every chili eaten), and 20,000 ticks each
from levels 5 and 9 (faster cats, the tunnel). They gave the same pictures at every third tick.

| | plain | studio |
| --- | --- | --- |
| work per tick (master cycles, the check's 1,500 ticks) | 45,352 | 48,803 (+7.6 %) |
| busiest 60 ticks | 142,068 | 142,243 (+0.1 %) |
| ROM, bytes used | 41,624 | 41,757 |
| RAM, bytes | 4,199 | 3,736 |

- The cats' rows cost what the hand-written C cost: `cat_tick` 5,631 cycles a tick against `cats_move`'s
  5,866, and `sdevkit_grid_towards` 397 against `towards`'s 509. The mouse costs a little more (3,409
  against 3,015), since its rows read the joypad twice (below).
- Most of the extra cost is in the drawing (13,393 against the plain `actors_draw`'s 11,323). It works out
  each shown actor's look every tick, a `switch` on its kind and its state, and looks up the animation's
  clock. The plain game chooses the tile with less work. A look that is written only when the state or the
  direction changes would save most of it. That is for a later step, measured on more than one game.
- `game_tick` costs more (3,485 against 2,092) because the clocks the cats go by moved there from `actors.c`.

What the model cannot say yet, and stays C in `game.c` until scenes (step 3):

- **Game-wide clocks.** The phases of chasing and scattering, and the chili's time, are variables the game
  counts each tick. "Every cat turns round when the phase changes" needs the phase of the tick before
  (`was_scatter`). A variable counted by the scene, with an event when it changes, would say this directly.
- **The map's cells.** Eating a crumb or a chili (`eat`), the tunnel (`maze_tunnel`) and the cell a walker
  may enter (`maze_cell`) are the game's C, called through its own `@studio` entries. They wait for events
  on kinds of cell.
- **Touching.** A cat catching the mouse and the mouse taking the cheese are still `collisions` in `game.c`.
- **Where the door is.** `door_x` and `door_y` are variables the game sets from the maze. They belong to the
  level file, as an object or a marked cell.

What writing the rows showed:

- A row cannot keep a value for the rows after it. The mouse calls `pad_dir(0)` twice, once to test it and
  once to keep it. A local value of the event ("let") would give one call, and is cheap to add.
- `cat_right + dir` picks an animation by counting from the first of four. That works only because the
  animations are in the same order as the directions. An animation with a version for each direction would
  say it plainly, and the studio could check it.
- The palettes are numbers (`5` for the eyes, `3` and `5` for the flashing). The sprites' palettes need
  names, as animations have.
- A kind with one actor (`one`) is what makes `mouse.cell_x` possible in a formula. It needs the kind first in
  its pool and one actor in every level, which the build checks.
- Turning back the cats when the mouse eats a chili is an event (`scare`) that `game.c` sends. Step 3's
  events of cells and of the scene will send it instead.

## What step 3 found

The game is scenes now (ADR-6HDNJ4W5): `title.scene.json` and `play.scene.json`, the screen and the fonts in the
game file, and events on the changes of variables and on touches. `game.c`, `maze.c` and `catchme.h` are gone,
and the project has no C of its own. In 8,000 ticks of random input, 7,992 of the 7,999 pictures are the plain
one's, byte for byte; the other seven are the first frames of "READY!" again. The three runs without catching
(30,000 ticks from level 1, 20,000 each from levels 5 and 9) gave the same pictures at every third tick.

| | plain | studio |
| --- | --- | --- |
| work per tick (master cycles, the check's 1,500 ticks) | 45,352 | 40,685 (−10.3 %) |
| busiest 60 ticks | 142,068 | 72,623 (−48.9 %) |
| ROM, bytes used | 41,624 | 43,184 |
| RAM, bytes | 4,199 | 3,807 |

- The studio CatchMe is now faster than the plain one, because of the status line. The plain game redraws
  the whole line, its words and all four numbers, whenever the score changes: about 580,000 cycles on a tick
  the mouse eats a crumb. The studio one redraws only the score (and the high score when it grows): about
  222,000. That is still
  two thirds of a frame: each digit is a 32-bit division. Printing digits faster is worth a later step.
- The ROM grows by 1,560 bytes: the map's drawing is the build's general one (tables of tiles and edges for
  every kind), each text is a table of tiles, and every variable with a change event has its own function.
- The cats cost less (`cat_tick` 4,732 cycles a tick against 5,631 in step 2), since the checks of the
  scared time and the scatter phase left their tick for the change events. `play_tick`, the round's rows with
  the clocks and the touches, costs 7,990.

How step 2's gaps were closed:

- **Game-wide clocks.** `phase` and `scared_left` are variables the play state's tick counts. "Every cat turns
  round when the phase changes" is `change scatter`, so `was_scatter` is gone; "scared cats calm down when the
  chili's time runs out" is `change scared_left`. The order of the rows matters, as it does in C: the chili's
  time counts down before the phase sets `scatter`, so a cat that calms down on the same tick also turns.
- **The map's cells.** A scene plays the map, and the build keeps its cells: the mouse's `cell` event sets
  the cell to `empty`, `count(crumb) + count(chili) = 0` ends the level, and `cell(x, y)` reads round the map's
  edge, which is the tunnel: `cell(0, cell_y) != wall`.
- **Touching.** Hitboxes and `touch mouse` on the cat and the cheese, run by `touches()` in the play state.
  The plain game's "closer than 8 pixels" is a box of `[4, 4, 8, 8]` on both actors. Without a box on the
  mouse, its box was the whole sprite, and the cats caught it from further away than in the plain game.
- **Where the door is.** `find_x(door)` and `find_y(door)`, the first door cell of the level.

What writing the scenes showed:

- The animation clock goes by the state a tick starts in, as the plain game's does: the tick a cat catches
  the mouse still animates, and the tick "READY!" ends still stands. The planned rule, the state at the end of
  the tick, gave two more one-frame differences.
- The plain game draws its sprites inside each state's code, before a state changes in the same tick. That
  is why it shows the old sprites on the first frame of "READY!"; the studio draws them at the end of the
  tick, so the sprites and the background change in the same frame.
- A text that blinks ("PRESS START") is tested from the first tick of its scene on, not on the tick the scene
  is entered, as the plain game draws it in the title's tick.
- The title's parade needs a cat's place in the line (`x = mouse.x - 40 - nr * 20`). A loop over the cats
  has no number of its own, so the cats got a field `nr`, which their spawn sets. An `each` that counts would
  say it without a field.
- The points for eating cats one after another (200, 400, 800, 1600) are nested `if`s. A list to pick from by
  a number would read better.
- The plain game's debug view draws boxes around the actors (`sdevkit_dbg_box`). The scenes cannot say that
  yet; the debug menu's switches are variables with `debug`.
- The screen's setup (VRAM addresses, palettes) is in the game file, since the slice pins the SNES's
  resources. The studio placing them itself is a later step.

## What step 4 found

The studio has a Game view now (ADR-6HDRD33B): CatchMe's game file, scenes and kinds of actor as pages, the
states drawn from their rows, the rows as sentences with formula fields that complete names. The server checks
every change with the asset compiler, so the view and the build never disagree. The view changes nothing about
what the build makes: CatchMe's files are only written in the view's form (one line a row of an event; what is
short on one line), and the C made of them is the same.

- The person the studio is for has not tried it yet. That is the slice's last open point, and the most
  important one: whether a pixel artist reads "otherwise if chase = ahead: set dir to towards(mouse.cell_x + 3 *
  step_x(mouse.dir), ...)" as a sentence or as code.
- The formulas carry most of the logic, and they are the part that is still text. Completion helps with the
  names; it cannot say what `towards` wants. The entries' texts from the `@studio` lines show in the
  completion, so their wording matters now.
- The build stops at its first mistake, so the view can show only one at a time. For a person typing a formula,
  a check of the formula alone, as it is typed, would answer sooner.
- Renaming is the weak spot: a state's rename changes the "go to" of its file, not the formulas that name it
  (`state = chase`) nor other files (`play.dying`). A field or a variable is renamed in its table only. A
  rename that follows every use needs the build's names, which the server could give.
- The screen, the fonts and the animations stay text: their editors belong to the build placing the SNES's
  resources itself and to the pixel art editor.
