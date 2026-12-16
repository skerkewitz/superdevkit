# CatchMe, made with the studio's assets

The game of [examples/catchme](../../catchme/README.md), made again through the studio's asset model
([docs/studio-catchme-slice.md](../../../docs/studio-catchme-slice.md)). With the same input it shows the same
pictures, and `StudioExamplesTest` checks that on every build. This is the slice's first step: the actors, their
animations, the variables and the save RAM are asset files, and the behaviour and the game's course are
still C, written against what the build makes of the files. The next steps move them into the files too.

```bash
superdevkit build snes examples/studio/catchme     # the SNES: build/snes/catchme.sfc
superdevkit run examples/studio/catchme            # the desktop
```

## What is different from the plain one

| File | What |
| --- | --- |
| `assets/catchme.game.json` | the pools: `actor` holds the mouse and the four cats, `bonus` the cheese; the variables `score`, `best` (saved), `lives`, `level`; the save RAM's mark |
| `assets/sprites.anim.json` | the animations: two steps a direction for the mouse and the cats, the scared cat, the eyes, the cheese, as cells of `sprites_gfx.png` |
| `assets/mouse.actor.json`, `cat.actor.json`, `cheese.actor.json` | the kinds of actor: their fields, and the objects of `maze.map.json` that spawn them. Each cat's way of chasing and its colour are fields its object type sets |
| `src/actors.c` | `maze_spawn` puts the actors where the level file says; `actors_draw` only chooses each actor's animation, frame and palette, and `assets_sprites` (generated) draws them all once a tick. `chase` asks the cat's `chase` field, not its number |
| `src/game.c` | the variables and the save RAM are the generated ones (`assets_load`, `assets_save`), so the save is 7 bytes: no empty byte before the check byte |

The pictures, the level file, the music and `maze.c` are the plain one's. The formats of the asset files and
what the build makes of them: [docs/studio-asset-files.md](../../../docs/studio-asset-files.md).
