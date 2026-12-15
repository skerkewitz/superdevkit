# ADR-6HB5FPXW: A project may build for the SNES with dampfr, called as a program of its own

**Context.** dampfr, dampf written in Rust (ADR-6H7WYDFK), builds every example to dampf's ROM, with
the same files beside it, and refuses and warns about what dampf does with the same text. Until now
only the kit's own builds ran it, to compare it with dampf; a game could not build with it. dampf
runs inside the `superdevkit` command, in its Java. dampfr is a program of its own.

**Decision.** A project chooses its SNES compiler in `superdevkit.toml` with a top-level key
`compiler`: `"dampf"` (also when the key is missing) or `"dampfr"`. With `"dampfr"`,
`superdevkit build snes` (and `run snes`, which builds first) calls dampfr as a process, with the
argument file the build writes anyway (`build/snes/<name>.args`, now with its paths in quotes) and
dampf's headers, the ones dampf in the command uses. It writes the same files: the ROM, the debug
file, the labels, the assembly and the timing report. Its warnings and errors reach the user as
dampf's do; its other lines ("wrote ...", the note on the C subset) are left out, as they are for
dampf in the command.

The command looks for dampfr first in the installation it runs from (`bin/dampfr`, which
`./gradlew installDist` and the release zip put there), then, in a repository of the kit, in
`compiler/dampfr/target/release/` (what `./gradlew build` and `cargo build --release` write). The
installation's stamp covers dampfr's sources, so an installation older than the repository it
builds with is refused, as it is for dampf.

On Windows, `compiler = "dampfr"` is refused with a message that says so: dampfr's paths are those
of Linux so far, and on Windows its debug file and messages would name other paths than dampf's.
Windows follows in a change of its own: the paths, a Windows job in CI that compares the examples,
dampfr in the Windows zip.

**Alternatives.**

- dampfr as a library called from Java (JNI or the foreign function interface): one process, but
  native code in the command's Java, built for every system, for a compiler that takes a fraction
  of a second.
- An option of the command line (`superdevkit build snes --compiler dampfr`) instead of the
  project's file: a choice to repeat with every call, and `run` and `serve` would need it too.
- dampfr in place of dampf for every project: not before it has been used on games for a while and
  runs on Windows.

**Consequences.** The Linux zip holds `bin/dampfr`; a zip built without Cargo would lack it, so
`releaseZip` refuses to build one. `installDist` needs Cargo for dampfr and installs without it
otherwise. A test builds every example through `superdevkit build snes` with both compilers and
compares the files; `dev/check_release.sh` does the same for the zip's example.
