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
| `src/main.rs` | `superdevkit-game PROJECT OUT [--assets FOLDER]... [--level FILE NAME]...`: the folders of `[assets]` and the level files of `[levels]` |

It reads level files only for their types of object, their fields and how many objects each level has; the
header of macros is `superdevkit map`'s, and the spawn tables are made of its macros.

## Tests

- `tests/assets.rs`: a small project in a folder of its own, what is made of it, and every mistake with
  its message; and the C of the studio's CatchMe (`examples/studio/catchme`) against `tests/golden`, which
  `GAME_GOLDEN=1 cargo test` writes anew, so a pull request shows what a change does to it.
- `StudioExamplesTest` (the build's Java tests) builds and plays every example of `examples/studio` as
  `ExamplesTest` plays the others, and compares its pictures with the plain example's of the same name.
