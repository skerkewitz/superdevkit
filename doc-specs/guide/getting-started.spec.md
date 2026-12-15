---
title: Getting started
sources:
  - README.md
  - cli/build.gradle.kts
  - lib/README.md
  - compiler/dampf/src/main/java/dampf/Main.java
  - compiler/dampf/src/main/java/dampf/ConfigFile.java
  - compiler/dampf/src/main/java/dampf/frontend/Preprocessor.java
  - examples/hello/README.md
  - examples/hello/superdevkit.toml
  - examples/hello/src/hello.c
  - cli/src/dist/README.md
  - cli/src/main/java/superdevkit/Main.java
  - cli/src/main/java/superdevkit/project/Init.java
  - cli/src/main/java/superdevkit/project/Kit.java
  - cli/src/main/java/superdevkit/project/Build.java
  - cli/src/main/java/superdevkit/project/Run.java
  - cli/src/main/java/superdevkit/project/Raylib.java
  - cli/src/main/java/superdevkit/project/Desktop.java
audience: A first-time user on Linux, WSL or Windows who wants to write a SNES game with superdevkit
---

## Purpose

Take a reader from nothing to a superdevkit home on their disk and a first game of their own,
outside it: made with `superdevkit init` (a copy of `examples/hello`), built and run with the
`superdevkit` command for the SNES and for the desktop, and open in Mesen. Afterwards they have
seen every tool the kit needs work once and know where everything is in the home.

## Sections

The page opens, before the first H2, with what a superdevkit home is in two sentences: one
folder with the compiler, the `superdevkit` command, the kit's library, the tools, the examples
and this book; a game lives in a folder of its own, with a `superdevkit.toml` that names the
kit's version, and the home's `superdevkit` command builds it. Then, in one sentence: SNES builds
need nothing; desktop builds need a C++ toolchain (Visual Studio on Windows, gcc or clang on Linux).

1. **Which environment to use** – a short block, before **What you need**, so a Windows user
   does not pick the wrong zip. Three cases: native Linux takes the Linux zip; native Windows
   takes the Windows zip and runs Mesen without any path trick; WSL takes the Linux zip and
   works for everything, `build snes` and `build linux` (WSLg shows the window) as well as
   `build win64`, which shells out to the Windows MSVC that `Desktop.java` finds through
   `vswhere` under `/mnt/c/...` and translates the paths with `wslpath` (ADR-6F60Z709). From
   WSL, Mesen is the Windows Mesen started through `\\wsl.localhost\...` (the `MESEN` and
   `run snes` details stay in **Look at it in Mesen**).
