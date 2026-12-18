# gfx

The kit's pictures in Rust: its PNG reader, and the picture converter of `superdevkit png`, a PNG to SNES tiles
and colours as C. The converter is the Java's `superdevkit.gfx.Png2Snes` ported method for method, and gives the
same files and the same messages; [tools/README.md](../../tools/README.md) and the class comment of `src/lib.rs`
say what each mode makes. The level converter ([map/](../map/README.md)) and the asset compiler
([game/](../game/README.md)) read their pictures with it. When the kit's command is Rust, `superdevkit png` and
the build's pictures will use it too ([docs/command-in-rust.md](../../docs/command-in-rust.md), step 2).

| File | What it is | The Java |
| --- | --- | --- |
| `src/png.rs` | the kit's PNG reader: 8-bit, not interlaced (it was in `map/` before; `superdevkit_map::png` still names it) | `superdevkit.gfx.Png` |
| `src/lib.rs` | `convert` and `generate`: the modes `tiles`, `tiles2`, `tiles8`, `palette` and `mode7` | `Png2Snes` |
| `src/main.rs` | `superdevkit-gfx tiles\|tiles2\|tiles8\|palette\|mode7 picture.png NAME out_dir [FIRST]`, as `superdevkit png` | `Main.png` |

## How it is held to the Java

- `studioPngDiff` (Gradle, [server/studio.gradle.kts](../studio.gradle.kts)) runs `superdevkit png` and
  `superdevkit-gfx` on every picture of the examples and of `dev/`, on the level converter's pictures in
  `map/tests/cases` and on the cases in `tests/cases`, in each of the five modes and in mode 7 also from CGRAM
  colour 129 on, and compares what they print, their exit status and the files they write.
- `tests/cases` holds pictures the examples' do not reach: the reader's mistakes (not a PNG, 16 bits a
  channel, interlaced, an indexed PNG without a palette, data too short, a wrong check of the zlib data),
  grey and grey with alpha, 15, 16, 255 and 256 colours besides the transparent one, a width that is not a
  multiple of 8, palette strips of 8 and 20 colours, an index past the palette, and mode 7's limits.
  `tests/cases/make_cases.py` writes them.
- `tests/png2snes.rs` is the Java's `Png2SnesTest`, test for test: the round trip of tiles of 2, 4 and 8 bits,
  the colours of an RGBA image in the order they appear, the files and BGR 5:5:5, mode 7's map, tiles and first
  colour, and what does not fit.

Where the Java fails with an exception, the Rust names the mistake, and no case compares it: a palette strip
with no row of pixels, a file that cannot be read (the Java prints its exception's text, the Rust the system's
words), and arguments the command does not take (`superdevkit-gfx` words its own usage).
