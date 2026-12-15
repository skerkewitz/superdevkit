# ADR-6HBAH9FZ: dampfr follows the path rules of Java on the system it runs on, Windows included

**Context.** dampfr writes paths where dampf does: in messages, in the line markers and `__FILE__`, in
the debug file (relative to the ROM's folder) and in the timing report. dampf gets them from Java's
`Path`, whose rules depend on the system: on Windows both `/` and `\` separate names, `toString`
writes `\`, a path is absolute with a drive (`C:\`) or a server (`\\server\share\`), and names are
compared without regard to case. dampfr copied only the Linux rules, so `compiler = "dampfr"` was
refused on Windows (ADR-6HB5FPXW).

**Decision.** dampfr follows Java's rules for the system it runs on. One module,
`dampfr_frontend::paths`, holds them: what `Path.of(...).toString()`, `isAbsolute`, `normalize`,
`resolve`, `relativize`, `getParent`, `getFileName`, `startsWith`, `equals` and `compareTo` give,
for `UnixPath` and for `WindowsPath`. Every function takes the rules it follows, so the unit tests
check both on every system; dampfr uses those of its host. Where dampf joins strings itself (an
include folder, `/` and the header's name as written: `C:\kit\lib\include/sdevkit/snes.h`), dampfr
does the same, and the result is dampf's on both systems. Where dampf's own output depends on the
system in a way that looks like a slip (the debug file writes `/` on Windows too; the timing report
cuts a file name only at `/`, and ends its rows with Java's `%n`, `\r\n` on Windows, but its comments
with `\n`), dampfr does what dampf does.

Windows has the same checks as Linux where they matter for a game: a job of the pull requests'
build runs dampfr's path tests and `DampfrBuildTest` on Windows, every example built with both
compilers through `superdevkit build snes`, every file compared. The Windows zip holds
`bin/dampfr.exe`, and `dev/check_release.ps1` builds its example with both compilers and compares
the files. `compiler = "dampfr"` is no longer refused on Windows.

A file on another drive than the ROM has no way relative to it, and Java's `relativize` throws:
dampf stopped there with that exception, as soon as a header or source was on another drive (a kit
on `C:`, a game on `D:`). Now both compilers write that file's absolute path into the debug file.

**Alternatives.**

- dampfr on Windows writing paths its own way, with `/` everywhere: simpler, but its messages, debug
  file and `__FILE__` would differ from dampf's, and a game's ROM may hold `__FILE__`.
- Paths through Rust's `std::path` on each system: its rules are close to Java's but not the same
  (it keeps `/` inside a joined path on Windows, compares names with case, does not collapse
  doubled separators in its text), and it cannot be tested for Windows on Linux.

**Consequences.** The Windows job adds a runner with Rust and Visual Studio (for mimalloc) to every
pull request.
