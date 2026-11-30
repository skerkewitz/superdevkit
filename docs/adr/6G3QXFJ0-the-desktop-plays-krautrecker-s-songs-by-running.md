# ADR-6G3QXFJ0: The desktop plays Krautrecker's songs by running its driver on Rachael, not the preview's WAVs

**Context.** Since ADR-6G3HKN6P the SNES plays a game's songs from Krautrecker's zips, on
Krautrecker's driver, with the sound effects passed through it. The desktop and the web play
nothing for a song (ADR-6G3E49C5), and ADR-6FYT4Z4T left open what the desktop plays until
Rachael runs the driver. Each zip carries a preview, the song rendered by Krautrecker's own S-DSP
model as two WAVs (an intro and a loop), about 7.7 MB a minute; the kit's zips keep only the
16 KB the SNES needs. For the effects, ADR-6F60ZC7C already turned down playing the WAV files on
the desktop: it would sound different from the console, and the difference would only show on
the console.

**Decision.** Rachael runs the real thing: an SPC700 in C, the kit's library talking to it
through the four ports as on the SNES, Krautrecker's driver (or the kit's forwarding driver)
running on it, and her DSP completed with what the driver uses. The preview's WAVs are not
played, not even in the meantime; until it is built the desktop stays silent for a song.

**Alternatives.**

- The preview's WAVs, intro then loop, mixed with Rachael's effects: playable within days, but
  every behaviour of the driver (stop, the same song again, another song, the pause with the
  run) imitated with files, the WAVs kept in git and in every web page's download, and a sound
  that does not come from the bytes the console plays.

**Consequences.** ADR-6FYT4Z4T's open question is answered, and its consequence that Rachael
needs an SPC700 and the rest of the DSP holds. The work is on the roadmap ("Krautrecker's songs
on the desktop and the web"). The sound check stays what ADR-6G3E49C5 made it, what the CPU sends,
so Rachael's output need not match the console's sample for sample. Until the work is done, a
game with songs is silent on the desktop but for its effects.
