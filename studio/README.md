# studio

The app of superdevkit studio (ADR-6HB88C5F): one page in the browser for a game's project, served by the
studio's server ([server/](../server/README.md)) and talking only to its API. React with TypeScript, built
with Vite.

What it does so far:

- the project's files as a tree, the project folder at the top (nothing above it);
- files open as tabs: code in CodeMirror 6 with highlighting for C, the assembler's files, JSON, TOML and
  Markdown, saved with Ctrl+S; pictures as pictures, at three times their size;
- new file, new folder, rename and delete;
- what changes on disk (an agent, the build) appears at once: in the tree, and in an open file without
  changes of its own; a file with changes says that the disk has another version and lets you choose.

Next: building and running the game from the studio, then the labs, one by one (roadmap, "Explorer and
tooling").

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

In Gradle, `studioWebCheck` runs `npm ci` when needed, the build and the tests; it is part of
`./gradlew build`.

## Files

| File | What it is |
| --- | --- |
| `src/main.tsx` | takes the token from the address and starts the app |
| `src/App.tsx` | the window: tree, tabs, the actions on files, the changes on disk |
| `src/Tree.tsx` | the tree of the project's files |
| `src/Editor.tsx` | CodeMirror with the studio's colours |
| `src/api.ts` | the client of the server's API |
| `src/paths.ts` | paths in the project, and how a file is shown |
| `src/studio.css` | the look; the colours are Krautrecker's, so the tracker fits in when it moves here |
