# ADR-6FYT4Z4T: SNES music plays on a driver of our own that lives in Krautrecker

**Context.** The SNES plays no music: `sdevkit_music_play` is a stub there, which dampf removes,
and only the desktop and the web play tracks, from files raylib reads (ADR-6F3CK03Z). Music needs
a program on the SPC700 that plays a sequence on its own timer, beside the sound effects, while
the CPU runs the game. The kit's only SPC700 code is the forwarding driver of ADR-6F60ZC7C: 21
bytes that write one DSP register per exchange with the CPU.

[Krautrecker](https://github.com/skerkewitz/krautrecker) is the user's browser tracker for SNES
music. Its compiler turns a song into eight voice lanes of tick-stamped events at the level of
the DSP's registers (key on with sample, pitch, volume and envelope; pitch, volume and envelope
changes; noise, pitch modulation, echo, tempo), which its own S-DSP model plays. It encodes the
BRR itself and reserves voices for sound effects from the top. Its driver was left for its
second milestone.

A survey of the open-source drivers on 2026-11-28 (the list of the SNESdev wiki: Terrific Audio
Driver, SNESMOD, SNESGSS, qSPC, XMSNES, SNES-ProTrackerPlayer, Super Kannagi Sound) found one that
is maintained and covers what Krautrecker uses: the Terrific Audio Driver (TAD, zlib license).

**Decision.**

- The SNES plays music on a driver of our own, SPC700 code written for Krautrecker's songs, not
  on an existing driver.
- The driver lives in the Krautrecker repository, next to the compiler whose output it plays.
  Krautrecker exports a song as a zip: the BRR samples and their directory, the song in the
  driver's format, and a manifest (the versions, the timing, the loop point, the voices the song
  uses and those it leaves to the effects, the echo, its audio RAM). superdevkit's build reads
  the zip and compiles no song itself.
- superdevkit uses a pinned release of the driver, as `apm.yml` pins the workflow package
  (ADR-6FD54GME); a newer release is taken on purpose, in a pull request of its own.
- The driver has two interfaces, versioned apart: the song format, which is Krautrecker's and
  may change with each of its features, and the commands over the four ports (upload, play and
  stop a song, a DSP write passed through). The sound effects use the passed-through writes on
  the voices the song leaves free, so the choice of the voice stays C in
  `lib/sound/sfx_voices.h`, the same on the SNES and on Rachael. In a game that plays music, the
  driver takes the place of the forwarding driver.

**Alternatives.**

- TAD. Its bytecode has instructions for most of Krautrecker's events (a raw pitch, ADSR and raw
  GAIN, noise, pitch modulation, echo with its FIR filter, the tick clock), but it runs its own
  vibrato, portamento and tremolo, so the game would sound different from what Krautrecker plays,
  unless the export wrote every tick's pitch as data. It takes a volume and a pan, not the two
  registers; it plays effects on 2 voices with three priority levels and one request a frame,
  against the 8 voices and priorities 0 to 255 of `sfx.json`; its data format changed between
  versions (0.4.0 broke compatibility); its 65816 side exists for ca65, 64tass, asar and
  PVSnesLib, not for dampf.
- SNESMOD, SNESGSS and the MOD, XM and IT players: their songs come from tracker formats, or a
  tracker of their own, that cannot express the envelopes, echo, noise and pitch modulation as
  Krautrecker uses them, and most are old or unmaintained.
- The driver in superdevkit, which already has what tests SPC700 code (the APU of dampf's
  emulator, the comparison with Mesen, `sound.txt`). But most changes to the driver come from
  music features, and each would change the song format in Krautrecker and its player here, in
  two pull requests that have to meet. Krautrecker needs the driver without a game, for `.spc`
  files and its tests on hardware, and only a test next to its compiler can check, on every
  change, that the driver plays a song as its S-DSP model does.
- A repository of its own for the driver: the same split, in a third place.

**Consequences.** ADR-6F60ZC7C is amended: the forwarding driver goes in a game with music, and
the effects' DSP writes pass through the music driver. For superdevkit this means:

- `[sound] music` takes Krautrecker's zips besides the files raylib plays.
- dampf's emulator needs a complete SPC700; today it stops on any opcode the forwarding driver
  does not use.
- Rachael plays the real driver, so she needs an SPC700 too, and the parts of the DSP she lacks:
  ADSR, echo, noise, pitch modulation, looped samples.
- The build checks the audio RAM as a whole: the driver, the song's samples, the effects'
  samples and the echo buffer.
- A song's samples take long to upload at about 350 bytes a frame, which makes the faster loader
  more pressing.

Krautrecker needs an SPC700 assembler and an SPC700 emulator for its tests, so the SPC700 is
emulated in both projects. Two questions are decided with the driver: whether it plays the
events of every tick as they are or computes vibrato and slides itself (the size of the demo
songs' events decides), and what the desktop plays until Rachael runs the driver.
