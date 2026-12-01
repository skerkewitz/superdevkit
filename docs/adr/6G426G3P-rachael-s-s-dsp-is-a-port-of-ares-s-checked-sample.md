# ADR-6G426G3P: Rachael's S-DSP is a port of ares's, checked sample for sample against blargg's

**Context.** Rachael is to play Krautrecker's songs by running its driver (ADR-6G3QXFJ0), and that
driver uses what her DSP did not have: ADSR, GAIN's other modes, looped samples, echo with its FIR
filter, noise, pitch modulation. Her DSP was written for the effects, as simple as they needed,
and checked against the BRR Lab's voice, which was written the same way. Krautrecker's own S-DSP
model says of itself that it is not cycle-exact: register writes take effect at once, the key-on
delay is skipped, noise and pitch modulation follow notes "recalled from memory".

**Decision.** The user decided on 2026-11-30 that Rachael's DSP is to be exact against the
hardware, not against Krautrecker's model:

- `lib/rachael/dsp.c` is a port of ares's S-DSP (ISC licence, as the kit's SPC700s follow ares):
  the chip's 32 steps a sample, each reading and writing what the chip does at that point, one
  step after every cycle of Rachael's SPC700 (`apu.c`).
- The check is blargg's accurate SPC_DSP (snes_spc 0.9.0, LGPL 2.1): `RachaelDspTest` with
  `-PdspTests` fetches it at a pinned commit, builds it with the host's C++ compiler and compares
  200 random scenarios (random audio RAM, every register, writes at random steps) sample for
  sample. Every build checks Rachael's output of 20 of them against hashes written when blargg's
  agreed. blargg's code is never part of the kit.
- The BRR Lab's voice (`tools/brr_lab.html`) runs the same steps for one voice, so the Lab still
  plays what Rachael plays (`RachaelSoundTest`).

**Alternatives.**

- Rachael after Krautrecker's model, checked against it within a tolerance: the desktop would
  sound like Krautrecker's preview rather than the console, with the model's known gaps.

**Consequences.** ADR-6G3QXFJ0's step 3 is built. Rachael plays every DSP feature, so nothing is
counted as unheard any more; the count stays in the desktop's check line, always 0. An effect
starts five samples later on the desktop than before, as on the chip. NOTICE carries ares's
licence. A difference against blargg's shows only with `-PdspTests`, which needs the network once
and a C++ compiler.
