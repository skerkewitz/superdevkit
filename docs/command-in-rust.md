# The `superdevkit` command in Rust

Java leaves the kit (ADR-6HBNK8N7). The compiler goes once its tests are moved to dampfr, and
[test-migration.md](test-migration.md) is that work's list. This file is the list for the rest: the
`superdevkit` command, which is Java in `cli/`, and every other piece of Java that the command, a release or a
user of the kit still needs once dampf is gone. For every piece it says what happens to it and where its Rust
goes, then the order of the pull requests and the questions to decide first. When both lists are done, nothing
in the kit is Java.

The facts below were measured on develop at `f67d05a4` (2026-12-17): line counts with `wc -l`, test methods by
their `@Test`, `@ParameterizedTest` and `@TestFactory`, sizes from the 0.12.1 release zips and from
`./gradlew releaseZip` on Linux at the same commit.

## What is there today

- **The command.** `cli/src/main/java` has 24 classes and 6,053 lines in five packages: `superdevkit` (the
  command line, the JSON reader, 666 lines), `gfx` (the PNG converter, 441), `map` (the level converter,
  824), `project` (`superdevkit.toml`, the build of every target, `run`, `init`, 2,907) and `sfx` (the sound
  converter and Krautrecker's songs, 1,215). `cli/src/test/java` has 12 classes, 2,242 lines and 76 test
  methods.
- **What the command takes from dampf.** It compiles with dampf in its own JVM (`dampf.Compiler`, unless the
  project says `compiler = "dampfr"`, ADR-6HB5FPXW), lists `lib/snes` with `dampf.ConfigFile`, gives dampfr
  dampf's headers through `dampf.frontend.SystemHeaders`, and takes its version from `dampf.Main.version()`.
- **Java around the command.** In dampf's tree, but not the compiler: the player of `check.txt` and its tools in
  `dampf.emu` (ExampleCheck, SoundLog, ExampleBench, ExampleProfile, RomDiff: 859 lines), the tools of the
  `dampf` program (`dampf mir`, `dampf bench`, `dampf profile`: 481 lines), the 20 test classes of the kit that
  live in dampf's test folder, BookSources behind `stampBook` and `checkBook`, AdrTest, and the dampf explorer
  (`explorer/`, 4 classes, 434 lines). Scripts that start a JVM: `dev/replay.sh` (in every release),
  `dev/bench_examples.sh`, and the two of the test port (`dev/random_soak.sh`, `dev/dampfr_speed.sh`).
- **What is Rust already.** The studio's workspace in `server/` (ADR-6HB88C5F) has four crates the command
  can use as they are: `superdevkit-json` (407 lines, the JSON reader with lines), `superdevkit-sfx` (1,395
  lines, the sound converter, held to the Java byte for byte, ADR-6HBDC88Z), `superdevkit-map` (1,540 lines,
  the level converter with the kit's PNG reader, ADR-6HBMHPER) and `superdevkit-game` (5,743 lines, the asset
  compiler, which the Java build already calls as a program, ADR-6HCWVW94). The Gradle tasks `studioSfxDiff`
  and `studioMapDiff` run the Java and the Rust converter on every example and compare what they print and
  write. dampfr's `emu` crate has the 65816, the SPC700 and the APU; the player of `check.txt` comes to it with
  batch 8 of the test port.
- **The release.** The 0.12.1 zips, the last ones published, are 28.4 MB (Linux) and 26.0 MB (Windows). The
  Java runtime in `jre/` is 23.2 MB and 20.0 MB of that, 82 % and 77 %; the three jars are 1.7 MB more. The
  zip of develop also has dampfr, the asset compiler, the studio's server and its page: 32.7 MB on Linux, of
  which the runtime is 22.2 MB and the jars 1.8 MB, 73 % together. Its Rust programs are 5.4 MB (dampfr),
  6.3 MB (the studio's server) and 1.4 MB (the asset compiler) unpacked, 4.8 MB zipped.

## The decisions

- **exists**: Rust already does the job, held to the Java by a gate or a test. The Java goes when the command
  switches.
- **port**: needs Rust. The row says where it goes.
- **merge**: Java and Rust do the job twice, or Rust does it twice. The row says which one stays.
- **test port**: the work belongs to [test-migration.md](test-migration.md); the row names its batch and only
  says what the command needs of it.
- **drop**: goes without a replacement; the row says why.

## Where the Rust goes

- **The command** is a crate of its own, `superdevkit` in `cli/` (open question 3), with the program
  `superdevkit`. It is a member of the studio's workspace in `server/` (`package.workspace = "../server"`,
  which Cargo accepts for a crate outside the workspace's folder; tried on 2026-12-17), so it shares that
  workspace's `Cargo.lock`, `target/`, pinned Rust and clippy rules. Its Rust sits in `cli/src/*.rs` and
  `cli/tests/` beside the Java's `cli/src/main/java` until the switch deletes the Java.
- **`superdevkit-project`** (`server/project`, new): the kit's TOML reader, `superdevkit.toml` read and
  checked, and the kit a project builds with (its home, its version, its programs). The command and the studio's
  server both use it.
- **`superdevkit-gfx`** (`server/gfx`, new): the PNG reader, moved out of `superdevkit-map`, and the PNG
  converter (`superdevkit png`). The level converter takes the reader from it.
- **`superdevkit-sfx`** gets Krautrecker's songs; **`superdevkit-map`**, **`superdevkit-json`** and
  **`superdevkit-game`** are used as they are.
- **dampfr-emu** gets the player of `check.txt` and SoundLog from the test port (batch 8). The tools on top
  of it go where open question 8 says.
- **`xtask`** (new, at the end): the repository's own tasks, which Gradle runs today: install, the release zip,
  the book's stamps, the decision records' check (open question 9).

## The command, class by class

"Tests" is the number of test methods. The Rust today is in `server/` unless the row says otherwise.

### `superdevkit`, `superdevkit.gfx`, `superdevkit.map`, `superdevkit.sfx`

| Class | Lines | What it does | Tests | Rust today | Decision |
|---|---:|---|---|---|---|
| Main | 418 | the command line: eight subcommands, `--version`, help, usage, the exit codes 0, 1, 2 and 130 | MainTest (6) | the studio's `main.rs` parses its own flags by hand | port: `cli/src/main.rs`, by hand (open question 4); the help and usage texts word for word |
| AtomicWrite | 36 | writes a file beside its target and renames it over | through the converters' tests | twice: `write_atomically` in the programs `superdevkit-sfx` and `superdevkit-map` | merge: one function in the command; the two copies go with those programs |
| Json | 212 | the JSON reader of `sfx.json` and the level files, every value with its line | through SfxTest and MapToCTest | `json` (407 lines) | exists |
| gfx.ConvertException | 8 | a picture the converter cannot take | | | done (step 2): the message as the error of `superdevkit-gfx`'s functions, as in the other converters |
| gfx.Png | 156 | the kit's PNG reader | Png2SnesTest | `gfx/src/png.rs`, with the Java's messages | done (step 2): the Rust moved to `superdevkit-gfx`; `superdevkit_map::png` names it there |
| gfx.Png2Snes | 277 | `superdevkit png`: tiles of 2, 4 and 8 bits, palettes, mode 7 | Png2SnesTest (9) | `gfx` (the program `superdevkit-gfx`), held by `studioPngDiff` | done (step 2): `studioPngDiff` runs both converters on every picture of the examples and of `dev/` and on the cases in `server/gfx/tests/cases`, in every mode |
| map.MapToC | 824 | `superdevkit map`: a level file to a C header | MapToCTest (5) | `map` (1,540 lines), held by `studioMapDiff` | exists |
| sfx.Wav, Brr, Conversion, Sfx | 943 | `superdevkit sfx`: WAV to BRR, the C and the header, the room in the audio RAM | SfxTest (9) | `sfx` (1,395 lines), held by `studioSfxDiff` and the golden BRR files | exists |
| sfx.Krautrecker | 272 | the songs of `[sound] music`: their zips read and checked, the effects placed after them, `music_bank` written | KrautreckerTest (7) | `sfx/src/krautrecker.rs` with the zip reader `sfx/src/zip.rs`, held by `studioMusicDiff` | done (step 2): `studioMusicDiff` reads every zip of the examples and of `dev/` and the cases in `server/sfx/tests/music/cases` with both, alone and beside the check's song, through `tests/music/Music.java` and the crate's example `music`, which stand for the music step |

### `superdevkit.project`

| Class | Lines | What it does | Tests | Rust today | Decision |
|---|---:|---|---|---|---|
| Toml | 265 | the kit's TOML reader: the subset `superdevkit.toml` uses, every mistake with its line | TomlTest (2) | `project/src/toml.rs`, held by `studioProjectDiff` | done (step 2): `superdevkit-project`; the studio reads the file with it, not with the `toml` crate (open question 5) |
| Project | 486 | `superdevkit.toml` read and checked: every key, the pictures, levels, assets, sound, `before`, the defines per target | ProjectTest (part of 29) | `project/src/project.rs`, held by `studioProjectDiff` | done (step 2): the port in `superdevkit-project`; the studio's `paths.rs` reads the file through its TOML reader and still picks its eight keys itself, as it reads a file with mistakes too |
| Kit | 141 | the kit a project builds with: `kit = "..."` or the installation, the version check, where dampfr, superdevkit-game and the studio's server lie | ProjectTest (part) | `project/src/kit.rs`, held by `studioProjectDiff`, without the source stamp's check | done (step 2), but for the check of the stamp, which comes with SourceStamp; the studio still finds its page and the command itself (`main.rs`, `jobs.rs`) and can use it when the command is Rust |
| SourceStamp | 79 | the SHA-256 of the sources an installation was built from, so a command older than the repository stops | SourceStampTest (4) | nothing | port: the command (open question 10); the stamp then covers the Rust sources and the Cargo files |
| Build | 557 | the steps of a build: the commands of `before`, the conversions into `build/gen`, `compile_commands.json`, the argument file, dampf in this JVM or dampfr as a program; `--plan`, `--dry-run`, `--verbose` | ProjectTest (part), DampfrBuildTest (2) | nothing | port: `cli/src/build.rs`. The SNES build runs dampfr only (open question 7); the asset compiler is linked as the crate instead of started as a program |
| Desktop | 412 | `linux` and `win64`: the game's files alone, the symbol check, the link with Rachael and raylib; MSVC through vswhere and vcvars64, also from WSL | ProjectTest (part), ExamplesTest, DesktopIsolationTest | nothing | port |
| Symbols | 352 | the undefined symbols of ELF, COFF and WebAssembly objects, against the kit's public headers (ADR-6F3CK2AR) | DesktopIsolationTest (3) | nothing | port, by hand as in the Java, so no `nm` and no crate is needed |
| Web | 178 | `web`: emcc in the desktop's three steps, the page, `--debug` | WebTest (2), ExamplesTest's web part | nothing | port |
| Raylib | 186 | raylib for a target: found in the kit, else downloaded from GitHub and unpacked (zip, tar.gz) | none of its own; `releaseRaylib` runs it | nothing | port; the download needs HTTPS (open question 6) |
| Run | 50 | `superdevkit run`: the program, the ROM in Mesen, or the page served | none | nothing | port |
| Serve | 123 | `run web`: `build/web` on 127.0.0.1 from port 8080, uncached, the browser opened | none | the studio serves its page with axum | port, on `std::net`: GET of files and nothing more, so the command needs no tokio |
| Init | 78 | `superdevkit init`: a copy of an example with its name, the kit's version and a `CLAUDE.md` | ProjectTest (part) | nothing | port |

### The command's tests

| Class | Lines | Tests | Decision |
|---|---:|---:|---|
| MainTest, MainAccess | 121 | 6 | port: `cli/tests/command_line.rs`, on the program |
| TomlTest | 64 | 2 | done (step 2): `server/project/tests/toml.rs`, test for test; the Java's goes at the switch |
| ProjectTest | 609 | 29 | the reading and checking done (step 2): `server/project/tests/project.rs` has its 10 tests of that half; the plans and `init` go into `cli/tests/`, and the builds in it run dampfr |
| SourceStampTest | 91 | 4 | port, with SourceStamp |
| DampfrBuildTest | 169 | 2 | drop at the switch: it compares the Java command's build with dampf and with dampfr, and the Rust command has only dampfr. The gate below holds the switch, ExamplesTest what comes after. The Windows job of CI, which runs it, runs the gate's SNES part instead |
| WebTest | 33 | 2 | port: finding emcc on Windows |
| Png2SnesTest | 359 | 9 | done (step 2): `server/gfx/tests/png2snes.rs`, test for test; the Java's goes at the switch |
| MapToCTest | 260 | 5 | covered: `server/map/tests` has its level and its mistakes; what is missing is ported with the switch |
| SfxTest | 353 | 9 | covered: `server/sfx/tests/golden.rs` and the cases of `tests/errors`; the half that holds the BRR Lab's JavaScript to the Java under Node holds it to the Rust instead |
| KrautreckerTest | 149 | 7 | done (step 2): `server/sfx/tests/krautrecker.rs`, test for test; the Java's goes at the switch |
| BrrLabTest | 34 | 1 | port: it starts the labs' Playwright tests (`tools/lab_test`), which compare the labs with the installed `superdevkit png` and `sfx`; the runner becomes the build's, open question 9 |

## The Java outside the command

### The tools of dampf's emulator, and the `dampf` program

| Piece | Lines | What it does | Who uses it | Decision |
|---|---:|---|---|---|
| ExampleCheck | 287 | plays a ROM with the input of a `check.txt` or a recording, the checksum of every tick, the budgets | ExamplesTest and the kit's tests built on it, `dev/replay.sh`, the gates | test port, batch 8 (dampfr-emu) |
| SoundLog | 82 | the lines of `sound.txt` from what the CPU sends the driver | ExampleCheck | test port, batch 8 |
| ExampleProfile | 187 | where an example's time goes, by function and by C line | the book ("Compiling a game") tells users to run it with `java -cp` | port, after batch 8: `superdevkit profile` (open question 8) |
| ExampleBench | 172 | the work per tick of an example | `dev/bench_examples.sh`, ExampleBenchTest | test port, batch 8 names it; the program is a tool of dampfr's workspace (open question 8) |
| RomDiff | 131 | the first global two builds of a game disagree on | by hand | port with ExampleBench, or drop: it was made to compare with the naive code generator, which dampfr has not (ADR-6HFM8VQA). Proposal: drop |
| `dampf mir`, `dampf bench`, `dampf profile` (`dampf.tools`) | 481 | the MIR of a program, Blubber Blasen's benchmark ROM in the emulator, cycles per function from a profile | the book's command line page; the game's benchmark scripts | not in test-migration.md: port into the `dampfr` program before dampf is deleted (open question 8). Changes the test port's batch 10, see "What this changes in test-migration.md" |
| `bin/dampf` (`dampf.Main` and its start scripts) | 302 | the compiler's program in a release | users, `dev/bench_examples.sh` | test port: goes with dampf; `bin/dampfr` takes its place |

### The kit's tests in dampf's test folder

The 20 rows that [test-migration.md](test-migration.md) marks "kit" outside `cli/`. They run in Gradle's JUnit.
Since step 1 they build their projects with the installed program, not through the command's Java classes
([testing.md](testing.md), "How the kit's tests build").

| Class | Tests | Needs | Decision |
|---|---:|---|---|
| ExamplesTest | 1 | the command's build of every example, ExampleCheck, the desktop's and the web's checks | port: `cli/tests/examples.rs`, after batch 8; it calls the installed program instead of the classes since step 1 |
| DesktopIsolationTest | 3 | desktop and web builds of small projects | port: `cli/tests/`, on the program |
| DesktopStartOptionsTest | 5 | the desktop program's options, a recording read by ExampleCheck | port, after batch 8 |
| IrqCheckTest, MusicCheckTest, PublishedDataTest | 7 | `dev/irq_check`, `dev/music_check`, `dev/publish_check` built and played on every platform | port, after batch 8. The store order of PublishedDataTest stays the test port's (batch 7) |
| ModesPictureTest | 1 | Mesen's pictures of `examples/modes` against the desktop's | port: an ignored test, as without Mesen today |
| SplashTest | 1 | the splash screen's course | port |
| RachaelTest, RachaelSoundTest, RachaelDspTest, RachaelSpc700Test, RachaelDriverTest | 15 | Rachael's C built by clang, against the SNES's answers, blargg's DSP, dampf's SPC700, a Mesen recording | port: `cli/tests/rachael.rs`; RachaelSpc700Test's oracle becomes dampfr-emu's SPC700. The C and the files (`src/test/c`, `src/test/resources/rachael`, 199 KB) move with batch 10 |
| LibApiTest, LibDocTest, LibNamesTest, SnesHardwareGuideTest | 9 | the library's headers, its README and Doxygen, `lib/SNES_HARDWARE.md` | port: `cli/tests/library.rs`; LibNamesTest reads `dampf.h` from where batch 10 puts it |
| BookSources, BookSourcesTest | 5 | the program behind `stampBook` and `checkBook`, which a release needs | port: `xtask` (open question 9), in batch 10 |
| AdrTest | 8 | the decision records, their table and every citation | port: `xtask`'s tests, in batch 10; it then reads `.rs` files too |

### The rest

| Piece | Size | Decision |
|---|---|---|
| The dampf explorer (`explorer/`, `:explorer:run`) | 434 lines, 4 classes | drop: it compiles with `dampf.Compiler` in its JVM, and the studio's Explorer view shows a project's function with the code of its last build (ADR-6HGBK23G). It goes with dampf at the latest; the roadmap's rows of the explorer move to the studio's view |
| `dev/replay.sh` | 26 lines | port: a line that runs `superdevkit replay` (open question 8), for one release; then it goes |
| `dev/bench_examples.sh` | | port: runs dampfr and the Rust ExampleBench |
| The Gradle scripts | `build.gradle.kts` 47 lines, `cli/build.gradle.kts` 196, `compiler/dampf/build.gradle.kts` 224, `compiler/dampfr/gates.gradle.kts` 1,299, `server/studio.gradle.kts` 238, `explorer/build.gradle.kts` 37 | open question 9 |
| The workflows | `build.yml`, `release.yml`, `pages.yml` set up Java 25 and Gradle | the step after Gradle (step 13) |
| `NOTICE` | | names the Java runtime and ANTLR's jar, and since 0.12.2 the crates in the zip's Rust programs (mimalloc, miniz_oxide, axum, tokio and what they pull in) and the packages in the studio's page. It loses the runtime with step 12, and a crate the command adds joins the list |

## What stays the same

The Rust command replaces the Java one as it is. A user of a release sees the same command until the
switch, and after it the same command without a JVM. That covers:

- **The command line.** `init NAME [--from EXAMPLE]`, `build TARGET [FOLDER]`, `run [TARGET] [FOLDER]`, `gen
  [FOLDER]`, `png MODE picture.png NAME out_dir [FIRST]`, `map file NAME out_dir`, `sfx file NAME out_dir`,
  `studio [FOLDER] [flags of the server]`, `--version`, `version`, `--help`, `-h`, and `<command> --help`;
  the flags `--verbose`, `--plan`, `--dry-run`, `--debug` and `--from`; the targets `snes`, `linux`, `win64` and
  `web`; `run FOLDER` without a target. The help and usage texts word for word, since the book's
  [superdevkit](book/reference/superdevkit.md) page quotes them. The exit codes: 0, 1 for an error in the
  project, the build or a conversion, 2 for a usage error, and a program's own status for `run` and `studio`.
- **`superdevkit.toml`.** Every key and table of `Project`'s list, with its checks and messages, the line of a
  mistake included (`superdevkit.toml:6: the key 'name' is there twice`); `superdevkit = "0.12"` against the
  command's version; `kit = "..."`; `compiler` (open question 7).
- **The files a build writes.** `build/gen` (the pictures, levels, assets, music and sound effects as C),
  `build/compile_commands.json`, `build/snes/NAME.args` and what dampfr writes beside the ROM, the desktop's
  program and the web's `index.html`, `.js`, `.wasm` and `.data`. Byte for byte where they come from the command
  or a converter, the same command lines where they come from a C compiler.
- **What the command prints.** The steps with `--plan` and `--verbose`, the reports of the converters, `built
  build/snes/NAME.sfc`, and the error messages the book quotes or the tests check: a missing C compiler,
  Visual Studio or emcc; a symbol outside the console API; a version or kit that does not fit; an installation
  older than the repository's sources; a failed command of `before`. Where the Java prints a JVM exception's
  text (an `IOException` of a file that cannot be read), the Rust prints the system's words, and no case of the
  gate compares those, as in `studioMapDiff`.
- **The environment.** `CC`, `EMCC`, `MESEN`, `BROWSER`; WSL building `win64` with Windows' MSVC; paths by
  Java's rules on Windows, which dampfr follows already (ADR-6HBAH9FZ).
- **`run`, `serve`, `studio`.** `run` waits for the program and gives its status; `run snes` starts Mesen;
  `run web` serves `build/web` on 127.0.0.1 from port 8080 on, without caching, with `application/wasm`, and
  opens the browser until Ctrl+C; `studio` starts the installation's `superdevkit-studio` with the arguments
  as they are (ADR-6HEFQG2N).

### How it is shown

While both commands exist, a Gradle task `commandDiff` holds the Rust to the Java, as the `dampfr...Diff` tasks
hold dampfr to dampf and `studioSfxDiff` holds the sound converter. For every example with a `superdevkit.toml`
(13 today, `examples/studio/catchme` included) and every case in `cli/tests/cases/` (projects with mistakes:
the book's messages, a bad key, a missing source, a failing `before`), it copies the project twice, runs the
same command line in each copy with the Java command and with the Rust one, and compares:

- what they print on both streams and their exit status, with the copy's folder written as one placeholder;
- every file under `build/`, byte for byte.

The command lines: `--help`, each `<command> --help`, the usage errors, `gen`, `gen --plan`, `build snes`, and
`--plan` and `--dry-run` of `build` and `run` for every target. A desktop or web program is not compared byte
for byte (it holds the folder it was built in); its command lines are, through `--plan`, and the kit's tests
play the program the Rust command built (ExamplesTest, DesktopIsolationTest). `init NAME --from EXAMPLE` is
compared for every example. The gate grows with the pull requests below, each adding the command lines its part
answers; a part not yet in Rust is left out by name, as the known-passing lists do for dampfr.

The SNES build is compared with the Java command as the project has it: with dampf for most examples. The Rust
command builds with dampfr, and `dampfrExamplesDiff` already shows the two give the same ROM and files, so the
gate needs no second Java build.

## The distribution

**Today.** `./gradlew installDist` writes `build/install/superdevkit`: in `bin/` the start scripts of dampf and
of the command (`dampf`, `dampf.bat`, `superdevkit`, `superdevkit.bat`) and the Rust programs `dampfr`,
`superdevkit-game` and `superdevkit-studio`; in `java/` the jars of dampf, ANTLR's runtime and the command;
`include/` (dampf's headers), `lib/`, `tools/`, `examples/`, `docs/` (the book as Markdown), `studio/` (the
studio's page), `dev/replay.sh`, `sources.stamp`, `LICENSE` and `NOTICE`. `./gradlew releaseZip` adds `jre/`
(the runtime cut by jlink to the modules the jars use), `raylib/` for the system and the web, and `VERSION`.
`release.yml` builds each zip on its own system, Linux and Windows, because a runtime is cut on the system it is
for, and checks it with `dev/check_release.sh` or `.ps1`.

**Afterwards.** `bin/` holds `superdevkit`, `dampfr` and `superdevkit-studio` (`.exe` on Windows), and
nothing else: no start scripts, no `superdevkit-game` (the command links it). No `java/`, no `jre/`, no
`dev/replay.sh`. The rest is as today. The zip on Linux would be about 9 MB instead of 32.7 MB: develop's
without `jre/`, `java/` and the asset compiler, with the command's program at about 1 MB zipped (a guess from
the asset compiler's 0.6 MB, which links the level converter already). On Windows about 10 MB, from the 0.12.1
zip without its runtime and jars and with the Rust programs as on Linux; develop's Windows zip was not built
for this. Each zip is still built on its own system: the Rust programs and raylib are per system, and
the Windows build of mimalloc needs Visual Studio. `release.yml` loses the setup of Java and the check that
`NOTICE` names its build.

**Gradle.** It stays the build's runner while any Java is left: it runs the Java tests and the gates, and it
already runs Cargo and npm for dampfr and the studio. When the last Java is gone, it would only start Cargo and
npm and still need a JDK for itself. Open question 9 proposes `xtask` for that moment.

**The version.** `build.gradle.kts` has the kit's version, `compiler/dampfr/Cargo.toml` has it again, and
`dampfrVersion` checks the two; the studio's crates are 0.1.0. The command's crate takes the kit's version at
the switch, and the check covers it too (renamed `kitVersion`). With Gradle gone, the version is in the two
workspaces' `Cargo.toml` files and `xtask` checks them, or in one if the workspaces become one (open question
3). The release steps in `CLAUDE.md` change with it.

## The order of the pull requests

Each one leaves the build green and makes sense alone. A gate or a Java class goes in the pull request that
replaces it. "Batch N" is a batch of the test port.

1. **The kit's tests call the command as a program.** Done. ExamplesTest, DesktopIsolationTest,
   StudioExamplesTest and the tests built on ExamplesTest run `build/install/superdevkit/bin/superdevkit`
   (`dampf.KitCommand`), so the program under them can change without them; the compiler's tests on the
   examples take dampf's options from the `build/snes/NAME.args` it writes. dampf's tests no longer have
   `cli/`'s classes. Two gates still compute an example's options with them, `dampfrExamplesDiff` and
   `dampfrPreprocessDiff`: they compare dampf with dampfr and go with the test port, or read the argument
   file by step 7.
2. **The crates the command needs.** Done, in three pull requests. `superdevkit-project` (`server/project`):
   Toml, Project and Kit with TomlTest's and the reading half of ProjectTest, and the studio's `paths.rs`
   reading the project file through it (the `toml` crate went). `superdevkit-gfx` (`server/gfx`): the PNG reader
   moved, Png2Snes ported with Png2SnesTest, the program `superdevkit-gfx`. Krautrecker in `superdevkit-sfx`:
   `krautrecker.rs` and `zip.rs` with KrautreckerTest. Each has a gate, `studioProjectDiff`, `studioPngDiff` and
   `studioMusicDiff`; they go at the switch as `studioSfxDiff` and `studioMapDiff` do, with the Java source files
   and the crates' examples that stand in for a command the Java does not have.
3. **The command's first part.** `cli/` becomes a crate: `--version`, help, usage, `png`, `map`, `sfx`,
   `gen` with its steps (`before`, the conversions, the asset compiler linked, the music), `--plan`,
   `--dry-run`, `--verbose`. `commandDiff` starts, with `gen` on every example and the command lines that
   need no build.
4. **`build snes`.** The argument file, `compile_commands.json`, dampfr as a program; the gate adds `build
   snes` on every example.
5. **The desktop and the web.** Desktop, Symbols, Web, Raylib, WebTest. The gate adds `--plan` for `linux`,
   `win64` and `web`; the kit's tests run once on the Rust command (a Gradle switch, `-Pcommand=rust`), in CI.
6. **`run`, `serve`, `studio`, `init`.** The gate adds `init` and the `--plan` of `run`.
7. **The switch.** `installDist` puts the Rust `superdevkit` into `bin/`; the Java of `cli/` goes, with
   `commandDiff`, `studioSfxDiff`, `studioMapDiff`, `studioPngDiff`, `studioMusicDiff` (with `Music.java` and the
   example `music`), `studioProjectDiff` (with `Read.java` and the example `read`), DampfrBuildTest, the programs `superdevkit-sfx`, `superdevkit-map`, `superdevkit-gfx` and
   `superdevkit-game`, and the version from `dampf.Main`. The command's remaining tests
   come as Rust. From here a release's command needs no Java; `bin/dampf` and `dev/replay.sh` still do.
8. **The tools on the player** (after batch 8): `superdevkit replay` and `superdevkit profile`, the
   benchmark's program, `dev/replay.sh` and `dev/bench_examples.sh` on them, the book's `java -cp` line
   replaced at the release.
9. **The kit's tests in Rust** (after batch 8): ExamplesTest and the tests on ExampleCheck, then the Rachael
   and library tests, into `cli/tests/`.
10. **`dampf mir`, `bench` and `profile` in dampfr** (any time before batch 10).
11. **Batch 10 of the test port** deletes dampf, the explorer and their start scripts, with BookSources and
    AdrTest in `xtask`.
12. **The zip without Java.** `releaseJre` goes, and `java/`; `check_release` checks a zip with no Java on the
    machine at all.
13. **Gradle goes** (open question 9): `xtask` runs the tests, the gates that are left, the coverage, the
    book's stamps, install and the release zip; the workflows set up Rust and Node only; `CLAUDE.md`, the
    README, `dev/README.md` and the skills' notes say `cargo xtask` where they say `./gradlew`.

**With the test port.** Steps 1 to 7 need nothing of it and can start now; they touch `cli/`, `server/` and
the kit's tests, not dampfr. Steps 8 and 9 wait for batch 8. Step 10 must come before batch 10, and so must
step 7: batch 10 deletes the jar the Java command builds with. If batch 10 is ready first, one small pull
request decouples the Java command from dampf instead (its version from its own resource, dampf's headers as
files, the SNES build with dampfr only), and step 7 follows when it is ready. Steps 12 and 13 come after both
lists are done.

## Open questions for the review

1. **One program or several.** Today a release has `superdevkit`, `dampf`, `dampfr`, `superdevkit-game` and
   `superdevkit-studio`, and the repository builds `superdevkit-sfx` and `superdevkit-map` for the gates.
   Proposal: three programs. `superdevkit` links the converters, the asset compiler and the player's tools;
   `dampfr` stays a program of its own, as ADR-6HB5FPXW decided, so a user can call the compiler with the
   argument file as today and the compiler's gates and versions stay apart; `superdevkit-studio` stays its own
   (question 2). `superdevkit-game` leaves `bin/`, and the two converters' programs go with their gates.
2. **The studio's server and the command as one program.** Proposal: no. The server needs tokio and axum and
   a few MB of them; a program of the kit without them starts in 1 to 2 ms, and every build the studio runs starts
   the command. `superdevkit studio` keeps starting the server, as ADR-6HEFQG2N decided. Shared code goes
   into the crates, not into one program.
3. **Where the command lives, and the workspaces.** Proposal: the crate in `cli/`, a member of the studio's
   workspace (`package.workspace = "../server"`), beside the Java until the switch. The layout in the README
   stays true: `cli/` is the command. Alternatives: `server/command` (no folder with both languages, but the
   command inside the studio's folder); a third workspace (the shared crates built twice, a third
   `Cargo.lock`); one workspace for everything at the repository's top (one `target/`, one version, one pinned
   Rust; but every gate, script and lookup that names `compiler/dampfr/target` or `server/target` changes,
   while the test port is changing the gates). The last is right once Gradle goes, and can come with step 13.
4. **The argument parser.** Proposal: by hand, as `Main.java`, dampfr's `main.rs` and the studio's `main.rs`
   do. The command line is small (eight subcommands, five flags), and the help, the usage and the error lines are
   the book's word for word; clap writes its own.
5. **The TOML reader.** Proposal: port the kit's own. The `toml` crate accepts what the kit refuses (dotted
   keys, nested tables, dates) and words its errors differently, and the book quotes the kit's messages with the
   line. Done in step 2: `superdevkit-project`'s `toml.rs`.
6. **raylib's download.** The Java fetches and unpacks raylib with the JDK alone. Rust's standard library has
   no HTTPS. Proposal: `ureq` with rustls for the download, and zip and tar.gz unpacked by hand on
   `miniz_oxide`, as the Java does; Krautrecker's zips have that reader already (`server/sfx/src/zip.rs`, which reads
   entries one after another as `ZipInputStream` does; raylib's zip may want its central directory). Alternative: run `curl` and `tar`,
   which Windows 10 and later have, at the price of the messages and of a dependency on the system.
7. **`compiler = "dampf"`.** The Rust command builds with dampfr only. Proposal: it accepts `"dampf"` and
   builds with dampfr, since the ROM and the files are the same (`dampfrExamplesDiff`); `init` stops writing
   the key; an unknown value stays an error. The key is never refused, so no project breaks. This needs a
   record when it is acted on, amending ADR-6HB5FPXW.
8. **The emulator's tools.** Proposal: two subcommands for users, `superdevkit replay ROM RECORDING [hashes
   [sound]]` (what `dev/replay.sh` does) and `superdevkit profile ROM LABELS CHECK FROM TO [TOP]` (what the book
   runs ExampleProfile for); the benchmark's ExampleBench as a program of dampfr's workspace beside
   `dampfr-dump`, for `dev/bench_examples.sh`; RomDiff dropped. `dampf mir`, `dampf bench` and `dampf profile`
   become `dampfr mir`, `dampfr bench` and `dampfr profile`, with the same arguments and output, since the
   game's benchmark scripts read it; a game finding says so when they are built.
9. **Gradle.** Proposal: Gradle stays until the last Java is gone, then an `xtask` crate replaces it (`cargo
   xtask build`, `install`, `release-zip`, `check-book`, `stamp-book`): Rust and Node are then all a developer
   and CI need. Alternatives: keep Gradle as the runner (a JDK on every machine that builds the kit, for the
   runner alone), a Makefile or justfile (not on Windows without installing it, where the zip is built), or
   shell and PowerShell scripts side by side (each task written twice).
10. **The source stamp.** Proposal: keep it. It stops an installation that is older than the repository it
    builds with, which matters as long as the examples build with the repository's library; it then covers the
    Rust sources and the Cargo files of the programs in `bin/`.

## What this changes in test-migration.md

That file is not changed here. When this plan is approved, a pull request brings it in step:

- the 32 "kit" rows point to the rows here;
- batch 8's last sentence ("The command's tests switch to dampfr and dampfr's ExampleCheck") becomes: the
  kit's tests on ExampleCheck move to `cli/tests/` (step 9 here);
- batch 10 gets `dampf mir`, `bench` and `profile` as a condition (step 10 here), and BookSources and AdrTest
  go to `xtask`;
- open question 7 there is answered by this order: the command builds with dampfr only from the switch (step 7);
- two counts there have grown since: ProjectTest has 29 tests (25 there), MapToCTest 5 (4 there).

## What follows for users

- **No Java.** From the switch on, the command needs none; from step 12 the zip holds none. A game built from
  the repository needs Rust instead of a JDK; a release needs nothing.
- **A smaller download.** About 9 MB instead of 32.7 MB on Linux, and about 10 MB on Windows (step 12).
- **A faster start.** `superdevkit --version` takes 81 ms in the JVM today and `dampfr --version` 2 ms, on
  this machine (the mean of ten runs). `superdevkit sfx` on Steinschlag's sound effects takes 310 ms in Java and
  15 ms in `superdevkit-sfx`, with the same files; `superdevkit gen` of Steinschlag takes 1.15 s in Java. A
  build starts the command once, and the studio starts it on every build it runs.
- **The same command.** Every subcommand, flag, key and file stays; new are `superdevkit replay` and
  `superdevkit profile` (open question 8).
- **The book.** Stale at the release that ships the switch or the zip without Java: guide/getting-started
  (the zip's `jre/` and `java/`, the JDK from the repository, `installDist`), guide/introduction ("brings its
  own Java"), guide/the-desktop (`dev/replay.sh` and its Java), guide/compiling-a-game (ExampleProfile with
  `java -cp`), guide/graphics-and-sound and guide/writing-c ("nothing but Java"), reference/superdevkit ("in
  the same Java", the SNES build with dampf), reference/limits, reference/command-line (`dampf` becomes
  `dampfr`, with the test port), inside/testing (Gradle's tasks), and the zip's own `README.md` and
  `QUICKSTART.md` (`cli/src/dist`).
- **The roadmap.** The row "The `superdevkit` command in Rust" under "Kit and library" links this file. The rows
  of the dampf explorer under "Explorer and tooling" move to the studio's Explorer view when the explorer goes.
