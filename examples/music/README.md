# music

A title screen with a song: Sprite Run, written in
[Krautrecker](https://github.com/skerkewitz/krautrecker) (the tracker for SNES music), plays on
the SNES on Krautrecker's driver, and two sound effects play through the same driver. A and B
play the effects, Start stops the song and plays it again.

```bash
superdevkit build snes examples/music     # the SNES: examples/music/build/snes/music.sfc
superdevkit run examples/music            # the desktop: the effects, not the song (for now)
```

The desktop and the web play nothing for a song of Krautrecker's yet, so there the title is
silent but for the effects. `dev/compare_example.sh music` plays it in Mesen and on the desktop
with the input of `check.txt`: the same pictures, checksums and `sound.txt`, which records what
the CPU sends to the sound CPU (the song's load, play and stop, and the effects' DSP writes).

| File | What |
| --- | --- |
| `src/music.c` | the title screen: the text, the buttons, the music and the effects |
| `assets/music/sprite_run.zip` | Sprite Run as Krautrecker exports it ("Export for SNES", with 2 voices kept for effects: `reservedSfxVoices` 2), without the preview's WAVs and the `.spc`, which the build does not read |
| `assets/sfx/sfx.json`, `gem.wav`, `land.wav` | the two effects (Steinschlag's) |
| `assets/font_gfx.png` | the font (hello's) |
| `superdevkit.toml` | the project: its sources, its picture, its effects and its music (ADR-6F3CJZBY) |

What it shows ([docs/sound.md](../../docs/sound.md#music)):

- A zip in `[sound] music` is a song of Krautrecker's. The build reads it and writes `music_bank`
  into `build/gen/music.c`, and checks that the effects fit into the audio RAM the song leaves
  free and that the song leaves them their voices: `sfx.json` asks for 2, voices 6 and 7.
- `game_init` hands the music to the library with `sdevkit_music_init(&music_bank)`, which
  uploads Krautrecker's driver to the SPC700 instead of the kit's own, and the effects with
  `sdevkit_sfx_init`. `sdevkit_music_play` then loads the song and the effects' samples into the
  audio RAM and starts it. The load takes about two seconds, so the title is switched on first
  (`sdevkit_commit`, then `INIDISP`) and shows meanwhile.
- Start stops the song; the next Start plays it again without a load, since it is still in the
  audio RAM.
- The effects take the two voices the song leaves free, and the driver passes their writes on.
  In a game with a song they sound once a song has started (the driver sets the sample directory
  then).
