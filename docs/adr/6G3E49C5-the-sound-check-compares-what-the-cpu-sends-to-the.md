# ADR-6G3E49C5: The sound check compares what the CPU sends to the sound CPU

**Context.** The checks compare the sound of a run as they compare its pictures (ADR-6F60ZC7C):
dampf's emulator, the desktop and Mesen each write `sound.txt`, every DSP write per tick and a
hash of the uploads, and the three must be equal. With the forwarding driver that works, because
every DSP write is one the CPU asked for: the SPC700 writes what the CPU sends, nothing else.

Krautrecker's driver (ADR-6FYT4Z4T) writes the DSP on its own, from the song, on its own timer.
Rachael does not run it, so the desktop's list of DSP writes would never match the SNES's.
Running the driver on the desktop would need an SPC700 in Rachael and the parts of the DSP she
lacks (ADSR, echo, noise, pitch modulation, looped samples), and even then a write's tick would
depend on how the SPC700's time lines up with the CPU's, which dampf's emulator, Mesen and the
desktop each model differently.

**Decision.**

- `sound.txt` records what the 65816 sends to the sound CPU, on all three: after `game_init`,
  `aram H`, the FNV-1a of the bytes the CPU sent through the boot code, each with its address;
  and for every message to the running driver whose port 1 is below `$80`, `init` or the tick
  after which it came, port 1 and port 2 in hex: a DSP write the driver passes on. The forwarding
  driver and Krautrecker's driver both read such a message this way. The commands of
  Krautrecker's driver (port 1 `$80` and up) get lines of their own when the kit sends them.
- Each side takes the messages where the CPU hands them over: dampf's emulator and Mesen's script
  from the CPU's writes to `$2140`-`$2143` (the boot code's protocol decoded there), the desktop
  where the shared effects code (`lib/sound/sfx_voices.h`) gives Rachael a write.
- Rachael does not run Krautrecker's driver: on the desktop and the web a song from Krautrecker
  plays nothing for now. The user decided this for the first version; the WAVs in Krautrecker's
  zip could play there later.

**Alternatives.**

- The DSP writes for the effects as before, and games with music checked only on the CPU's side:
  two kinds of check side by side, and the effects of a game with music pass through the driver
  anyway, mixed with its own writes.

**Consequences.** ADR-6F60ZC7C is amended: the check no longer compares the DSP writes the
SPC700 makes. That the real SPC700 runs the boot code and a driver as dampf's emulator does is
no longer checked by `sound.txt`; the emulator's SPC700 is checked against the SingleStepTests
suite, and Krautrecker checks its driver against Mesen. A message's tick is the CPU's now, not
the moment the SPC700 got to it. ADR-6FYT4Z4T is amended: Rachael needs no SPC700 for the check,
and the desktop is silent for Krautrecker's songs. What the DSP makes of the writes is compared
with Mesen no more than before.
