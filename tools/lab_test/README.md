# The labs' tests

Playwright tests of the pages in `tools/`, in headless Chromium.

`brr_lab.spec.js` tests [`tools/brr_lab.html`](../brr_lab.html): opening a folder
with and without `sfx.json`, loading files and copying them into the open folder, the cards
(adding, renaming, moving and removing effects, their sizes, sorting, choosing one by mouse and
by keyboard), dropping WAV files, every setting of a sample and the rate of all, the errors the
build stops on, playing, the voices and priorities, and saving into the folder or as a download. The last test saves a `sfx.json` from the Lab, runs the installed
`superdevkit sfx` on it and compares the BRR, pitch and frames with the ones the Lab shows and
downloads.

The browser's dialogs are not driven: "Open folder" gets a stand-in for the File System Access API
(`window.__folder`, written files in `window.__written`), "Load files" its files through
Playwright's file chooser, and every sound started is recorded in `window.__played`.

`pixel_lab.spec.js` tests [`tools/pixel_lab.html`](../pixel_lab.html): opening a picture, every
preset (the palette within its limit, every colour of 15 bits), bits per pixel, transparency and
the outline, editing a colour, the snapshot and the view options, and saving and loading a
recipe. The last test saves the PNG, runs the installed `superdevkit png tiles` on it and compares
the palette with the one the Lab shows.

`map_lab.spec.js` tests [`tools/map_lab.html`](../map_lab.html) on the level files of
`examples/catchme`, `examples/steinschlag` and `examples/ertuep`: every tile against the rule of `maze.c`, painting, filling, erasing, undo and
redo, saving (only the changed row differs, unknown keys stay, a file changed on disk is not
overwritten without asking), files with mistakes, and the download of a browser that cannot write
into a folder, the kinds a level has once, the numbers per level, the layers (choosing, hiding,
painting the one behind), the rules of auto-tiling, palettes, objects, and pictures changed on disk; new
pictures, kinds, types of object, levels and files. A script error in the page fails the test. One test runs the installed
`superdevkit map` on levels without any order in them and compares the look of every cell with the one the page draws. `SLOW_DISK=100 npx playwright test map_lab` makes
the stand-in disk slow, which shows a test that does not wait.

Once, to install Playwright and its browser (into `~/.cache/ms-playwright`):

```bash
cd tools/lab_test
npm ci
npx playwright install --only-shell chromium
```

Then `npx playwright test` here, or `./gradlew build` (`BrrLabTest` runs them all, which skips with a message
when Playwright is not installed, and installs the distribution first for the tests against the converters).
