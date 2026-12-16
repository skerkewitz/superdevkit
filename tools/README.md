# tools

Tools of the dev kit for game developers ([ADR-6F3CJX8T](../docs/adr/6F3CJX8T-superdevkit-is-the-project-and-dampf-is-its.md)).
The converters are part of the `superdevkit` command, in Java (ADR-6F60Z9QJ: building needs nothing
but Java and, for the desktop, a C compiler): `superdevkit png` for pictures, `superdevkit map` for
levels, `superdevkit sfx` for the sound effects, all run by `superdevkit build` from a project's `superdevkit.toml`. Here are the
rest: pages for the browser and a script in Python 3 (no libraries beyond the standard ones). The
scripts for developing the dev kit itself are in [dev/](../dev/README.md).

| Tool | What it does | Call | Writes |
| --- | --- | --- | --- |
| `brr_lab.html` | The editor of a game's sound effects, `assets/sfx/sfx.json` ([docs/sound.md](../docs/sound.md)): opens the folder (a new one starts with one effect per WAV file; WAV files from elsewhere are copied into it), shows the effects as cards (id, priority, the sizes of WAV and BRR, their ratio, the length; sortable) and the samples of the chosen one (the WAV file, which one is active, rate, treble, gain, trim, volume; one button sets the rate of all), plays each sample as the original and as the SNES plays it, the variants one after the other, and the effects with the voices and priorities of the file; shows the total against the audio RAM and the errors the build would stop on. Its conversion is the build's (`superdevkit sfx`), in JavaScript, with integers only: the same bytes, which `SfxTest` checks under Node. A browser page, so not Python; no network, no libraries. | open `tools/brr_lab.html` in a browser | `sfx.json` into the folder (Chrome, Edge) or as a download; a sample's `.brr` on request |
| `pixel_lab.html` | A prototype: turns any picture (photo, painting, a picture from an image model) into an indexed PNG the SNES can show, for `superdevkit png`. No automatic result fits every picture, so a person chooses the steps per picture and compares them side by side: the size and the crop (with the 8:7 pixels of the SNES), how to downscale (nearest, average, median, the dominant colour), colour before, the palette (2, 4 or 8 bits a pixel, index 0 transparent or a colour; ramps of a few steps with a hue shift, as an artist makes them, or k-means), dithering (checkerboard, Bayer, Floyd-Steinberg, Atkinson; strength, pattern levels, only between neighbours in a ramp, not across edges), clean-up (lone pixels, outer outline, inner edges, pixel-perfect lines, merging similar tiles). Shows the original, the result and a kept result B, as on a TV and with a CRT look, the tile grid, the palette (each colour editable) and the budget: colours, unique tiles, VRAM. One palette for the whole picture so far. No network, no libraries. | open `tools/pixel_lab.html` in a browser | `<name>_gfx.png` (indexed, 8 bits, index 0 transparent when the picture has transparency), `<name>.pixel.json` (the settings, to load again), a preview |
| `map_lab.html` | The editor of a game's levels, its `*.map.json` files ([map_lab.md](map_lab.md): how to use it, and the format): opens the game's folder, paints and fills a grid with kinds of cell ("wall", "crumb") and shows the tiles the game draws for them, places objects (Er-Tüp's waves and checkpoints, CatchMe's mouse, cats and cheese), paints the layer behind, draws cells by auto-tiling rules, and gives a level other colours for the same tiles, with undo. For the levels of CatchMe, Steinschlag and Er-Tüp so far; `superdevkit build` brings the files into the game. No network, no libraries. | open `tools/map_lab.html` in a browser | the `.map.json` into the folder (Chrome, Edge) or as a download |

The picture converter, `superdevkit png tiles|tiles2|tiles8|palette|mode7 picture.png NAME out_dir [FIRST]`
(`cli/src/main/java/superdevkit/gfx`): `tiles` cuts an image of up to 16 colours (indexed, or
RGB/RGBA with transparent pixels as colour 0) into 8 x 8 tiles of 4 bits per pixel, in reading order
(a sheet 128 pixels wide has the order of VRAM, so a 16 x 16 sprite at tile n is n, n + 1, n + 16,
n + 17), with its palette in BGR 5:5:5; `tiles2` the same with 2 bits per pixel (4 colours, for BG3
of mode 1 and the layers of mode 0); `tiles8` with 8 bits per pixel (256 colours, 64 bytes a tile,
for BG1 of modes 3 and 4: an indexed PNG uses its palette as it is, an RGB image may have 255
colours besides the transparent one); `palette` reads only the colours of the first row of a strip; `mode7` makes a picture for
mode 7 from an indexed PNG 1024 wide (one byte a pixel, palette index i as CGRAM colour FIRST - 1 + i,
identical 8 x 8 tiles once, at most 256, the map of 128 tiles a row). It writes `NAME.c` and `NAME.h`:
`NAME_tiles[]`, `NAME_pal[]`, `NAME_TILE_COUNT`, `NAME_TILES_SIZE`, `NAME_PAL_SIZE`, and for mode 7
`NAME_map[]`, `NAME_MAP_SIZE`, `NAME_PAL_FIRST`. A project names its pictures in `superdevkit.toml`
(`[graphics]`). The level converter is `superdevkit map` ([map_lab.md](map_lab.md#from-the-level-file-into-the-game),
`[levels]`), the sound converter is `superdevkit sfx` ([docs/sound.md](../docs/sound.md)), and the studio's asset files
(`[assets]`) are compiled by `superdevkit-game` ([docs/studio-asset-files.md](../docs/studio-asset-files.md)).

The converters' tests are Java (`Png2SnesTest`, `MapToCTest`, `SfxTest`). The tests of the BRR Lab, the Pixel Lab and the Map Lab are Playwright tests in a browser,
in [`lab_test`](lab_test/README.md) (`BrrLabTest` runs them). [`web_check`](web_check/README.md)
plays an example's `check.txt` in its web build in headless Chromium, for `ExamplesTest`.
