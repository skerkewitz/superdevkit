# game

The studio's asset compiler (ADR-6HCWVW94): the asset files of a project (`*.game.json`, `*.anim.json`,
`*.actor.json`; [docs/studio-asset-files.md](../../docs/studio-asset-files.md) has the formats) to C, the
`build/gen/assets.h` and `assets.c` a game is built with. `superdevkit build` runs the program for a project
with `[assets]` (`Build.game`, the program found by `Kit.game`), as it runs dampfr; the installation has it in
`bin/`. It is Rust and not Java because Java leaves the kit (ADR-6HBNK8N7); the studio's server will use the
crate for its checks, as it uses `superdevkit-map`.

| File | What it is |
| --- | --- |
| `src/lib.rs` | the files found, read and checked; `build` gives the C |
| `src/generate.rs` | the C of the checked files |
| `src/behaviour.rs` | an actor kind's behaviour (states, events, rows, look, walk; ADR-6HDA87MF): read, checked and turned into C |
| `src/formula.rs` | the formulas of the rows: parsed into a tree, which `behaviour.rs` types and writes as C |
| `src/library.rs` | the entries of the studio's library: the `@studio` lines of the kit's `sdevkit/game/` headers and of the game's own (ADR-6HDA8774) |
| `src/main.rs` | `superdevkit-game PROJECT OUT [--assets FOLDER]... [--level FILE NAME]... [--library DIR] [--include DIR]...`: the folders of `[assets]`, the level files of `[levels]`, the kit's headers and the game's folders of headers |

It reads level files only for their kinds of cell, their cell size, their types of object, their fields and
how many objects each level has; the header of macros is `superdevkit map`'s, and the spawn tables are made of
its macros.

## Tests

- `src/*.rs`: the formulas' parser and the reading of `@studio` lines.
- `tests/assets.rs`: a small project in a folder of its own, what is made of it, and every mistake with
  its message; a second one with behaviour (a hero that walks and stops at walls, bats with states, a door
  they fly through, rows with otherwise and stop, an action of the game's header, an animation with a time)
  and the messages of its mistakes; and the C of the studio's CatchMe (`examples/studio/catchme`) against `tests/golden`, which
  `GAME_GOLDEN=1 cargo test` writes anew, so a pull request shows what a change does to it.
- `StudioExamplesTest` (the build's Java tests) builds and plays every example of `examples/studio` as
  `ExamplesTest` plays the others, and compares its pictures with the plain example's of the same name.
