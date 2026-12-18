# studio

The app of superdevkit studio (ADR-6HB88C5F): one page in the browser for a game's project, served by the
studio's server ([server/](../server/README.md)) and talking only to its API. React with TypeScript, built
with Vite.

What it does so far:

- the project's assets (ADR-6HJ8MJZV), or its files as a tree, the project folder at the top (nothing above it);
  Assets | Files above them switches. The assets come in groups (the game, scenes, actors, levels, sprites,
  animations, pictures, sound), a sprite file with its first sprite and a picture small beside its name; below
  them the chosen asset, the assets it uses and the ones that use it, as the kit's asset compiler finds them
  (`GET /api/assets`). A double click (or Enter, or Open) opens a single asset in a tab of its own with its
  editor, which keeps its state (undo, tools, the level or state shown) while another tab or view is shown: a
  sprite file, a picture or an Aseprite file in the pixel art editor (Pixels, below; ✎ before its name), a level
  file in the Map Lab (Maps, below; ▦), a scene, a kind of actor or an animation file on its page (Pages, below;
  ◆). The game file opens the Game view, the sound effects the Sound view. + Scene, + Actor, + Level and
  + Sprite make one in the first folder of `[assets]` (a scene or a kind beside the game file, which lists it
  in its scenes or its first pool) and open it. Closing the last tab of a file with changes not saved asks,
  and the changes go; those of `sfx.json` and the game file stay, which their views show;
- files open as tabs: code in CodeMirror 6 with highlighting for C, the assembler's files, JSON, TOML and
  Markdown, saved with Ctrl+S; pictures as pictures, at three times their size;
- new file, new folder, rename and delete;
- what changes on disk (an agent, the build) appears at once: in the tree, and in an open file without
  changes of its own; a file with changes says that the disk has another version and lets you choose;
