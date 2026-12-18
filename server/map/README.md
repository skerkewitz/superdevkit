# map

The kit's level converter in Rust (ADR-6HBMHPER): a level file (`*.map.json`, which the Map Lab edits;
[tools/map_lab.md](../../tools/map_lab.md) has the format) to the C header of macros the game is built with. It
is the Java of `superdevkit map` (`cli/src/main/java/superdevkit/map/MapToC.java`) ported method for method,
and gives the same header and the same messages in the same order. The studio's server uses it for the Map Lab:
`check` gives the build's verdict on a file and the look of every cell, so the page draws what the game gets.
When the kit's command is Rust, the build will use it too.

| File | What it is | The Java |
| --- | --- | --- |
| `src/lib.rs` | the level file read and checked, the looks of the cells, the header; `check` for the studio | `MapToC` |
| `superdevkit_map::png` | the kit's PNG reader, from the crate `superdevkit-gfx` ([gfx/](../gfx/README.md)) | `superdevkit.gfx.Png` |
| `src/sprite.rs` | a sprite file as a sheet (ADR-6HFKQTGA): its colours and size, and its layers flattened for the studio | `MapToC.spriteSheet` |
| `src/main.rs` | `superdevkit-map stage1.map.json NAME out_dir`, as `superdevkit map` | `Main.map` |

The JSON reader is the crate `superdevkit-json` (`../json`), which the sound converter uses too.

## How it is held to the Java

- `studioMapDiff` (Gradle, [server/studio.gradle.kts](../studio.gradle.kts)) runs `superdevkit map` and
  `superdevkit-map` on every example's level files and on the cases in `tests/cases`, and compares what they
  print and the header they write; the examples' files include the studio's (`examples/studio/`).
- `tests/cases` holds the level of the Java's `MapToCTest`, one file for each of its mistakes
  (`refused-NN`), and files for what that test does not reach: pictures that are not indexed, not a PNG or of
  4 bits, a sprite file as a sheet and its mistakes (`sprite-*`), own keys with every way of writing a number, unnamed levels, names with letters beyond a to z, and
  more mistakes, each named after what it tries.
- `tests/looks.rs` holds the looks the studio draws to those of the header, on every example, and tries the
  tiles of `tiles` and `edges`, which the header leaves to the game (drawCell in `tools/map_lab.html`), and
  the picture outside the project that the studio does not read.

Where the Java fails with an exception, as for a type of object that is no object while the level has objects
of it, the Rust names the mistake; no case compares those. A change to the format or the header is made in both
converters; the build fails until they agree.
