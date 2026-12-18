# server

The server of superdevkit studio (ADR-6HB88C5F): a small web server on this machine that serves the
studio's app ([studio/](../studio/README.md)) and a REST API on the files of one project folder. Rust, a
Cargo workspace of its own; the program is `superdevkit-studio`. The workspace also holds the kit's sound
converter in Rust ([sfx/](sfx/README.md)), which the BRR Lab uses, its level converter ([map/](map/README.md)),
which the Map Lab uses, its PNG reader and picture converter ([gfx/](gfx/README.md)), the asset compiler
([game/](game/README.md)), which `superdevkit build` runs for a project with `[assets]` and the studio's pages
check with, the JSON reader they share (`json/`), and the kit's reading of `superdevkit.toml`
([project/](project/README.md)), which the server reads the project file with.

```
superdevkit studio [PROJECT] [...]   # the kit's command starts the installation's bin/superdevkit-studio
cargo run -- path/to/game            # or, in the game's folder: cargo run --manifest-path .../server/Cargo.toml
superdevkit-studio [--port N] [--web DIR] [--no-open] [--poll] [--no-host-check] [--superdevkit CMD] [PROJECT]
```

Every release has it (ADR-6HEFQG2N): `./gradlew installDist` puts the program, built with `cargo build
--release` (`studioServerBuild`), into `bin/` and the page (`studioWebBuild`) into `studio/` of the
installation, and `superdevkit studio` starts it with the arguments as they are.

