# The studio's assets and how they relate

Status: decided (ADR-6HCWVW94), 2026-12-16; nothing of it is built. It follows the
[brainstorm on the studio's asset model](brainstorm/studio-asset-model_2026-12-16.md), which decided
that the studio offers assets that build on each other and behaviour made from drop-downs, all
compiled to C, each part optional. That session listed image, sprite, animation, actor, map,
trigger and spawn point. This page asks which assets a game really needs, from what the examples
and Blubber Blasen do by hand and from how other tools divide the same ground.

## What the games do by hand

Every game in the repository is a state machine of screens, written in C:

| Game | Its screens | What else it needs |
| --- | --- | --- |
| CatchMe | title, ready, play, dying, clear, game over | a high score kept in save RAM, a song |
| Steinschlag | title, play, dead, won, game over | rules for the cave's cells (rocks fall, diamonds roll), sound effects |
| Er-Tüp | title, play, dying, fades, game over, clear, ending; boss fights | scrolling, waves of enemies over time, a stage in mode 7, a status line on BG3, HDMA |
| Blubber Blasen | title, story pages, options, rounds with an intro, pause, continue, game over, high scores with name entry, endings | text pages and menus, high scores and options in save RAM, HDMA effects, a hundred rounds of the same kind with settings of their own |

So beside the list of the brainstorm, a game needs screens and the way from one to the next, numbers
that triggers test and change (score, lives, flags), what of them is saved, songs and sound effects,
text, a status line, and the effects that make a picture look like the SNES's.

## How other tools divide it

- **GameMaker** has sprites, tile sets, sounds, paths, fonts, timelines, *objects* (the behaviour)
  and *rooms* (the levels), and sequences for cut scenes
  ([manual](https://manual.yoyogames.com/Quick_Start_Guide/Objects_And_Instances.htm)).
- **GB Studio** makes Game Boy ROMs without code, the closest relative of what the studio wants
  to be. A scene has a type (top-down, platformer, shoot 'em up, ...) that decides how the player
  moves and what runs each frame ([scene types](https://gbstudio.dev/docs/project-editor/scenes/types));
  scenes hold actors and triggers, and scripts hang on scenes, actors and triggers
  ([scripting](https://gbstudio.dev/docs/scripting/)). Beside them: backgrounds, sprites,
  palettes, music, sounds, fonts, variables. Its events become bytecode that a small virtual
  machine (GBVM) runs on the console, the cost the studio avoids by compiling to C.
- **Godot** makes everything a scene: a title screen, a level, the player and an enemy are scenes,
  nested in each other.
- **SGDK** (the Mega Drive's kit) has the hardware's level only: IMAGE, TILESET, TILEMAP, MAP,
  PALETTE, SPRITE, music and samples, for programmers
  ([rescomp](https://stephane-d.github.io/SGDK/md__s_g_d_k_2bin_2rescomp.html)).
- **LDtk**, a level editor, has grid layers of numbers, auto-layers that choose tiles by rules,
  and entities with fields of their own, much as the level files have kinds, rules and objects
  ([data model](https://docs.rs/ldtk2)).

They agree on two levels: the hardware's resources (SGDK's level) and the game's concepts
(GameMaker's and GB Studio's). The tools for people who do not program hide the first and let the
build make it.

## The assets, in layers

```
What people make   image · sample · song · text
                        │  made by the build; an expert may pin them
SNES resources     palette · tiles (2, 4, 8 bits) · sprite tiles · tile map · mode-7 picture · BRR sample
                        │
Building blocks    tile kind · sprite → animation · font · sound effect · song · path · timeline
                        │
Behaviour          actor kind · behaviour · events · cell rules
                        │
Places             map · spawn point · trigger
                        │
Screens            scene
                        │
The game           scene flow · variables · save data · settings
```

**What people make.** Pictures (PNG), samples (WAV), songs (Krautrecker's), text. Pictures are drawn
in any tool, and later in the studio's own pixel art editor, which also imports Aseprite's files
(ADR-6HCXJQ9H).

**SNES resources.** Palettes, tiles of 2, 4 or 8 bits a pixel, sprite tiles, tile maps, mode-7
pictures, BRR samples. The build makes them from what people make and says why when the SNES cannot
show something, as the [level editor proposal](studio-editor-proposal.md) describes. An expert can
pin one (a palette shared on purpose, tiles at a fixed place in VRAM); otherwise nobody sees them.

**Building blocks.**

- *Tile kind*: a look in the map and its properties (solid, ladder, deadly). The kinds of today's
  level files.
- *Sprite*: one frame, made of several hardware sprites (the `metasprite` example), with a
  hotspot and a hitbox.
- *Animation*: sprites with their times, played once or in a loop; also tiles that move (water).
- *Font*: the letters a text is drawn with.
- *Sound effect*: an effect of `sfx.json`, with its samples, voices and priority (the BRR Lab).
- *Song*: one of Krautrecker's songs.
- *Path*: a curve an actor flies along, drawn on the map.
- *Timeline*: what happens when, frame by frame: waves, a boss's phase, a cut scene.

**Behaviour.**

- *Actor kind*: the animations of its states, its hitbox, the pool it lives in (16 enemies at
  most), its behaviours, events and fields of its own. Defined once, placed many times.
- *Behaviour*: a measured C module with numbers (platformer movement, chase the player).
- *Events*: rows of conditions and actions, on an actor kind, a trigger or a scene.
- *Cell rules*: what the cells of a map do by themselves. Steinschlag's cave needs them, and
  none of the brainstorm's ideas covers them yet.

**Places.**

- *Map*: layers of tiles and their kinds. A level file of today.
- *Spawn point*: an actor kind at a place, with values of its fields. The level files' objects
  are a first form of it.
- *Trigger*: an area with events (entered, left, while inside).

**Screens.** A *scene* is one state of the game: the title, a round, a boss fight, a cut scene,
the high score table. It owns the hardware's setup (the mode, which layer is the status line),
its song, its effects and its events (on entering, each frame, on leaving), and its camera:
fixed, scrolling sideways, or scrolling in all directions. A scene is not a level: a hundred
rounds of one kind are one scene playing a hundred maps. Er-Tüp's first stages could share one
scene; its third, in mode 7, is a scene of its own, since the mode is the scene's. GB Studio would
make the rounds a hundred scenes; here a scene takes a list of maps.

A scene also has a *status line* (a layer with fields tied to variables: score, lives) and
*effects*: HDMA gradients, colour windows, waves, mosaic, fades, palette cycling, attached to the
scene or started by an event. The effects are much of what makes a picture look like the SNES's,
and so part of "not second grade".

**The game.**

- *Scene flow*: which scene follows which, a state machine like an actor's. The person who learns
  states for an actor uses them again for the whole game.
- *Variables*: score, lives, flags, counters, with a range that picks their C type. Triggers test
  and change them.
- *Save data*: the variables marked as saved. The build lays out save RAM from them, which the
  games do by hand today.
- *Settings*: the name, the size of save RAM, what `superdevkit.toml` holds now.

Menus, text pages and dialogue belong to the dialogue the brainstorm left for later.

## What exists today

| Asset | In the kit now |
| --- | --- |
| SNES resources | `[graphics]` in `superdevkit.toml`: `tiles`, `tiles2`, `tiles8`, `mode7`, `palette` |
| Tile kind, map, spawn point | the level files (`*.map.json`, `[levels]`): kinds, rules, objects |
| Sprite | the `metasprite` example, in C |
| Sound effect | `sfx.json` (`[sound] sfx`), the BRR Lab |
| Song | `[sound] music`, Krautrecker's songs |
| Settings | `superdevkit.toml` |
| Animation, actor kind, variables, save data | the asset files of the CatchMe slice's first step ([studio-asset-files.md](studio-asset-files.md)) |
| States, events, the behaviour "walk", conditions and actions | the slice's second step: the actor files' `states`, `on` and `walk`, the library `sdevkit/game/` |
| Scene, scene flow, status line, font, text, trigger (as events of touches and changes) | the slice's third step: the scene files, the game file's `screen`, `fonts`, `scenes` and `on` (ADR-6HDNJ4W5) |
| Path, timeline, cell rules, effects | nothing yet: each game writes them in C |

## Songs and sound effects

A scene names its song, and an event can change it; an event plays a sound effect ("play sound
`coin`"). The two are tied together by the SNES, not by the studio: songs and effects share the
64 KB of audio RAM, and Krautrecker's driver plays both. So the studio treats a song as a file the
driver understands, and Krautrecker's editor comes into the studio as a package in a tab, as the
[roadmap](roadmap.md) plans.

## Budgets per scene

The scene is where the build can say what GameMaker never has to. Everything a scene uses must fit
at once: 64 KB of VRAM for tiles, maps and sprite tiles, 256 colours of CGRAM, 64 KB of audio RAM
for its song and effects, 128 sprites with at most 32 on a line. The build adds up a scene's assets
and says "this scene needs 71 KB of VRAM" before anything runs, as dampf checks its budgets. With
the limits in view, a game made in the studio can go up to them instead of staying far below.
Between two scenes the build knows what has to be uploaded, and can say how long the change takes.

## Decisions

Five questions this page left open were decided on 2026-12-16 (ADR-6HCWVW94):

1. **Scenes and actor kinds are assets of their own** (as GameMaker and GB Studio have them), not
   everything a scene (Godot). On the SNES a scene decides the hardware's setup and an actor lives
   in a pool, two different things.
2. **The build makes the SNES's resources; an expert may pin one.** The person who draws never has
   to see a palette, and the expert keeps control where it counts.
3. **No scene types that run a scene.** Choosing "platformer" for a new scene only fills in
   defaults (the camera, a player with platformer movement), which can all be changed. The actor
   kinds decide how things move.
4. **A scene takes a list of maps,** played in order by default; an event can choose one (a secret
   room, a level select).
5. **Variables are global, or belong to a scene** and start anew with it. Since one scene runs at a
   time, the variables of different scenes may share memory. Any variable can be marked as saved.
