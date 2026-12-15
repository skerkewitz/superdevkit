# ADR-6HB88C5F: superdevkit studio is a Rust server in server/ and a React app in studio/, on one project folder

**Context.** The kit's tools for a game's content are separate pages: the BRR Lab, the Map Lab and the
Pixel Lab in `tools/`, and Krautrecker for music in a repository of its own. Each opens files through the
browser's upload and download, and the BRR Lab carries its own copy of the converter in JavaScript. They read
as proofs of concept next to each other, and making a game is easier by asking an AI for one than by using
them. The roadmap planned `superdevkit studio` as a server in the JDK. The kit is moving to Rust, though
(dampfr, ADR-6H7WYDFK), so a new program in Java would be one more to port.

**Decision.** superdevkit studio is a local web server with a REST API on one project folder, and a
single-page app in the browser that is the studio's one window.

- The server is Rust, in `server/`: a Cargo workspace of its own (axum on tokio), with the same pinned Rust and
  the same rule as dampfr (no warning of clippy). Its program is `superdevkit-studio` until the kit's command
  is Rust and can take it as `superdevkit studio`.
- The app is React with TypeScript and Vite, in `studio/`. React because Krautrecker is React (19, with
  Vite): it can move into the studio as a package and show its editor in a tab, not in a frame. Code is
  edited in CodeMirror 6, with highlighting and nothing more.
- The studio's world is the project folder it was started in, the one with `superdevkit.toml`. Every path
  of the API is relative and made of plain names; what it names, after symbolic links, lies in that folder.
  Nothing above it is shown or reachable. `.git` is not the studio's.
- Only the page the server opened may talk to it: the server listens on 127.0.0.1, prints an address with a
  random token that every API request carries, and refuses another `Host` (DNS rebinding) and another
  `Origin` (another site's page in the same browser).
- The files on disk are what counts. The studio writes the files the build reads, in one step each, and
  tells the open page by server-sent events what changed on disk. A person in the studio and an agent in the
  files work on the same project and see each other's changes.
- The labs move into the app one by one and use the API instead of upload and download, and the kit's
  converters instead of their own. Until a lab has moved, its page in `tools/` stays as it is.

**Alternatives.**

- The server in the JDK, as the roadmap planned: no dependencies, but Java is leaving the kit.
- Svelte: as good for the app alone, but Krautrecker could then only be shown in a frame.
- Pages without a build step (ES modules and a small library in the repository): no Node to build the kit,
  but Krautrecker is built with Vite anyway, and an app of this size wants types.
- Monaco for the code: the editor of VS Code, far more than highlighting needs, and several megabytes.

**Consequences.** Building and testing the kit needs Node (npm) besides Rust; building a game does not. The
Gradle build checks both parts (`studioServerTest`, `studioServerClippy`, `studioWebCheck`), and CI installs
the Node version the app needs. The studio is not in the release zip yet; how it gets there (the built
pages embedded in the program, or next to it) is decided when it is, together with ADR-6F60Z9QJ's layout.
The dampf explorer could move onto the same server. A hosted studio on the web, for later, would need users,
storage and builds in a sandbox: a different program. The app only ever sees relative paths and the API, so
its pages could stay.
