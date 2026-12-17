# ADR-6HEFQG2N: Every release has the studio, started by superdevkit studio

**Context.** The studio (ADR-6HB88C5F) ran only in the kit's repository: its server with `cargo run`, its page
from `studio/dist`, which `npm run build` makes, and the kit's command from the repository's
`build/install`. The person it is for draws pixel art and builds nothing; they get superdevkit as a release
zip (ADR-6F60Z9QJ, ADR-6FHEEVST), which had dampfr and the asset compiler (ADR-6HCWVW94) but not the studio.

**Decision.** The installation, and with it every release zip, has the studio: its server,
`bin/superdevkit-studio` (`.exe` on Windows), built by Cargo as dampfr and the asset compiler are, and its
page in `studio/` of the superdevkit home, built by npm. `superdevkit studio [FOLDER]` starts the server of
the installation it runs from, with the arguments as they are, and runs until Ctrl+C; it opens the browser
unless `--no-open` says otherwise. The server takes, without `--web` and `--superdevkit`, the page and the
kit's command of the home its program lies in (`../studio`, and `superdevkit` beside it), else the
repository's as before. `releaseZip` refuses a zip without the server or the page, and the release check
(`dev/check_release.sh`, `.ps1`) starts the studio on an example and asks it for its page and whether it
found the zip's command.

**Alternatives.**

- The server as a separate download, or built by the user with Cargo and npm: a second step for someone who
  is not a programmer, and a server that may not fit the kit beside it.
- The page inside the server's program (embedded at compile time): one file less, but a Cargo build of the
  server would need npm first, also for the tests and the converters that do not need the page; the page
  as files is what the repository's way serves too.
- Only `superdevkit-studio` on the command line, without a `superdevkit studio`: one more program name for
  the user to learn; the kit's command is the one the book teaches.

**Consequences.** The release workflow sets up Node.js for the page. A machine that builds the kit without
Cargo or npm makes an installation without the studio, and `superdevkit studio` says that the program is
missing and how it is built. The tools `tools/brr_lab.html` and `tools/map_lab.html` stay until the studio
has replaced them for the users of a release. The book describes the command and the home's `studio/`
folder at the next release (ADR-6F60ZB4N).
