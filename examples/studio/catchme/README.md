# CatchMe, made with the studio's assets

The game of [examples/catchme](../../catchme/README.md), made again through the studio's asset model
([docs/studio-catchme-slice.md](../../../docs/studio-catchme-slice.md)). With the same input it shows the same
pictures, and `StudioExamplesTest` checks that on every build. The game is asset files only: the actors, their
animations and behaviour, the variables, the save RAM, the title and the round are files of `assets/`, and the
build writes all of its C (`build/gen/assets.c`), `game_init`, `game_tick` and `game_vblank` included. The
project has no `sources`.

```bash
superdevkit build snes examples/studio/catchme     # the SNES: build/snes/catchme.sfc
superdevkit run examples/studio/catchme            # the desktop
```

## The files

| File | What |
| --- | --- |
| `assets/catchme.game.json` | the screen (BG1's tiles and map, the sprites, the palettes, where they go in VRAM), the two fonts (white and yellow), the scenes `title` and `play`; the pools: `actor` holds the mouse and the four cats, `bonus` the cheese; the variables: `score`, `best` (saved), `lives`, `level`, the clocks the cats go by (`scared_left`, `phase`, `scatter`) and the three of the debug menu; the events: an extra life at 10,000 and the high score on `change score`, the cats calming down on `change scared_left` and turning round on `change scatter` |
| `assets/title.scene.json` | the title: its text, "PRESS START" blinking, the high score, the parade of the mouse and the cats; Start mixes the time into the random numbers and starts a game |
| `assets/play.scene.json` | the round: the maze of the level, the status line, and the states `ready` (the song, "READY!", the actors at their start, the clocks anew), `play` (the mouse, the clocks, the cats, the touches, the cheese, the level cleared), `dying` (the mouse spins), `clear` (the walls blink) and `over` |
| `assets/sprites.sprite.json` | the sprites (ADR-6HE1YR61), drawn in the studio's pixel art editor: their palette, one layer, `sprites.png` (the plain example's `sprites_gfx.png`), and the animations: two steps a direction for the mouse and the cats, the scared cat, the eyes, the cheese; those of two steps play by themselves, 8 ticks a step. The build flattens the layers into the sheet `sprites`, which the screen names |
| `assets/maze_gfx.png`, `pal_*.png`, `maze.map.json` | the plain example's pictures, palettes and level file; the level file shows the objects with the sprite file's sheet in the studio's Maps view (ADR-6HFKQTGA) |
| `assets/mouse.actor.json` | the mouse: one actor, walks the maze and stops at walls, turns where the joypad points as soon as it can, eats the crumb or the chili on its cell (the cell becomes empty, the score grows, a chili scares the cats) |
| `assets/cat.actor.json` | the cats: the states `home`, `leaving`, `chase`, `scared` and `eyes`, each with its look, speed and rows; the door (found in the maze) they pass when leaving or going home; the plain game's four ways of chasing, its corner when scattering; `scare`, and touching the mouse: eaten when scared, else the mouse is caught |
| `assets/cheese.actor.json` | the cheese: one actor, shown for a while after 40 and 80 crumbs, worth points when the mouse touches it |

The rows give the same pictures as the plain game's C: the same cell decisions, the same random numbers (the
kit's `random.h` is the plain game's shift register), the same speeds and palettes, the same timers. On the
first frame of "READY!" the plain game still shows the sprites of the tick before; this one shows the actors at
their start at once. The save RAM is 7 bytes: no empty byte before the check byte.

The pictures, the level file and the music are the plain one's. The formats of the asset files and what the
build makes of them: [docs/studio-asset-files.md](../../../docs/studio-asset-files.md).
