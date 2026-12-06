# metasprite

Sixteen 32x32 characters, each made of eight 16x16 sub-sprites, bouncing around the screen. A
benchmark for block copies into the shadow OAM: every tick writes `enemies[i].visual` (32 bytes,
eight OAM entries) for each metasprite, then packs the sixteen visuals into `shadow_oam` with a
struct assignment — the kind of copy that would benefit most from the 65816's MVN block-move.

```bash
superdevkit build snes examples/metasprite     # the SNES: examples/metasprite/build/snes/metasprite.sfc
superdevkit run examples/metasprite            # the desktop
```

What it shows:

- A `oam_block_t` struct of 32 bytes (`uint8_t bytes[32]`), stored inline in each enemy and in a
  `shadow_oam[16]` buffer. Assigning one to another is one `Instr.Copy` in dampf's MIR; the
  current backend emits a `[dp],y` byte-pair loop.
- `game_tick` re-stages every enemy's eight OAM entries from its position, then packs the sixteen
  staged blocks into `shadow_oam`. That pack is the pattern this example exercises.
- `game_vblank` DMAs `shadow_oam` into OAM — DMA cost is the same regardless of how dampf lays
  out the pack step, so the cycle numbers reported by the benchmark measure the pack loop and the
  staging loop only.
