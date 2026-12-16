# CatchMe, made with the studio's assets

The game of [examples/catchme](../../catchme/README.md), made again through the studio's asset model
([docs/studio-catchme-slice.md](../../../docs/studio-catchme-slice.md)). With the same input it shows the same
pictures, and `StudioExamplesTest` checks that on every build. These are the slice's first two steps: the
actors, their animations, the variables, the save RAM and the actors' behaviour are asset files; the game's
course (the round, the score, the clocks the cats go by, the maze's cells) is still C, written against what
the build makes of the files. Step 3 moves it into scenes.

```bash
superdevkit build snes examples/studio/catchme     # the SNES: build/snes/catchme.sfc
superdevkit run examples/studio/catchme            # the desktop
```

## What is different from the plain one

| File | What |
| --- | --- |
| `assets/catchme.game.json` | the pools: `actor` holds the mouse and the four cats, `bonus` the cheese; the variables `score`, `best` (saved), `lives`, `level`, and those the cats go by (`scared_left`, `phase`, `scatter`, `was_scatter`, `door_x`, `door_y`); the save RAM's mark; `catchme.h`, the header of the game's own entries |
| `assets/sprites.anim.json` | the animations: two steps a direction for the mouse and the cats, the scared cat, the eyes, the cheese, as cells of `sprites_gfx.png`; those of two steps play by themselves, 8 ticks a step |
| `assets/mouse.actor.json` | the mouse: one actor, walks the maze and stops at walls, turns where the joypad points as soon as it can, eats what lies on its cell |
| `assets/cat.actor.json` | the cats: the states `home`, `leaving`, `chase`, `scared` and `eyes`, each with its look, speed and rows; the door they pass when leaving or going home; the chasing of the plain game's four ways (`chase`, a field each cat's object type sets), its corner when scattering, the event `scare` the game sends when the mouse eats a chili |
| `assets/cheese.actor.json` | the cheese: one actor, its field set by the game |
| `src/catchme.h` | the game's own entries for the rows, `eat(x, y)` and `maze_tunnel(y)`, with their `@studio` lines |
| `src/game.c` | the variables and the save RAM are the generated ones (`assets_load`, `assets_save`), so the save is 7 bytes: no empty byte before the check byte. It counts the phases of chasing and scattering, the chili's time and the animations' clock, and calls `mouse_tick` and `cat_tick`; `actors.c` is gone |

The rows give the same pictures as the plain game's C: the same cell decisions, the same random numbers (the
kit's `random.h` is the plain game's shift register), the same speeds and palettes.

The pictures, the level file, the music and `maze.c` are the plain one's. The formats of the asset files and
what the build makes of them: [docs/studio-asset-files.md](../../../docs/studio-asset-files.md).