2. **What you need** – per target, from the table in `cli/src/dist/README.md`: the SNES needs
   nothing but the download, which brings its own Java and raylib; Windows needs Visual Studio
   with "Desktop development with C++"; Linux a C compiler with the OpenGL and X11 development
   libraries; the web Emscripten's `emcc`. Any SNES emulator plays the ROM; for source-level
   stepping we use Mesen (MesenCE), with a link to its
   [releases page](https://github.com/nesdev-org/MesenCE/releases). ca65,
   ld65 and clang are needed only to develop the kit; say so in one sentence and point to the
   README of the repository.
3. **Get superdevkit** – download the zip for your system from the
   [releases](https://github.com/skerkewitz/superdevkit/releases)
   (`superdevkit-<version>-linux-x64.zip` or `-windows-x64.zip`) and unpack it anywhere; that
   folder is the home. Show how `<home>/bin` goes on the `PATH`: one `export` line for a Linux
   shell, one PowerShell line for Windows. In one sentence: from a checkout of the repository,
   with JDK 25 or newer, `./gradlew installDist` writes a home without Java and raylib to
   `build/install/superdevkit`. The page writes `<home>` for the folder and `superdevkit` and
   `dampf` from then on. Running the tests is for developing the kit: one sentence, a link to
   [Testing](/inside/testing).
4. **What is in the home** – the folders as a table, each with a phrase, from the distribution
   and the task `releaseZip` in `cli/build.gradle.kts` (what they copy where, with `jre/`,
   `raylib/` and `VERSION`) and its `README.md` (`cli/src/dist`);
   `docs/` is this book.
5. **A first game** – `superdevkit init mygame` makes the game's folder, a copy of `hello`
   (`--from` names another example); say what it changes (the name, the kit's version instead
   of the examples' path, a `CLAUDE.md`), show what it prints and the `superdevkit.toml` it
   writes. After the TOML example, name the keys it has (`name`, `superdevkit`, `sources`,
   `[graphics]`) in one sentence and link
   [The project file](/reference/superdevkit#the-project-file) for every key, its type and its
   default. A plain copy of `<home>/examples/hello` works too, once its `kit` line is replaced
   by the version: one sentence. Build with `superdevkit build snes` in the game's folder and show
   what it prints. Show the short structure of `src/hello.c`
   (`game_init`, `game_tick`, `game_vblank`) with a link to
   [The console API](/reference/console-api), not the whole file.
6. **What you get** – the files the build writes into `build/` (`build/snes/` with the ROM and
   the args file, `build/gen/`, `build/compile_commands.json`), in a short list, each with a
   phrase; link [The generated files](/reference/output-files).
7. **On the desktop** – note first: desktop builds need a C++ toolchain (Visual Studio with
   "Desktop development with C++" on Windows, gcc or clang on Linux); SNES builds work without
   it. Then: the same game built with `superdevkit build linux` (on Windows
   `superdevkit build win64`) and played in a window with `superdevkit run`; the keys of the joypad from the example's README; link
   [The desktop](/guide/the-desktop). Then, in a sentence or two, the browser:
   `superdevkit build web` and `superdevkit run web`, with a link to [The web](/guide/the-web).
8. **Look at it in Mesen** – say in one sentence that any SNES emulator plays the ROM, and that
   the page uses MesenCE because of its C-source stepping, with a link to the
   [MesenCE releases](https://github.com/nesdev-org/MesenCE/releases). Open the ROM with the
   `.dbg` file next to it (or
   `superdevkit run snes`, which takes the Mesen that `MESEN` names, else the kit's `.mesen/`
   (Run.java), with one example of setting `MESEN` for the Linux Mesen; `run snes` hands Mesen
   a Linux path, so the Windows Mesen from WSL opens the ROM through `\\wsl.localhost` instead), step
   through `game_tick` in the C source; link [Debugging in Mesen](/guide/debugging) for more.
9. **When something goes wrong** – the failures a new user meets, each with its fix, in short
   subsections so the page can be skimmed:
   - the command run outside the game's folder (no `superdevkit.toml`);
   - a header not found (dampf's preprocessor sees no PC headers);
   - a construct outside the subset, with one real error line and `dampf check` on the args file
     the build wrote (link [The C subset](/reference/c-subset));
   - `superdevkit: command not found`: `<home>/bin` is not on the `PATH`; point back to the
     `export`/PowerShell line in **Get superdevkit**;
   - `superdevkit build win64` fails with MSVC missing: install Visual Studio's "Desktop
     development with C++", or stay on `superdevkit build snes` (which needs nothing else);
   - the SNES ROM is built but nothing opens it: install a SNES emulator; the page uses MesenCE
     for source-level stepping, with a link to its
     [releases page](https://github.com/nesdev-org/MesenCE/releases);
   - from WSL, the Windows Mesen does not find the C sources: open the ROM through the
     `\\wsl.localhost\...` path of the game's folder, as **Look at it in Mesen** shows.
   Link [The superdevkit command](/reference/superdevkit) and
   [Command line](/reference/command-line) at the end.

## Pay attention to

- Run every command on the page, in a release zip (`./gradlew releaseZip`) unpacked outside the
  repository and a game folder outside both, and copy what it prints; replace the machine's
  paths by `<home>` and `~/mygame`.
- From WSL, the Windows Mesen works; say how the ROM is opened from there, as the README does.
- The desktop window, the browser and Mesen are not opened while writing the page: take the keys
  from the sources, and check `run` and the web with `--plan`.

## Out of scope

- The other commands and options of `superdevkit` (`png`, `sfx`, `win64`, `--plan`, ...): the
  [superdevkit command](/reference/superdevkit) page.
- The other commands of dampf (`check`, `parse`, `profile`, `mir`, `bench`): the command line page.
- Compiling a single C file without the kit (`--entry`): [Compiling a game](/guide/compiling-a-game)
  and the command line page.
- Graphics: [Graphics and sound](/guide/graphics-and-sound).
