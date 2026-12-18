# project

A project of the kit in Rust: the kit's TOML reader, `superdevkit.toml` read and checked, and the kit a
project builds with. It is the Java of `cli/src/main/java/superdevkit/project` (Toml, Project, Kit) ported
class for class, with the same messages, the line of a mistake included. The studio's server reads the
project file through it (`../src/paths.rs`), so the studio takes what the build takes; the command will use
it once it is Rust ([docs/command-in-rust.md](../../docs/command-in-rust.md), step 3).

| File | What it is | The Java |
| --- | --- | --- |
| `src/toml.rs` | the TOML reader of the kit's own (ADR-6F3CJZBY): the subset superdevkit.toml uses, the tables in the file's order; its values answer `get`, `as_str`, `as_array` and `as_table` as the `toml` crate's do | `Toml` |
| `src/project.rs` | superdevkit.toml read and checked: every key, the pictures with the sprite files' sheets, the level files, the assets, the sound, `before`, the defines per target | `Project` |
| `src/kit.rs` | the kit folder: `kit = "..."`, else the installation of the version the project needs; where dampfr, superdevkit-game and superdevkit-studio lie | `Kit` |
| `examples/read.rs` | `read superdevkit.toml VERSION [INSTALLATION]` for `studioProjectDiff`: all that is read, then the kit and its programs | `tests/read/Read.java` |

The Java reads the kit's version from dampf; here `read` and `Kit::of` take it, and `Kit::of` takes the
folder of the command that runs, which the Java has from its launcher. `Kit::of` does not check the
installation's source stamp yet: that comes with the stamp (SourceStamp) into the command.

## How it is held to the Java

- `tests/toml.rs` is TomlTest, test for test, with letters past ASCII, which the gate's cases do not have.
- `tests/project.rs` is the half of ProjectTest that reads and checks project files and finds the programs,
  test for test; the other half (the plans of the builds, `init`, the symbol check, `run web`'s server) comes
  with the command.
- `studioProjectDiff` (Gradle, [server/studio.gradle.kts](../studio.gradle.kts)) reads every
  `superdevkit.toml` of the examples and of `dev/` and the project folders in `tests/cases` with the Java
  (`tests/read/Read.java`, a source file started on the command's classes) and with the example `read`. It
  reads each once with no installation and once with the repository standing for one, so the version check and
  the programs' places are compared too, and compares all they print. `tests/make_cases.py` writes the cases:
  one for each mistake the reader and the checks name, and some that pass with every key. Where the Java ends
  with an exception other than `Project.Error`, no case compares them, and the Rust gives a message of its own:
  a project file that is not UTF-8 or cannot be read, a path of `[graphics]` or `[sound] music` that Java's
  paths refuse or that has no name (`/`), an asset folder given as an absolute path, and a folder that cannot
  be read while the sprite files are looked for. Past ASCII the reader differs from the Java in a few
  characters, none of them in a key the kit takes: Rust's letters and numbers in a key are not quite Java's
  (marks that are alphabetic, numbers that are no digits, letters past U+FFFF), and `\uD800` (half of a
  surrogate pair, which a Rust string cannot hold) is U+FFFD.
