# game

The studio's asset compiler (ADR-6HCWVW94): the asset files of a project (`*.game.json`, `*.anim.json`,
`*.actor.json`, `*.scene.json`; [docs/studio-asset-files.md](../../docs/studio-asset-files.md) has the formats) to C, the
`build/gen/assets.h` and `assets.c` a game is built with. `superdevkit build` runs the program for a project
with `[assets]` (`Build.game`, the program found by `Kit.game`), as it runs dampfr; the installation has it in
`bin/`. It is Rust and not Java because Java leaves the kit (ADR-6HBNK8N7); the studio's server uses the crate
for the Game view, as it uses `superdevkit-map` for the Map Lab: `check` with the unsaved texts of the page in
place of their files (`Input::texts`), `files`, and `menus`.

| File | What it is |
| --- | --- |
| `src/lib.rs` | the files found, read and checked; `build` gives the C |
| `src/generate.rs` | the C of the checked files |
| `src/behaviour.rs` | an actor kind's behaviour (states, events, rows, look, walk; ADR-6HDA87MF): read, checked and turned into C |
| `src/scene.rs` | the screen, the fonts and the scenes (ADR-6HDNJ4W5): read, checked, and turned into the map's cells and drawing, the texts, the setters of the change events, the touches, the scenes and `game_init`, `game_tick`, `game_vblank` |
| `src/formula.rs` | the formulas of the rows: parsed into a tree, which `behaviour.rs` types and writes as C |
| `src/menus.rs` | what the Game view's menus offer (ADR-6HDRD33B): the library's entries with what they do, the formulas' own, the level files' kinds of cell and types of object; read leniently, while files are being written |
| `src/library.rs` | the entries of the studio's library: the `@studio` lines of the kit's `sdevkit/game/` headers and of the game's own (ADR-6HDA8774) |
| `src/main.rs` | `superdevkit-game PROJECT OUT [--assets FOLDER]... [--level FILE NAME]... [--library DIR] [--include DIR]... [--graphic NAME]... [--song NAME]...`: the folders of `[assets]`, the level files of `[levels]`, the kit's headers, the game's folders of headers, and the names of the pictures of `[graphics]` and the songs of `[sound]` |

It reads level files only for their kinds of cell and how they look (`tiles`, `edges`, `joins`), their cell
size and the size of their levels, their types of object, their fields and how many objects each level has; the header of macros is `superdevkit map`'s, and the spawn tables are made of
its macros.

## Tests

- `src/*.rs`: the formulas' parser and the reading of `@studio` lines.
- `tests/assets.rs`: a small project in a folder of its own, what is made of it, and every mistake with
  its message; a second one with behaviour (a hero that walks and stops at walls, bats with states, a door
  they fly through, rows with otherwise and stop, an action of the game's header, an animation with a time)
  and the messages of its mistakes; a third with scenes (a menu, a round with a ready state, a text that
  blinks, a number shown, a change event, a touch event, a debug variable) and the messages of theirs; and
  the menus of CatchMe and the check of an unsaved text; and the C of the studio's CatchMe (`examples/studio/catchme`) against `tests/golden`, which
  `GAME_GOLDEN=1 cargo test` writes anew, so a pull request shows what a change does to it.
- `StudioExamplesTest` (the build's Java tests) builds and plays every example of `examples/studio` as
  `ExamplesTest` plays the others, and compares its pictures with the plain example's of the same name.
