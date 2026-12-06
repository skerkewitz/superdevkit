# Quickstart

The fastest path from a fresh unpack to a running SNES game. The full book is next to this file
in `docs/`: start with `docs/guide/getting-started.md`. The same book, rendered, is online at
https://skerkewitz.github.io/superdevkit/book/.

## 1. Put the kit on your PATH

This folder is a superdevkit home. The commands live in `bin/`. On Linux, for a home in
`~/superdevkit-<version>`, add this line to `~/.bashrc`:

```sh
export PATH="$HOME/superdevkit-<version>/bin:$PATH"
```

On Windows, run this once in PowerShell:

```powershell
[Environment]::SetEnvironmentVariable("Path", "$HOME\superdevkit-<version>\bin;" + [Environment]::GetEnvironmentVariable("Path", "User"), "User")
```

Check that a new shell finds it:

```sh
superdevkit --version
```

## 2. What you need for each target

The zip brings its own Java and raylib. What else depends on the target:

| Target | Command | You need |
| --- | --- | --- |
| SNES | `superdevkit build snes` | nothing else (an emulator such as MesenCE to play the ROM) |
| Windows | `superdevkit build win64` | Visual Studio with "Desktop development with C++" |
| Linux | `superdevkit build linux` | a C compiler and the OpenGL and X11 development libraries |
| Web | `superdevkit build web` | the Emscripten SDK, with `emcc` on the PATH |

## 3. A first game

`superdevkit init` copies the `hello` example into a new folder:

```sh
cd ~
superdevkit init mygame
cd mygame
superdevkit build snes
```

That writes `build/snes/mygame.sfc`. Open it in Mesen with `mygame.dbg` next to it to step
through the C source. `superdevkit run` without a target builds and plays the desktop version in
a window; the arrows, Z, X, A, S, Q, W and Enter are the joypad.

## Where to go next

- `docs/guide/getting-started.md` — the full walkthrough, with what the build writes and what to
  do when something goes wrong
- `docs/reference/console-api.md` — the functions a game calls
- `docs/reference/c-subset.md` — what dampf accepts of C
- `docs/glossary.md` — the terms
- https://skerkewitz.github.io/superdevkit/book/ — the same book, rendered
- https://skerkewitz.github.io/superdevkit/example/ — some examples playable in the browser
