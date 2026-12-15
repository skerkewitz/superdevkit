/**
 * A game's sound effects as the BRR Lab edits them: `sfx.json` (docs/sound.md) read into a bank and
 * written back in the kit's layout, and the small rules of the lab (tools/brr_lab.html) that need no
 * converter. The conversion itself is the server's (server/src/sound.rs), so the Lab plays what the build
 * makes.
 */

export interface SfxSample {
  /** the WAV file, relative to the folder of sfx.json */
  file: string;
  active: boolean;
  /** the rate the DSP plays at, 2000 to 32000 */
  rate: number;
  /** dB in steps of 0.5: treble 0 to 18, gain -18 to 12 */
  treble: number;
  gain: number;
  trim: boolean;
  /** 0 to 127 */
  volume: number;
}

export interface SfxEffect {
  id: string;
  priority: number;
  samples: SfxSample[];
}

export interface SfxBank {
  voices: number;
  sounds: SfxEffect[];
}

/** The rates the lab offers at a click. */
export const PRESETS = [8000, 11000, 16000, 22000, 32000];

/** A new sample's settings. */
export const DEFAULTS = { rate: 16000, treble: 6, gain: 0, trim: true, volume: 100 } as const;

/** The DSP's output rate. */
export const DSP_RATE = 32000;

/** An NTSC frame, in seconds. */
export const FRAME = 1 / 60.0988;

/**
 * Reads the text of sfx.json; what is missing gets the build's default. Throws on text that is not JSON
 * (the build's own check, through the server, names the line).
 */
export function readBank(text: string): SfxBank {
  const j = JSON.parse(text) as Record<string, unknown>;
  if (typeof j !== 'object' || j === null || Array.isArray(j)) throw new Error('sfx.json is one object: { "voices": ..., "sounds": [...] }');
  const num = (v: unknown, d: number) => (typeof v === 'number' ? v : d);
  const list = (v: unknown) => (Array.isArray(v) ? v : []) as Record<string, unknown>[];
  return {
    voices: num(j.voices, 1),
    sounds: list(j.sounds).map((s) => ({
      id: String(s?.id ?? ''),
      priority: num(s?.priority, 0),
      samples: list(s?.samples).map((x) => ({
        file: String(x?.file ?? ''),
        active: x?.active === true,
        rate: num(x?.rate, DEFAULTS.rate),
        treble: num(x?.treble, 0),
        gain: num(x?.gain, 0),
        trim: x?.trim === undefined ? true : x.trim === true,
        volume: num(x?.volume, DEFAULTS.volume),
      })),
    })),
  };
}

/** sfx.json as the kit writes it: one line per effect's head, two per sample. */
export function writeBank(bank: SfxBank): string {
  const q = JSON.stringify;
  const sample = (x: SfxSample) => `        { "file": ${q(x.file)}, "active": ${x.active},\n`
    + `          "rate": ${x.rate}, "treble": ${x.treble}, "gain": ${x.gain}, "trim": ${x.trim}, "volume": ${x.volume} }`;
  const sound = (s: SfxEffect) => `    { "id": ${q(s.id)}, "priority": ${s.priority}, "samples": [`
    + (s.samples.length ? `\n${s.samples.map(sample).join(',\n')} ]` : ']') + ' }';
  return `{\n  "voices": ${bank.voices},\n  "sounds": [\n${bank.sounds.map(sound).join(',\n')}\n  ]\n}\n`;
}

/** An id from a file name: small letters, digits and _, starting with a letter, none of `taken`. */
export function idFor(name: string, taken: ReadonlySet<string>): string {
  let id = name.replace(/\.[^.]+$/, '').toLowerCase().replace(/[^a-z0-9_]+/g, '_').replace(/^_+|_+$/g, '');
  if (!/^[a-z]/.test(id)) id = `sfx_${id}`;
  let out = id;
  for (let n = 2; taken.has(out); n++) out = `${id}_${n}`;
  return out;
}

/** A new effect for a WAV file, its only sample active. */
export function effectFor(file: string, taken: ReadonlySet<string>): SfxEffect {
  return { id: idFor(file, taken), priority: 0, samples: [{ file, active: true, ...DEFAULTS }] };
}

/** The rate the DSP really plays at for a rate asked for: the pitch register's steps. */
export function playedRate(rate: number): number {
  const pitch = Math.min(0x3fff, Math.max(1, Math.floor((rate * 32 + 125) / 250)));
  return (pitch * DSP_RATE) / 4096;
}

/** 16-bit samples from the server's base64. */
export function decodePcm(base64: string): Int16Array {
  const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
  const out = new Int16Array(bytes.length >> 1);
  for (let i = 0; i < out.length; i++) out[i] = (bytes[2 * i] | (bytes[2 * i + 1] << 8)) << 16 >> 16;
  return out;
}

/** A voice of the effects, as lib/sound/sfx_voices.h keeps it: busy until frame `end`. */
export interface VoiceState {
  end: number;
  priority: number;
  start: number;
  effect: number;
}

/**
 * The voice sdevkit_sfx_play takes for an effect of `priority` at frame `now`, of the top `count` of eight
 * (8 - count to 7): a free one, else the one of the lowest priority not above the effect's (the older of
 * equal priority); -1 when the effect is dropped.
 */
export function chooseVoice(voices: readonly VoiceState[], count: number, priority: number, now: number): number {
  for (let k = 8 - count; k < 8; k++) if (voices[k].end <= now) return k;
  let v = -1;
  for (let k = 8 - count; k < 8; k++) {
    const c = voices[k];
    if (c.priority > priority) continue;
    if (v < 0 || c.priority < voices[v].priority || (c.priority === voices[v].priority && c.start < voices[v].start)) v = k;
  }
  return v;
}