- building and running the game: a target (the web, this machine's desktop, the SNES in Mesen), Build,
  ▶ Run and ■ Stop. The output of the kit's command appears below the files, errors and warnings in their
  colours, and a place such as `src/game.c:12:5` opens the file at that line. ▶ Run on the web builds for
  the web and plays the game in the Game tab; on the desktop it opens the game's window, on the SNES
  Mesen. Stop ends the build, or the game it started.
- a bar of views on the far left: Project (the assets and the files, as above), Sound, Game and Explorer;
- Sound: the BRR Lab on the project's `sfx.json` (`[sound] sfx`; a project has one). The sound explorer in
  the sidebar lists the effects with their numbers and sizes (add, reorder, remove) and the WAV files no
  effect uses; the Lab beside it has the file's voices, the audio RAM it takes and the build's errors,
  linked to their lines in the Project view; the chosen effect's samples with rate, treble, gain, trim and
  volume, each played as the original or as the SNES plays it, with the wave of both; and the pads, which
  play the effects as the game does (voices and priorities). The server converts with the kit's converter.
  WAV files dropped on the Lab are copied into the folder of `sfx.json`. The Lab and a tab of `sfx.json`
  in the Project view work on the studio's one copy of the file: each sees the other's changes, and one
  Save (Ctrl+S in either) writes them; a dot on ♪ says that it is not saved. Changes on disk reach the Lab
  as they reach the editor, and a project without the file can make it, one effect for each WAV file.
- Maps: the Map Lab on a level file (`*.map.json`, tools/map_lab.md), in its four stages (ADR-6HBMHPER,
  ADR-6HEG22RP, ADR-6HFMBJQX), in a tab of the Project view of its own (Maps was a view of its own until
  ADR-6HJ8MJZV). Its bar chooses the level shown when the file has several. The Lab draws the level with
  the looks the server's converter chooses, has the kinds with their looks and counts (red for a kind a level
  has once, when it has none or several) and the level's numbers, and the build's verdict, a mistake linked to
  its line in a text tab, and says when superdevkit.toml does not list the file yet. Painting (B) and filling (F) with the left button, erasing with the right,
  taking the kind under the pointer with the middle one, `1` to `9` for a kind, the grid (G), the zoom, undo
  and redo (Ctrl+Z, Ctrl+Y). A painted cell shows its kind's own look at once and its real one, with its
  neighbours', when the server has answered. A kind a level has once moves where it is painted. The Lab
  and a tab of the file share one copy, as for `sfx.json`, and a save changes only the lines that changed.
  The layers (objects, level, behind; O, L, K; each with an eye) are edited one at a time. Objects: their types
  with their pictures and counts and the kinds of actor they spawn in the game (from the actor files' `spawn`),
  a click on an empty place puts one there (one a level has once moves there), dragging moves one, the
  chosen one's fields, the right button or Del removes one. The layer behind moves at its speed as the view
  scrolls, as in the game; it is painted with blocks of its sheet, a click or a drag over several in the sheet
  at the left (X mirrors them), filled, and given its speed, its pictures (+ Picture, from which cell) and
  their size; + Layer behind makes one. + Kind, + Type and + Objects make kinds and types. The panel at the
  right (`MapSettings.tsx`, the edits in `mapEdit.ts`) has Settings (R: the chosen kind, its name, character,
  colours, place in the list and how it is drawn, one block, rules of auto-tiling with their patterns, blocks,
  mirroring and the kinds it joins, or 16 edges from a tile; the chosen type, its grid, count, line, picture,
  fields and choices; the colours of the picture behind), Pictures (P: the file's sheets, one of the project
  or a PNG from elsewhere copied into the first folder of `[assets]`), Colours (C: the palettes of the open
  level, a copy of a picture's to change, its colours marked and turned by hue, saturation and brightness,
  each one the SNES has) and Level (its name and size, new, copied, moved and deleted levels, the numbers
  every level has). Greys (V) shows the brightness alone. The panel refuses only a taken name or character;
  the converter's verdict says whether the build takes the rest.
- Game and Pages: the game's asset files ([docs/studio-asset-files.md](../docs/studio-asset-files.md)) as pages
  (ADR-6HDRD33B). The Game view has the game file's page; its sidebar says whether the build takes the files, or
  its first mistake, and lists the scenes in the game's order and the kinds of actor in the pools' order, each
  opening its tab. A scene, a kind of actor or an animation file has its page in a tab of the Project view of
  its own (ADR-6HJ8MJZV). A page shows: a kind's pool, one actor or many, hitbox,
  fields, walking, look and spawn points; a scene's map, variables and texts; the game's scenes, pools,
  variables (saved, on the debug menu) and change events. A kind and a scene have their states as a list, with
  a drawing above (a box a state, an arrow for each "go to" of their rows, with its row's condition; click a
  box to choose the state), and the events of the chosen state, or of every state, with their rows as
  sentences: "if [condition] then", "otherwise if", "set [what] to [value]", "go to [state]", "for each
  [kind]", each moved, removed and added in place. A condition or a value is a formula: as it is typed it
  offers the names the place may use, the actor's fields, the variables, the states, the choices, the
  animations, the kinds of cell and the library's entries with what they do (↑ ↓ and Enter or Tab take one).
  After each change the server checks the files as the build does, and the mistake is shown on its row. Undo
  and redo of each file (Ctrl+Z, Ctrl+Y outside a field), Save (Ctrl+S); the page and a text tab of the file
  share one copy, as for the Map Lab. The screen, the fonts and the animations stay text for now.
- Pixels: the pixel art editor ([docs/studio-pixel-editor.md](../docs/studio-pixel-editor.md), ADR-6HE1YR61) on
  the project's sprite files and indexed PNGs, each in a tab of the Project view of its own (✎ before its name),
  opened from the assets (+ Sprite there makes a sprite file in the first folder of `[assets]`). A tab keeps its
  drawing, undo and tools while another tab or view is shown, and only the tab shown takes the keys; an
  Aseprite file's tab shows the import, and then the sprite file it became. It draws on a sprite's frame, or on the whole picture, zoomed, with a grid of
  pixels and one of 8 x 8 tiles: pencil (B; a stroke stays a pixel wide), eraser (E), fill (G), line (L),
  rectangle (U), picker (I), the left button with the first colour, the right one with the second (X swaps
  them). The colours are the picture's palette, each set in the SNES's 0 to 31 a channel; a sheet can be shown
  in a palette strip of the project, as the game shows it in other palettes. A sprite file has its layers (shown
  or not, added, moved, taken away), its frames in a strip below (`,` and `.` step through them; + row adds a
  row), the frames before and after it faintly (onion skin), and its animations: their frames, their ticks a
  frame, and the chosen one playing as the game plays it. Undo and redo of every stroke (Ctrl+Z, Ctrl+Y), Save
  (Ctrl+S) writes the PNGs that changed and the sprite file.
  The assets list the Aseprite files (`.aseprite`, `.ase`) too: one chosen shows the sprite file it becomes
  (`aseprite.ts`, ADR-6HE5WV09), its name and its sprites' size to choose, and what changes on the way, and
  Make the sprite file writes it and opens it.
  Selections: select (M) a rectangle of the frame, move (V) it or the whole frame, Ctrl+C, Ctrl+X and Ctrl+V
  (pasted pixels float until something else changes), Delete, Ctrl+A, Esc, flip with Shift+H and Shift+V;
  shading (D) steps a pixel along the palette between the two colours; the pencil, eraser, shading, line and
  rectangle are 1 to 8 pixels wide (`[` and `]`). Frames move (◀ move, move ▶, or dragged in the strip) and are
  removed, the animations following them; Enter plays the chosen animation on the canvas.
- Explorer (ADR-6HGBK23G): one function of the project as the last SNES build compiled it, with the whole
  program. The list has every function by its worst case (unbounded first; `inl` marks one inlined at every
  call; the kit's functions can be hidden). The view opens at the function the editor's cursor was last in.
  Its C lines stand on the left, each with the cycles of its code (`+` when calls come on top), its code on
  the right: the C lines as the listing heads them, the instructions with their master cycles and the MIR they
  come from; a line and its code are lit together, a click on a C line scrolls to its code, one on its number
  opens it in the editor. A function inlined at every call shows its copies, each with the function it is in;
  the lines of what a function inlined are links to it. While the view is shown, a change of a source
  (`.c`, `.h`, `.s`, an asset file, `superdevkit.toml`) starts `superdevkit build snes` quietly (not in the
  Output panel; after the running job, if one runs), and the view marks the instructions the build added and
  says how many went and how the worst case changed. `explorer.ts` has the logic.

The web build runs in a frame from the studio's own address, so it could read the studio's token; it is
the project's own game. Next: a sprite kept once when several kinds of actor use it, and the sprites packed per
scene ([the brainstorm addendum](../docs/archive/brainstorm/studio-assets-addendum_2026-12-17.md)'s point 2); the studio tried by the person it is for, and the pixel art editor's next stages
([docs/studio-pixel-editor.md](../docs/studio-pixel-editor.md)).

## Working on it

```
npm ci                                                        # once
npm run build                                                 # type check and build into dist/, which the server serves
npm test                                                      # the unit tests (vitest)
```

While working on the page, Vite serves it with reloading, and the server runs beside it:

```
cargo run --manifest-path ../server/Cargo.toml -- --port 7400 --no-open path/to/game
npm run dev
```

Then open `http://localhost:5173/?token=…` with the token the server printed. Vite passes `/api` on to port
7400 (`STUDIO_PORT` names another).

In Gradle, `studioWebBuild` runs `npm ci` when needed and the build, which the installation copies into its
`studio/` (ADR-6HEFQG2N), and `studioWebCheck` the tests after it; both are part of `./gradlew build`.

## Files

| File | What it is |
| --- | --- |
| `src/main.tsx` | takes the token from the address and starts the app |
| `src/App.tsx` | the window: the views, tree, tabs, the open documents, the actions on files, the changes on disk, building and running |
| `src/Output.tsx` | the output of the last build or run |
| `src/outputText.ts` | the places in a line of output, and how a line reads (error, warning); not `output.ts`, which Windows would take for `Output.tsx` |
| `src/Tree.tsx` | the tree of the project's files |
| `src/AssetView.tsx` | the Project view's assets: the groups with their pictures, and what the chosen asset uses and what uses it |
| `src/assetList.ts` | the assets in groups, "used by", where an asset opens and the editor of its tab |
| `src/tabs.ts` | the Project view's tabs: an asset's tab apart from its file's text, their names, and what closing one does to the documents |
| `src/PixelView.tsx` | the pixel art editor: its state (`usePixels`), a tab of it (`PixelTab`), the editor and the Aseprite import |
| `src/Editor.tsx` | CodeMirror with the studio's colours |
| `src/SoundLab.tsx` | the Sound view: its state (`useSound`), the sound explorer and the BRR Lab |
| `src/sfx.ts` | sfx.json read and written in the kit's layout, and the lab's rules that need no converter |
| `src/MapLab.tsx` | the Map Lab: a level file's tab (`MapTab`) with its state (`useMaps`, with the server's looks, the pictures and undo), the Lab, and a new level file |
| `src/maps.ts` | level files read and written as tools/map_lab.html writes them, the edits of cells (paint, fill, the line of a stroke), of objects (grid, new ones, their boxes and pictures, the kinds they spawn) and of the layer behind (its scrolling, stamps, fill, size) |
| `src/api.ts` | the client of the server's API |
| `src/paths.ts` | paths in the project, and how a file is shown |
| `src/studio.css` | the look; the colours are Krautrecker's, so the tracker fits in when it moves here |
