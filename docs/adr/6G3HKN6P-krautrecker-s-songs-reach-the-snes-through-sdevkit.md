# ADR-6G3HKN6P: Krautrecker's songs reach the SNES through sdevkit_music_init and the driver's loader

**Context.** Music on the SNES plays on Krautrecker's driver (ADR-6FYT4Z4T), and a game lists
its songs as the zips Krautrecker exports. Driver release 1 (Krautrecker 0.4.0) speaks port
interface 1: the forwarding driver's DSP write on port 1 `$00`-`$7F`, and commands from `$80` on:
PLAY, STOP, ADDRESS and LOAD, which takes three bytes an exchange. It lets through only the
registers of the voices the song leaves to the effects (`reservedSfxVoices`, from voice 7 down),
owns the global ones and DIR, and sets DIR from the song at PLAY. A song lies from `$0800` on:
its data, its sample directory (a page, the song's entries first), its samples; the effects'
samples go after them (Krautrecker's decision of 2026-11-30), the echo buffer at the top.

The library (`lib/snes`) cannot name the data the build generates for a game's songs: dampf
refuses a program that names a symbol nobody defines, even in a function nobody calls, and a game
without music defines none. The effects had the same problem, and `sdevkit_sfx_init` takes their
bank (ADR-6F60ZC7C).

**Decision.**

- A game hands its music to the library with `sdevkit_music_init(&music_bank)` in `game_init`,
  before or after `sdevkit_sfx_init`. The build writes `music_bank` into `build/gen/music.c` for
  every game with `[sound] music`: per track the parts of a zip's song (split at 32 KB, a ROM
  bank), nothing for a file, which only the desktop plays. In a game with a zip, the effects'
  bank points at `music_bank` too, so the init that comes first uploads Krautrecker's driver
  through the boot code in place of the forwarding driver.
- The kit speaks port interface 1. The build refuses a zip of another port interface, one whose
  manifest reports an error, and songs whose `driver.bin` differ; it passes the warnings on.
- `sdevkit_music_play` loads a song that is not in the audio RAM with one LOAD from `$0800` to the
  end of the effects' samples (the gaps as zeros), then sends PLAY; the same song again only
  PLAY, the playing one nothing. A file's track sends STOP on the SNES. `sdevkit_music_stop`
  sends STOP.
- The effects go after every song: their samples at the highest free address of the game's
  songs, their directory entries after the highest first free entry, written into the song's
  directory page with each load. The build checks that they fit below the lowest echo buffer and
  that every song leaves the effects' voices to them. Their samples arrive with the song, so they
  sound once a song plays; the effects' init writes only their voices' envelopes, which the
  driver lets through.
- `sound.txt` gets a line per command (ADR-6G3E49C5): `play`, `stop`, and `load A N H` for an
  ADDRESS and its LOAD, with the FNV-1a of the loaded bytes, each with its address.

**Alternatives.**

- No new call: every build writes a music bank, an empty one without music, and compiles it, so
  the library can name it. The API would stay as it was, but every game's build would get a
  generated file, and games with a build of their own would have to compile it too.
- The whole song through the boot code before the jump: one protocol and twice the speed of the
  loader today, but only for the first song; a second song needs the driver's loader anyway.
- A LOAD per part (the song, its directory, its samples, the effects): each LOAD stops the song
  and waits 256 ms for the echo, so three or four of them take a second longer.

**Consequences.** A game with a zip calls `sdevkit_music_init`; one with files only may call it
and nothing changes. The effects of a game with a zip are silent until a song plays, which is
driver release 1's gap. The desktop and the web play nothing for a zip (ADR-6G3E49C5).
Krautrecker's loader moves about 246 bytes a frame with the kit's overlapped exchanges (the CPU
gathers the next three bytes while the driver stores the last), less than the boot code's 350,
so loading Sprite Run's 24 KB takes about 100 frames plus the echo's 256 ms; a faster loader is
Krautrecker's (its `docs/superdevkit-findings.md`). `dev/music_check` and `MusicCheckTest` check
it in dampf's emulator, on the desktop and the web, and against Mesen.