It opens PROJECT, a folder with `superdevkit.toml` (the current one without), prints an address such as
`http://127.0.0.1:41234/?token=…` and opens it in the browser (`BROWSER` names another program,
`BROWSER=true` none; from WSL, Windows' browser). Without `--web` it serves `studio/` of the superdevkit
home whose `bin/` holds the program, else `studio/dist` of this repository, which `npm run build` in
`studio/` makes. `--poll` asks the files for changes every second, for
a folder where the system does not report them (under WSL, a Windows folder in `/mnt`).

It builds and runs the game with the kit's own command, `superdevkit`: the one `--superdevkit` names, else
the one beside the program (`bin/` of a home), else the one `./gradlew installDist` put into this repository
(`build/install/superdevkit/bin`), else `superdevkit` on the PATH. It prints which one it uses, or that it found none.

## Building and running

A job is `superdevkit build TARGET .` or `superdevkit run TARGET .` (`src/jobs.rs`), run in the project
folder with the targets snes, linux, win64 and web; one at a time. What it prints goes to the open pages
line by line, with the project folder's path taken out (`src/game.c:12:5`, not the path on this machine).
The job has a process group of its own, so stopping it also ends what it started: the game's window,
Mesen. `run web` is refused: the kit's own run of the web serves the page and opens a browser of its own,
and the studio shows the web build itself, from `/game/`. It stays a process until the kit's command is
Rust and the server can call it as a library.

## The BRR Lab's conversions

The page converts nothing itself: `src/sound.rs` converts a sample with the settings the Lab shows, and
checks a whole `sfx.json` (the text being edited, not only the file's) as the build checks it, with the
crate `superdevkit-sfx`, which gives the bytes and messages of `superdevkit sfx` (ADR-6HBDC88Z). A sample
comes back with its sizes and, as base64 of 16-bit samples, what went into the encoder and the voice as the
S-DSP plays it at 32 kHz. Conversions are kept by file, length, time and settings, so a check after an edit
converts only what changed. A sample's file must lie in the project, as every path of the API. With songs of
Krautrecker's in the project, the build checks the room their driver leaves; the studio checks the room next
to the kit's driver and says so.

## The Map Lab's looks

The page chooses no look itself: `src/maps.rs` checks a level file (the text being edited, or the file's) as the
build checks it, with the crate `superdevkit-map`, which gives the header and messages of `superdevkit map`
(ADR-6HBMHPER), and answers with the look of every cell of every level the build takes: a block of a sheet,
mirrored or not, or the 8 x 8 tiles of `tiles` and `edges`, which the game draws itself. A mistake that comes
after the rows, such as an object of no type, keeps the looks. The pictures are read as the build reads them,
and must lie in the project; `GET /api/map/picture` gives a picture's pixels, so the page draws a sheet in any
palette.

## The check of the asset files

The pages of the asset files and the Game view check no file themselves: `src/game.rs` checks the project's
asset files (with the texts the pages have not saved in place of their files) as the build checks them, with
the crate `superdevkit-game` (ADR-6HDRD33B), and answers with the build's first mistake and what the pages'
menus offer: the library's
entries with what they do, the level files' kinds of cell and types of object, the pictures, the songs and the
joypad's buttons. It takes from `superdevkit.toml` what the build passes the asset compiler (`[assets]`,
`[levels]`, the folders of the game's headers, the names of `[graphics]` and `[sound] music`), by the rules of
`Project.java`, and the kit's library from `kit`, else from the installation of the kit's command. The library
and the level files are the only files it reads outside the project's API, and it gives only their names back.

## The asset view's list

The Project view's assets (ADR-6HJ8MJZV) come from `src/assets.rs`: the kit's asset compiler reads the asset
files and the level files leniently and says which other assets each one names, in the places where the build
looks a name up (`superdevkit_game::assets`, server/game/src/uses.rs); a file it cannot read is listed and names
nothing. The server adds what `superdevkit.toml` and the folder have besides: every PNG (with its name when it
is a picture of `[graphics]`), the songs of `[sound] music`, the sound effects' file and Aseprite's files.

## The pixel art editor's files

The pixel art editor (ADR-6HE1YR61) draws on the project's sprite files and indexed PNGs. `src/pixels.rs` lists
them, with each PNG's size and whether it has a palette, and the folders of `[assets]`, where a new sprite file
goes. The pixels come from `GET /api/map/picture` as the build reads them; the page writes the PNGs (it encodes
them itself) and the sprite file with `PUT /api/files`. It imports Aseprite's files itself too (ADR-6HE5WV09),
reading their bytes with `GET /api/files`. Whether the build takes a sprite file is the Game view's
check, as for every asset file.

## The Explorer view's build

The compiler explorer (ADR-6HGBK23G) shows what the last `superdevkit build snes` wrote: `src/explorer.rs`
reads the newest timing report of `build/snes` and its listing (`NAME.s`, or its parts `NAME_1.s`,
`NAME_2.s`, ... for a ROM of several modules), cuts the listing into functions and C lines, and gives the page
paths of the project, or of the kit from `lib/` or `include/` on. A function inlined at every call has no
section; the report's note names its lines, and its copies are the runs of those lines in its callers. The
page asks for the build itself, a job with `quiet`.

## The project folder is the studio's world

Every path of the API is relative to the project folder and made of plain names: no `..`, no `.`, no
empty names, no `\` or `:`. What a path names, after symbolic links, must lie in the folder; a link that
leads out of it is refused, one that stays inside is followed. `.git` is neither listed, read nor written.
`src/paths.rs` has the rules, and its tests and `tests/api.rs` try to get around them.

## Who may talk to it

Any page open in the same browser can send requests to 127.0.0.1, so (`src/guard.rs`):

- the server listens on 127.0.0.1 only;
- `Host` must be `127.0.0.1:<port>` or `localhost:<port>` (against DNS rebinding);
- an `Origin`, if the browser sends one, must be the server's own;
- every request to `/api/` carries the token of the printed address, as `Authorization: Bearer <token>`,
  or `?token=<token>` for EventSource, which cannot set headers.

`--no-host-check` leaves out the checks of `Host` and `Origin`, for a browser that reaches the port through
a tunnel or a proxy under another address, such as the browser of Orca's desktop app; the token alone
guards the API then. A refused request is printed with the `Host` or `Origin` it had.

## The API

| Request | Does |
| --- | --- |
| `GET /api/project` | `{"name", "folder", "desktop", "superdevkit", "sfx"}`: `name` of `superdevkit.toml`, the folder's name, this machine's desktop target (linux or win64), whether the kit's command was found, and the sound effects' file (`[sound] sfx`, or null) |
| `GET /api/dirs`, `GET /api/dirs/<path>` | the folder's entries, `[{"name", "dir", "size"}]`, folders first |
| `POST /api/dirs/<path>` | makes the folder; its parent must exist |
| `GET /api/files/<path>` | the file's bytes |
| `PUT /api/files/<path>` | the body becomes the file, written beside it and renamed over it, so no reader sees half of it |
| `DELETE /api/entries/<path>` | removes the file, or the folder with all it holds (a link itself, not where it leads) |
| `POST /api/move` | `{"from", "to"}`: renames or moves; nothing may be at `to` |
| `GET /api/events` | server-sent events: `change`, a JSON list of the paths that changed on disk; `job-start` (the job), `job-line` (`{"id", "line"}`), `job-end` (`{"id", "exit", "stopped"}`); `lost` when the page fell behind and should read files and job again |
| `GET /api/jobs` | the current or last job, `{"id", "command", "target", "running", "exit", "stopped", "quiet", "lines"}` (its last 5,000 lines); `null` before the first |
| `POST /api/jobs` | `{"command": "build"\|"run", "target", "debug", "quiet"}`: starts it; 409 while one runs, 503 without the kit's command. `quiet`: the Explorer view's build, whose output the pages do not open |
| `POST /api/jobs/stop` | stops the running job and what it started; 404 if none runs |
| `POST /api/sfx/sample` | `{"file", "rate", "treble", "gain", "trim", "volume"}` (dB in steps of 0.5): the WAV converted, `{"source", "pitch", "rate", "bytes", "blocks", "frames", "clipped", "filters", "samples", "seconds", "snr", "input", "played"}`; 422 for a file that is no WAV the converter reads |
| `POST /api/sfx/check` | `{"path", "text"}`: the `sfx.json` at `path`, or `text` in its place, checked as the build checks it: `{"read", "errors", "lines", "bytes", "space", "entries", "songs", "effects"}`, the errors with `path:line` |
| `POST /api/map/looks` | `{"path", "text"}`: the level file at `path`, or `text` in its place, checked as the build checks it: `{"read", "errors", "name", "listed", "cell", "sheets", "looks", "levels"}`; `name` is its header's (the one in `[levels]`, else the file's), `listed` whether `[levels]` has it, `sheets` `[{"name", "file", "width", "height", "blocks", "palette"}]`, `looks` `[{"kind", "sheet", "palette", "block", "x", "y", "tiles"}]` (`x`, `y`: mirrored), `levels` `[{"width", "height", "cells"}]` with a number into `looks` a cell, or null for a level the build refuses, `kinds` each kind's look as a cell of its own; without `read`, no looks |
| `GET /api/map/files` | the project's level files, `[{"path", "name", "listed"}]`: every `*.map.json` not in a hidden folder, `build`, `node_modules` or `target`, the name of its header, and whether `[levels]` lists it |
| `GET /api/map/picture?path=` | a PNG of the project, or a sprite file's sheet, its shown layers flattened (ADR-6HFKQTGA): `{"width", "height", "palette", "pixels"}`, the palette as `[r, g, b, a]` a colour (null when it has none), the pixels as base64, a byte a pixel when it has a palette, else four; 422 for a file that is no PNG the build reads |
| `POST /api/game/check` | `{"texts": {path: text}}`: the asset files of `[assets]` checked as the build checks them, each text in place of its file: `{"files", "error", "menus"}`; `files` the asset files' paths, `error` the build's first mistake as it prints it (`path:line: text`) or null, `menus` `{"entries", "maps", "graphics", "songs", "buttons"}`, the entries `[{"name", "kind", "asks", "text", "from"}]` (`kind` condition, value or action; `from` the header, or "built in"), the maps `[{"name", "file", "cells", "objects"}]` |
| `GET /api/explorer` | the functions of the last SNES build: `{"listing", "built", "functions"}`, the listing's files (null before the first build), when it was written (ms since 1970), and each function's `{"label", "name", "file", "first", "last", "best", "worst", "note", "inlined", "hot"}` |
| `GET /api/explorer/function?label=` | one function: `{"function", "source", "copies"}`, its C lines `[{"line", "text"}]`, and its code, a copy a function inlined at every call has in a caller: `[{"caller", "blocks"}]`, a block a C line `{"file", "line", "text", "cost", "code"}`, `code` its instructions, labels, directives and MIR `[{"kind", "text", "cycles"}]`; 404 for a function the build does not have |
| `GET /api/assets` | the asset view's list (ADR-6HJ8MJZV): `{"folders", "assets"}`, the folders of `[assets]` and every asset, `[{"kind", "name", "path", "uses", "picture", "cell"}]`: the asset files, the level files, the PNGs (named when they are pictures of `[graphics]`), the songs, the sound effects' file and Aseprite's files; `uses` the paths of the assets it names, as the asset compiler finds them (`superdevkit_game::assets`); `picture` a PNG that shows it, and `cell` the size of the sprite of it that does |
| `GET /api/pixels/files` | what the pixel art editor draws: `{"folders", "sprites", "pictures", "aseprite"}`, the folders of `[assets]`, the sprite files (`*.sprite.json`), the PNGs, `[{"path", "width", "height", "indexed"}]`, and Aseprite's files (`*.aseprite`, `*.ase`), of the project, not in a hidden folder, `build`, `node_modules` or `target` |
| `GET /game/<path>` | the project's web build, `build/web` (`/game/` is its `index.html`), never cached; without the token, since the page loads its own files |

Errors answer `{"error": "…"}` with 400 (not a path in the project), 401 (no token), 403 (outside the
project, or another host or origin), 404, 409 (something is already there) or 500.

## Tests

`cargo test`, for the server and the converters (in Gradle `studioServerTest`; the tests of the jobs use
a shell script in place of the kit's command, so they run without the kit), clippy with the rules of
`Cargo.toml` (`studioServerClippy`; a warning fails the build with the Rust of `rust-toolchain.toml`, the
same version as dampfr's), and `studioSfxDiff`, `studioMapDiff`, `studioPngDiff`, `studioMusicDiff` and
`studioProjectDiff`, which compare the sound, level and picture converters, the reading of Krautrecker's songs
and the reading of `superdevkit.toml` with the build's ([sfx/](sfx/README.md), [map/](map/README.md), [gfx/](gfx/README.md),
[project/](project/README.md)). All are part of `./gradlew build` and are skipped on a machine without Cargo, but
not in CI.
