# ADR-6HBDC88Z: The studio converts sound effects with a Rust port of the kit's converter, held to the Java byte for byte

**Context.** The BRR Lab moves into the studio (ADR-6HB88C5F), and the labs that move are to use the kit's
converters instead of their own copies. The build's converter of sound effects is Java
(`cli/src/main/java/superdevkit/sfx`: the WAV reader, the conversion, the BRR encoder, the checks of
`sfx.json` and the C it writes). The page of the BRR Lab carries a copy in JavaScript, which `SfxTest` holds to
the Java's bytes. The studio's server is Rust and cannot call the Java, and the kit is leaving Java (dampfr,
ADR-6H7WYDFK).

**Decision.** The converter is ported to Rust as the crate `superdevkit-sfx` in the server's workspace
(`server/sfx`), module for module, and the studio converts with it.

- It gives the Java's bytes, its C and header and its messages, word for word and with the same lines. Its
  test converts the WAVs of `SfxTest` and compares them with the BRR files checked in for the Java
  (`cli/src/test/resources/superdevkit/sfx/golden`), and the Gradle task `studioSfxDiff` runs both
  converters on every example's `sfx.json` and on files with mistakes (`server/sfx/tests/errors`) and
  compares what they print and write. Both are part of `./gradlew build`.
- The tables come from the Java's file (`tables.txt`, made by `dev/sfx_tables.py`), not a copy.
- The voice "as the SNES plays it" is ported too, from the lab's `voicePlay`, and a test holds it to the lab's
  under Node; `RachaelSoundTest` holds the lab's to Rachael's DSP.
- The crate has a program, `superdevkit-sfx`, with the arguments of `superdevkit sfx`, for the comparison.
- The Java stays the build's converter until the kit's command is Rust; then the build takes the crate and the
  Java goes. The checks against songs of Krautrecker's (the room their driver leaves) stay the build's until
  then: the studio checks the room next to the kit's own driver and says that songs leave less.

**Alternatives.**

- The server runs `superdevkit sfx` for every change: a JVM start for each slider moved, and the command
  writes C, not the numbers and samples the Lab shows.
- The page keeps the lab's JavaScript and converts in the browser: no port, but a second copy of the
  converter in the studio, which ADR-6HB88C5F wants gone, and nothing gained for the kit's way off Java.

**Consequences.** Two converters until the build is Rust; a change to the conversion is made in both, and the
build fails until they agree. The studio's API has `POST /api/sfx/sample` and `POST /api/sfx/check`
(`server/src/sound.rs`); the page converts nothing itself. `tools/brr_lab.html` stays for the release, which
does not ship the studio yet.
