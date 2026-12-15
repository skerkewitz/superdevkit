# sfx

The kit's sound converter in Rust (ADR-6HBDC88Z): a game's `sfx.json` and its WAV files to BRR, the S-DSP's
sample format, and to the C the game is built with. It is the Java of `superdevkit sfx`
(`cli/src/main/java/superdevkit/sfx`, [docs/sound.md](../../docs/sound.md)) ported module for module, and
gives the same bytes, the same C and header, and the same messages. The studio's server uses it for the BRR
Lab; when the kit's command is Rust, the build will too.

| File | What it is | The Java |
| --- | --- | --- |
| `src/wav.rs` | WAV files, mixed to one channel of 24 bits | `Wav` |
| `src/conversion.rs` | resampling, treble, trim, gain; the pitch and the frames; the tables from `tables.txt` | `Conversion` |
| `src/brr.rs` | the BRR encoder and decoder | `Brr` |
| `src/bank.rs` | `sfx.json` read and checked, the active samples converted, the C and the header | `Sfx` |
| `src/voice.rs` | one voice of the S-DSP, as the BRR Lab plays a sample | the lab's `voicePlay` |
| `src/main.rs` | `superdevkit-sfx sfx.json NAME out_dir`, as `superdevkit sfx` | `Main.sfx` |

The JSON reader, whose values know their line (`superdevkit.Json`), is the crate `superdevkit-json`
(`../json`), which the level converter uses too.

## How it is held to the Java

- `tests/golden.rs` converts the WAVs of the Java's `SfxTest`, made the same way, and compares the BRR with
  the files checked in for the Java (`cli/src/test/resources/superdevkit/sfx/golden`).
- `studioSfxDiff` (Gradle, [server/studio.gradle.kts](../studio.gradle.kts)) runs `superdevkit sfx` and
  `superdevkit-sfx` on every example's `sfx.json` and on the files with mistakes in `tests/errors`, and
  compares what they print and the files they write.
- `tests/voice.rs` plays the cases of `RachaelSoundTest` with `voice::play` and with the lab's `voicePlay`
  under Node; `RachaelSoundTest` holds the lab's to Rachael's DSP. Without Node it is skipped, except in CI.

A change to the conversion is made in both converters; the build fails until they agree.
