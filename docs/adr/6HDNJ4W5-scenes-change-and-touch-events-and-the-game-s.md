# ADR-6HDNJ4W5: Scenes, change and touch events, and the game's frame rhythm from asset files

**Context.** After step 2 of the CatchMe slice ([studio-catchme-slice.md](../studio-catchme-slice.md)) the
actors were rows (ADR-6HDA87MF), and the course of the game was still C: the title, the round with its ready,
dying, cleared and game-over parts, the status line, the clocks the cats go by, eating the map's cells, and
the cats catching the mouse. Step 3 was to make these asset files too, so that a game needs no C of its own,
and to keep the plain CatchMe's pictures. Step 2 had named the gaps: game-wide clocks with an action when they
change, the map's cells, touching, and where the door is. The user decided that the game is one pull request,
and that a variable can have an event that runs when it changes.

**Decision.**

- A game is made of scenes, files `NAME.scene.json` that the game file lists; the game starts with the first.
  A scene may play a level of the map the walkers walk on (the level chosen by a formula), has texts, its
  own variables (set to their start when it is entered), events `enter`, `tick` and `change VARIABLE`, and
  states with texts and events of their own. A row names the scene that follows when the tick is done
  (`{ "scene": "play" }`); `go` changes a scene's state, from anywhere as `play.dying`.
- A variable can have an event `change VARIABLE`, in the game file or a scene: its rows run right after any
  row gives the variable a new value. The build writes a setter for such a variable and for one a text shows;
  it redraws the numbers that show it and runs the change rows. A change that would set its variable again
  through others is refused.
- An actor kind can have a `hitbox` and an event `touch KIND` for the one actor of another kind. A scene's row
  runs them (`do touches()`), once a tick for each actor that touches, in the order of the pools; they stop
  when the scene's state changes.
- Rows gain the actions `each` (rows for each actor of a kind), `tick` (a kind's tick), `send` (one of the
  actor's events) and setting a cell of the map; formulas gain `count`, `find_x`, `find_y`, `time`, a
  scene's `state`, and the map's cells wherever a scene plays it. The library gains the joypad's buttons
  (`pad.h`), the songs (`sound.h`) and `mix_random`.
- The game file has `screen` (the mode, BG1's tiles and map, the sprites, the palettes, at VRAM addresses the
  game file names, as the slice pins the SNES's resources: decision 2 of ADR-6HCWVW94) and `fonts`; texts are
  turned into tiles by the build. A variable may be on the debug menu (`debug`).
- With scenes, the build writes `game_init`, `game_tick` and `game_vblank`. The animation clock counts ticks
  and stands at 0 in a tick that starts in a `still` scene or state. The sprites are drawn once at the end of
  the tick, from the actors as they are then.

**Alternatives.**

- Clocks as a kind of asset of their own (a counter with an action when it wraps): one more thing to learn,
  and the phases of CatchMe are a variable and a comparison anyway. A change event says "the cats turn when
  the phase changes" directly.
- A scene's code run by a small interpreter: no C to write, but every tick pays for it, and the model's rule is
  that the C is what a person writes (ADR-6HCWVW94).
- Events on kinds of cell ("when the mouse enters a crumb"): the mouse's `cell` event and `cell(x, y)` already
  say it, so the map's cells became something rows read and set instead.
- The scene's state change decided at the end of the tick for the clock: simpler to explain, but it differs
  from the plain CatchMe on the tick a state changes; the state the tick starts in matches it.

**Consequences.** CatchMe in `examples/studio/catchme` has no C left: `game.c`, `maze.c` and the game's
`@studio` entries are gone, and `superdevkit.toml` has no `sources` (a project with `[assets]` may leave it
out). Its pictures match the plain CatchMe's except on the first frame of "READY!", where the plain one still
shows the sprites of the tick before. The scenes write CatchMe's screen setup into `assets.c`, which the
studio's later steps (the pixel art editor, the build placing the resources) will change. The status line
costs less than the plain one's, since a number is drawn only when its variable changes. A scene that draws
its map takes its looks from the level file's `tiles` and `edges`; `blocks` and `auto` are for a later step.
