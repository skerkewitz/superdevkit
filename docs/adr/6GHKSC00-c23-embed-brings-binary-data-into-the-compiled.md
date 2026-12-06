# ADR-6GHKSC00: C23 embed brings binary data into the compiled program

**Context.** A SNES game ships a lot of data that the CPU does not compute: tiles,
palettes, maps, music, levels, fonts. Up to now the kit converts these to C source
(`bin_to_header.py` and friends) outside the build and checks in a `.h` file with a
`static const uint8_t data[] = { 0x12, 0x34, ... };` body. The pipeline works but has
cost:

- every binary asset needs an extra build step and the generated `.h` is in the
  repository, dwarfing the game's own source;
- a change to the asset forces a regeneration before the next build;
- the editor loads the generated `.h` with its 40k numbers each time, slowing down
  jumps-to-definition and git diffs;
- cross-platform signing of hand-written `.h` bytes against the real binary is awkward
  (someone will edit one file and not the other).

C23 added `#embed`, a preprocessing directive that takes a file path and expands to a
comma-separated list of integer constants — one per byte. Used inside an array
initializer, it brings the binary into the program at build time:

```c
const uint8_t sprite[] = {
    #embed "gfx/sprite.bin"
};
```

**Decision.** dampf's preprocessor accepts `#embed`. The directive takes one argument
of the same two shapes as `#include`: `"file"` (quoted, searched in the directory of
the current source first, then the include path) or `<file>` (searched in the include
path only). The file is read as bytes, and the directive expands to a
comma-separated sequence of decimal integer constants, each 0..255, at the position
of the `#` in the source. No parameters are supported yet (`limit(N)`, `prefix(...)`,
`suffix(...)`, `if_empty(...)`); any token after the file name is an error
(`#embed parameters are not supported yet`). An empty file expands to no tokens.

The path search reuses the `#include` path (the kit's include dir plus the `-I`
directories passed to `dampf build`). That keeps asset lookup aligned with header
lookup so the Makefile's `-I` list is enough.

**Alternatives.**

- *Stay with `bin_to_header.py` + checked-in `.h`.* Works today but keeps the
  cost described above. The game repository can drop a generated file per asset
  once `#embed` is in; the asset itself (the `.bin`) is the authoritative form.
- *Implement `limit(N)` and the other parameters now.* They are useful but not
  needed for the first cut; a game that wants just part of a binary can keep a
  trimmed copy or use `limit` once it ships. Rejected to limit the review surface.
- *Read the file lazily and emit tokens on demand.* dampf's preprocessor returns a
  `String`, so the full expansion is built in memory anyway. For a 40k byte asset
  the expansion is ~200 kB of text, which is well within the preprocessor's
  existing buffers. If a game ships larger single assets (megabytes), lazy
  streaming can be added behind the same directive.

**Consequences.**

- `bin_to_header.py` can retire once the game switches to `#embed`. The check into
  the repository drops a file per asset, and the asset's own `.bin` becomes the
  source of truth.
- The preprocessor's output size grows when `#embed` is used: one decimal number
  (up to 3 characters) plus a comma per byte. For a typical palette or tile
  (a few hundred bytes) the cost is below a kilobyte and matters only once during
  a build.
- No change to the compiler proper: the expansion is plain C initializer syntax
  the parser already handles.
- `docs/subset.md` gains an "embed" paragraph; the "Preprocessor" paragraph is
  unchanged (the subset was already "C99 plus what dampf's preprocessor
  understands", and this adds one supported directive).
- The exec test `c23_embed.c` locks in the semantics against clang `-std=c23`,
  which supports `#embed` natively.
