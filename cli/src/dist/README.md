# superdevkit

A development kit for SNES games written in C: dampf (the C compiler for the 65816), the kit's
library for the SNES, the desktop and the web, the `superdevkit` command that builds a game and
converts its pictures and sounds, the tools, and examples. This folder
is a superdevkit home: everything a game needs is here.

`QUICKSTART.md` next to this file has the short path from a fresh unpack to a running game. The
full documentation is the book in `docs/`: `docs/guide/getting-started.md` walks through
everything the Quickstart leaves out, `docs/reference/console-api.md` describes the functions a
game calls, and `docs/glossary.md` lists the terms. The same book, rendered, is at
https://skerkewitz.github.io/superdevkit/book/, and some of the examples can be played at
https://skerkewitz.github.io/superdevkit/example/.

A release zip brings its own Java, so you do not need to install one. What else you need depends
on the target:

| Target | Command | You need |
| --- | --- | --- |
| SNES | `superdevkit build snes` | nothing else; any SNES emulator plays the ROM. We use [MesenCE](https://github.com/nesdev-org/MesenCE/releases) (debugger, C source stepping) |
| Windows | `superdevkit build win64` | Visual Studio with "Desktop development with C++" |
| Linux | `superdevkit build linux` | a C compiler and the OpenGL and X11 development libraries |
| Web | `superdevkit build web` | the Emscripten SDK, with `emcc` on the PATH |

`superdevkit run` without a target builds for the system you are on, so on Windows it needs Visual
Studio. Without it, use `superdevkit build snes`.
