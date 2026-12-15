/**
 * The BRR Lab in the studio: the editor of a game's sound effects (sfx.json, docs/sound.md), as
 * tools/brr_lab.html is outside it. It is a second view of the tab of sfx.json: it reads the tab's text
 * and gives back new text, so saving, the unsaved mark and changes on disk work as for any file. Every
 * sample is converted by the server with the kit's converter (server/src/sound.rs): the bytes, the sizes
 * and "SNES", the voice as the S-DSP plays it, are what the build makes. The checks are the build's too,
 * with the line in the file.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { Api, BankCheck, SampleResult } from './api';
import { join, parent } from './paths';
import {
  chooseVoice, decodePcm, DEFAULTS, DSP_RATE, effectFor, FRAME, PRESETS, playedRate, readBank, writeBank,
  type SfxBank, type SfxEffect, type SfxSample, type VoiceState,
} from './sfx';

interface Props {
  api: Api;
  /** the path of sfx.json in the project */
  path: string;
  /** the tab's text, and whether it is saved */
  text: string;
  dirty: boolean;
  onChange: (text: string) => void;
  onSave: () => void;
  /** the folders that changed on disk (App's refresh), so that new or changed WAV files are read again */
  refresh: { count: number; dirs: ReadonlySet<string> };
  /** a place in a file, from a message of the build */
  onPlace: (path: string, line: number) => void;
  onError: (message: string) => void;
}

type Conversion = SampleResult | { error: string };

/** The sound: one AudioContext for the page, made at the first click (browsers want a gesture). */
class Player {
  private ctx: AudioContext | null = null;
  private solo: AudioBufferSourceNode | null = null;

  audio(): AudioContext {
    if (!this.ctx) this.ctx = new AudioContext();
    if (this.ctx.state === 'suspended') void this.ctx.resume();
    return this.ctx;
  }

  get time(): number {
    return this.ctx?.currentTime ?? 0;
  }

  get started(): boolean {
    return this.ctx !== null;
  }

  /** Plays samples at `rate`; without `when`, it stops what played alone before. */
  play(samples: Int16Array | Float32Array, rate: number, when?: number): AudioBufferSourceNode {
    const ctx = this.audio();
    const b = ctx.createBuffer(1, Math.max(1, samples.length), rate);
    const ch = b.getChannelData(0);
    if (samples instanceof Float32Array) ch.set(samples);
    else for (let i = 0; i < samples.length; i++) ch[i] = samples[i] / 32768;
    const s = ctx.createBufferSource();
    s.buffer = b;
    s.connect(ctx.destination);
    if (when === undefined) {
      try { this.solo?.stop(); } catch { /* (ended already) */ }
      this.solo = s;
    }
    s.start(when ?? 0);
    return s;
  }

  /** Plays a file as the browser decodes it: the original. */
  async playFile(bytes: Uint8Array): Promise<void> {
    const buffer = await this.audio().decodeAudioData(bytes.slice().buffer);
    this.play(buffer.getChannelData(0), buffer.sampleRate);
  }
}

const settingsKey = (file: string, x: SfxSample) => `${file}|${x.rate}|${x.treble}|${x.gain}|${x.trim}|${x.volume}`;

/** A message of the build split into its place and its text ("path:line: text"). */
function place(message: string): { path: string; line: number; text: string } | null {
  const m = /^([^:\n]+):(\d+): ([\s\S]*)$/.exec(message);
  return m ? { path: m[1], line: Number(m[2]), text: m[3] } : null;
}

const isWav = (name: string) => /\.wav$/i.test(name);

export function SoundLab({ api, path, text, dirty, onChange, onSave, refresh, onPlace, onError }: Props) {
  const folder = parent(path);
  const parsed = useMemo((): { bank: SfxBank } | { error: string } => {
    try {
      return { bank: readBank(text) };
    } catch (e) {
      return { error: (e as Error).message };
    }
  }, [text]);
  const bank = 'bank' in parsed ? parsed.bank : null;
  const [selected, setSelected] = useState(0);
  const [wavs, setWavs] = useState<string[]>([]);
  // rises when a WAV file in the folder may have changed: the conversions are asked for again
  const [wavRevision, setWavRevision] = useState(0);
  const [check, setCheck] = useState<BankCheck | null>(null);
  const [conversions, setConversions] = useState<ReadonlyMap<string, Conversion>>(new Map());
  const asked = useRef(new Set<string>());
  const player = useRef(new Player());

  // the WAV files of the folder; again, with every conversion, when something in it changed on disk
  const seenRefresh = useRef(refresh.count);
  useEffect(() => {
    if (refresh.count !== seenRefresh.current) {
      seenRefresh.current = refresh.count;
      if (!refresh.dirs.has(folder) && !refresh.dirs.has('')) return;
      asked.current.clear();
      setConversions(new Map());
      setWavRevision((n) => n + 1);
    }
    let live = true;
    api.list(folder).then((entries) => {
      if (live) setWavs(entries.filter((e) => !e.dir && isWav(e.name)).map((e) => e.name));
    }).catch(() => {});
    return () => { live = false; };
  }, [api, folder, refresh]);

  // the build's check of the text as it is, a moment after the last change
  useEffect(() => {
    let live = true;
    const timer = setTimeout(() => {
      api.sfxCheck(path, text).then((c) => { if (live) setCheck(c); }).catch((e) => onError((e as Error).message));
    }, 250);
    return () => { live = false; clearTimeout(timer); };
  }, [api, path, text, wavRevision, onError]);

  /** The conversion of a sample, asked for once per file and settings. */
  const conversion = useCallback((x: SfxSample): Conversion | undefined => {
    const file = join(folder, x.file);
    const key = settingsKey(file, x);
    if (!asked.current.has(key)) {
      asked.current.add(key);
      const { rate, treble, gain, trim, volume } = x;
      api.sfxSample(file, { rate, treble, gain, trim, volume })
        .then((r): Conversion => r, (e): Conversion => ({ error: (e as Error).message }))
        .then((r) => setConversions((old) => new Map(old).set(key, r)));
    }
    return conversions.get(key);
  }, [api, folder, conversions]);

  const update = (change: (bank: SfxBank) => void) => {
    if (!bank) return;
    const copy = structuredClone(bank);
    change(copy);
    onChange(writeBank(copy));
  };

  // Ctrl+S saves, as in the editor
  const onKeyDown = (e: React.KeyboardEvent) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
      e.preventDefault();
      onSave();
    }
  };

  if (!bank) {
    return (
      <div className="lab" onKeyDown={onKeyDown}>
        <div className="lab-panel">
          <h2>sfx.json is not JSON the Lab can read</h2>
          <Messages check={check} fallback={'error' in parsed ? parsed.error : ''} onPlace={onPlace} />
          <p className="note">Correct it as text, then come back.</p>
        </div>
      </div>
    );
  }

  const sel = Math.min(selected, Math.max(0, bank.sounds.length - 1));
  const effect = bank.sounds[sel] as SfxEffect | undefined;
  const used = new Set(bank.sounds.flatMap((s) => s.samples.map((x) => x.file)));
  const unused = wavs.filter((w) => !used.has(w)).sort();
  const sizes = new Map(check?.effects.map((e) => [e.index, e]) ?? []);

  const addEffects = (files: string[]) => update((b) => {
    const taken = new Set(b.sounds.map((s) => s.id));
    for (const f of files) {
      const e = effectFor(f, taken);
      taken.add(e.id);
      b.sounds.push(e);
    }
    setSelected(b.sounds.length - 1);
  });

  const move = (i: number, d: number) => update((b) => {
    const j = i + d;
    if (j < 0 || j >= b.sounds.length) return;
    [b.sounds[i], b.sounds[j]] = [b.sounds[j], b.sounds[i]];
    setSelected(j);
  });

  const removeEffect = (i: number) => {
    if (!window.confirm(`Remove the effect "${bank.sounds[i].id}"? The numbers of the effects after it change.`)) return;
    update((b) => { b.sounds.splice(i, 1); });
    if (sel >= i) setSelected(Math.max(0, sel - 1));
  };

  /** WAV files dropped from outside: copied into the folder (the build reads them there), then samples of the effect. */
  const dropWavs = async (files: File[]) => {
    const taken: string[] = [];
    for (const f of files.filter((f) => isWav(f.name))) {
      const bytes = new Uint8Array(await f.arrayBuffer());
      if (wavs.includes(f.name)) {
        const old = await api.read(join(folder, f.name)).catch(() => null);
        const same = old && old.length === bytes.length && old.every((b, k) => b === bytes[k]);
        if (!same && !window.confirm(`${f.name} is in ${folder || 'the project'} already, with other content. Replace it?`)) continue;
      }
      try {
        await api.write(join(folder, f.name), bytes);
        taken.push(f.name);
      } catch (e) {
        onError((e as Error).message);
      }
    }
    if (!taken.length) return;
    if (effect) {
      update((b) => {
        const fx = b.sounds[sel];
        for (const name of taken) fx.samples.push({ file: name, active: !fx.samples.some((x) => x.active), ...DEFAULTS });
      });
    } else {
      addEffects(taken);
    }
  };

  return (
    <div className="lab" onKeyDown={onKeyDown} tabIndex={-1}>
      <div className="lab-panel lab-bank">
        <div className="lab-bar">
          <h2>Sound effects</h2>
          <span className="note">{path}</span>
          <span className="grow" />
          <label className="note">Voices for effects{' '}
            <input
              type="number" min={1} max={8} value={bank.voices}
              onChange={(e) => update((b) => { b.voices = Math.max(1, Math.min(8, Math.round(Number(e.target.value) || 1))); })}
            />
          </label>
          <button className="primary" onClick={onSave} disabled={!dirty} title="Save sfx.json (Ctrl+S)">Save</button>
        </div>
        {check?.read && (
          <div className="lab-bar">
            <span className="note">Audio RAM</span>
            <div className={`meter${check.bytes > check.space ? ' over' : ''}`}>
              <div style={{ width: `${Math.min(100, (100 * check.bytes) / check.space)}%` }} />
            </div>
            <span className="note">
              {check.bytes.toLocaleString('en')} of {check.space.toLocaleString('en')} bytes next to the driver
              {check.songs ? '; the game’s songs leave less, which the build checks' : ''}
            </span>
          </div>
        )}
        <Messages check={check} onPlace={onPlace} />
      </div>

      <div className="lab-columns">
        <div className="lab-panel lab-effects">
          <div className="lab-bar">
            <h2>Effects</h2>
            <span className="grow" />
            <button onClick={() => update((b) => {
              let n = b.sounds.length + 1;
              while (b.sounds.some((s) => s.id === `effect${n}`)) n++;
              b.sounds.push({ id: `effect${n}`, priority: 0, samples: [] });
              setSelected(b.sounds.length - 1);
            })}>+ Effect</button>
          </div>
          <p className="note">The number of an effect is its place in the file: SFX_&lt;ID&gt; in the generated header.</p>
          <ul className="effects">
            {bank.sounds.map((s, i) => {
              const size = sizes.get(i);
              const active = s.samples.find((x) => x.active);
              return (
                <li key={i} className={i === sel ? 'selected' : ''} onClick={() => setSelected(i)}>
                  <span className="fx-number">{i}</span>
                  <span className="fx-id">{s.id}</span>
                  <span className="note">
                    {active ? (size ? `${size.bytes.toLocaleString('en')} B · ${size.frames} fr` : active.file) : 'disabled'}
                    {` · prio ${s.priority}`}
                  </span>
                  <span className="grow" />
                  <button onClick={(e) => { e.stopPropagation(); move(i, -1); }} disabled={i === 0} aria-label="Up">↑</button>
                  <button onClick={(e) => { e.stopPropagation(); move(i, 1); }} disabled={i === bank.sounds.length - 1} aria-label="Down">↓</button>
                  <button onClick={(e) => { e.stopPropagation(); removeEffect(i); }} aria-label={`Remove ${s.id}`}>×</button>
                </li>
              );
            })}
          </ul>
          {unused.length > 0 && (
            <div className="unused">
              <div className="lab-bar">
                <span className="note">WAV files no effect uses</span>
                <span className="grow" />
                <button onClick={() => addEffects(unused)}>Add all</button>
              </div>
              {unused.map((w) => (
                <div key={w} className="lab-bar">
                  <span>{w}</span>
                  <span className="grow" />
                  <button onClick={() => addEffects([w])}>+ Effect</button>
                </div>
              ))}
            </div>
          )}
        </div>

        <div className="lab-right">
          {effect ? (
            <EffectEditor
              key={sel}
              effect={effect}
              wavs={wavs}
              folder={folder}
              api={api}
              player={player.current}
              conversion={conversion}
              onUpdate={(change) => update((b) => change(b.sounds[sel]))}
              onDrop={(files) => void dropWavs(files)}
            />
          ) : (
            <div className="lab-panel">
              <p className="note">No effect yet: add one, or drop WAV files here.</p>
              <DropZone onDrop={(files) => void dropWavs(files)} />
            </div>
          )}
          <Pads bank={bank} player={player.current} conversion={conversion} />
        </div>
      </div>
    </div>
  );
}

/** The build's messages, each with its place as a link. */
function Messages({ check, fallback, onPlace }: { check: BankCheck | null; fallback?: string; onPlace: (path: string, line: number) => void }) {
  const errors = check?.errors.length ? check.errors : fallback ? [fallback] : [];
  if (!errors.length) return check ? <p className="note ok">The build takes this file.</p> : null;
  return (
    <ul className="lab-errors">
      {errors.map((m, i) => {
        const p = place(m);
        return (
          <li key={i}>
            {p ? <><button className="link" onClick={() => onPlace(p.path, p.line)}>{p.path}:{p.line}</button>: {p.text}</> : m}
          </li>
        );
      })}
    </ul>
  );
}

function DropZone({ onDrop }: { onDrop: (files: File[]) => void }) {
  const [over, setOver] = useState(false);
  return (
    <div
      className={`drop${over ? ' over' : ''}`}
      onDragOver={(e) => { e.preventDefault(); setOver(true); }}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => { e.preventDefault(); setOver(false); onDrop([...e.dataTransfer.files]); }}
    >Drop WAV files here: they are copied into the folder of sfx.json and become samples of this effect</div>
  );
}

interface EffectProps {
  effect: SfxEffect;
  wavs: string[];
  folder: string;
  api: Api;
  player: Player;
  conversion: (x: SfxSample) => Conversion | undefined;
  onUpdate: (change: (fx: SfxEffect) => void) => void;
  onDrop: (files: File[]) => void;
}

function EffectEditor({ effect, wavs, folder, api, player, conversion, onUpdate, onDrop }: EffectProps) {
  const [id, setId] = useState(effect.id);
  useEffect(() => setId(effect.id), [effect.id]);
  const [adding, setAdding] = useState('');

  const playVariants = () => {
    let t = player.audio().currentTime + 0.05;
    for (const x of effect.samples) {
      const r = conversion(x);
      if (!r || 'error' in r) continue;
      const snes = decodePcm(r.played);
      player.play(snes, DSP_RATE, t);
      t += snes.length / DSP_RATE + 0.4;
    }
  };

  return (
    <div className="lab-panel">
      <div className="lab-bar">
        <label>Id{' '}
          <input
            className="fx-id-input" value={id} onChange={(e) => setId(e.target.value)}
            onBlur={() => id !== effect.id && onUpdate((fx) => { fx.id = id; })}
            onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }}
          />
        </label>
        <label>Priority{' '}
          <input
            type="number" min={0} max={255} value={effect.priority}
            onChange={(e) => onUpdate((fx) => { fx.priority = Math.max(0, Math.min(255, Math.round(Number(e.target.value) || 0))); })}
          />
        </label>
        <span className="grow" />
        <button onClick={playVariants} disabled={!effect.samples.length}>Play the variants one after the other</button>
      </div>
      {!effect.samples.length && (
        <p className="note">No sample: the effect is disabled (its name stays in the header, it plays nothing).</p>
      )}
      {effect.samples.map((x, i) => (
        <SampleCard
          key={i}
          sample={x}
          wavs={wavs}
          result={conversion(x)}
          onPlayOriginal={() => api.read(join(folder, x.file)).then((b) => player.playFile(b)).catch(() => {})}
          onPlaySnes={(r) => player.play(decodePcm(r.played), DSP_RATE)}
          onUpdate={(change) => onUpdate((fx) => change(fx.samples[i], fx))}
          onRemove={() => onUpdate((fx) => { fx.samples.splice(i, 1); })}
        />
      ))}
      <div className="lab-bar">
        <select value={adding} onChange={(e) => setAdding(e.target.value)} aria-label="WAV file">
          <option value="">WAV file…</option>
          {[...wavs].sort().map((w) => <option key={w} value={w}>{w}</option>)}
        </select>
        <button
          disabled={!adding}
          onClick={() => {
            onUpdate((fx) => { fx.samples.push({ file: adding, active: !fx.samples.some((s) => s.active), ...DEFAULTS }); });
            setAdding('');
          }}
        >+ Sample</button>
      </div>
      <DropZone onDrop={onDrop} />
    </div>
  );
}

interface SampleProps {
  sample: SfxSample;
  wavs: string[];
  result: Conversion | undefined;
  onPlayOriginal: () => void;
  onPlaySnes: (r: SampleResult) => void;
  onUpdate: (change: (x: SfxSample, fx: SfxEffect) => void) => void;
  onRemove: () => void;
}

const hex4 = (n: number) => `$${n.toString(16).toUpperCase().padStart(4, '0')}`;
const signed = (v: number) => `${v > 0 ? '+' : ''}${v.toFixed(1)} dB`;

function SampleCard({ sample: x, wavs, result, onPlayOriginal, onPlaySnes, onUpdate, onRemove }: SampleProps) {
  const r = result && !('error' in result) ? result : null;
  const files = [...new Set([...wavs, x.file])].sort();
  return (
    <div className={`sample${x.active ? ' active' : ''}`}>
      <div className="lab-bar">
        <label>
          <input
            type="checkbox" checked={x.active}
            onChange={(e) => onUpdate((s, fx) => fx.samples.forEach((y) => { y.active = y === s ? e.target.checked : false; }))}
          /> active
        </label>
        <select value={x.file} onChange={(e) => onUpdate((s) => { s.file = e.target.value; })} aria-label="File">
          {files.map((f) => <option key={f} value={f}>{f}</option>)}
        </select>
        <span className="grow" />
        <button onClick={onPlayOriginal} disabled={!wavs.includes(x.file)}>Original</button>
        <button className="primary" onClick={() => r && onPlaySnes(r)} disabled={!r} title="As the S-DSP plays it">SNES</button>
        <button onClick={onRemove}>Remove</button>
      </div>
      <Slider label="Rate" min={2000} max={32000} step={500} value={x.rate}
        show={(v) => `${(playedRate(v) / 1000).toFixed(2)} kHz`} onChange={(v) => onUpdate((s) => { s.rate = v; })} />
      <div className="presets">
        {PRESETS.map((p) => (
          <button key={p} className={p === x.rate ? 'on' : ''} onClick={() => onUpdate((s) => { s.rate = p; })}>{p / 1000} kHz</button>
        ))}
      </div>
      <Slider label="Treble" min={0} max={18} step={0.5} value={x.treble} show={(v) => `+${v.toFixed(1)} dB`}
        onChange={(v) => onUpdate((s) => { s.treble = v; })} />
      <Slider label="Gain" min={-18} max={12} step={0.5} value={x.gain} show={signed}
        onChange={(v) => onUpdate((s) => { s.gain = v; })} />
      <Slider label="Volume" min={0} max={127} step={1} value={x.volume} show={String}
        onChange={(v) => onUpdate((s) => { s.volume = v; })} />
      <div className="slider">
        <span>Trim</span>
        <label className="note">
          <input type="checkbox" checked={x.trim} onChange={(e) => onUpdate((s) => { s.trim = e.target.checked; })} />
          {' '}silence below -50 dB at both ends
        </label>
      </div>
      {result && 'error' in result && <p className="warn">{result.error}</p>}
      {!result && <p className="note">converting…</p>}
      {r && (
        <>
          <div className="stats">
            <span>BRR <b>{r.bytes.toLocaleString('en')} bytes</b></span>
            <span>length <b>{r.seconds.toFixed(3)} s, {r.frames} frames</b></span>
            <span>pitch <b>{hex4(r.pitch)}</b></span>
            <span>SNR <b>{r.snr === null ? 'exact' : `${r.snr.toFixed(1)} dB`}</b></span>
            <span>filters <b>{r.filters.join('/')}</b></span>
            <span>file <b>{r.source.rate} Hz, {r.source.channels} ch, {r.source.float ? 'float' : `${r.source.bits} bit`}</b></span>
            {r.clipped > 0 && <span className="warn">{r.clipped} samples clipped by the gain: lower it</span>}
          </div>
          <Wave input={r.input} played={r.played} />
        </>
      )}
    </div>
  );
}

function Slider({ label, min, max, step, value, show, onChange }: {
  label: string; min: number; max: number; step: number; value: number;
  show: (v: number) => string; onChange: (v: number) => void;
}) {
  // the value while it is dragged; the file changes when the slider is let go
  const [moving, setMoving] = useState<number | null>(null);
  const commit = () => {
    if (moving !== null && moving !== value) onChange(moving);
    setMoving(null);
  };
  return (
    <div className="slider">
      <span>{label}</span>
      <input
        type="range" min={min} max={max} step={step} value={moving ?? value} aria-label={label}
        onChange={(e) => setMoving(Number(e.target.value))}
        onPointerUp={commit} onKeyUp={commit} onBlur={commit}
      />
      <output>{show(moving ?? value)}</output>
    </div>
  );
}

/** The wave: what went into the encoder (grey) and what the SNES plays (blue), each over the whole width. */
function Wave({ input, played }: { input: string; played: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = canvas.current;
    const g = c?.getContext('2d');
    if (!c || !g) return;
    const css = getComputedStyle(c);
    g.clearRect(0, 0, c.width, c.height);
    const mid = c.height / 2;
    const lane = (data: Int16Array, color: string) => {
      g.strokeStyle = color;
      g.lineWidth = 2;
      g.beginPath();
      const n = data.length;
      const w = c.width;
      for (let px = 0; px < w; px++) {
        const a = Math.floor((px * n) / w);
        const b = Math.max(a + 1, Math.floor(((px + 1) * n) / w));
        let lo = 32767;
        let hi = -32768;
        for (let i = a; i < b && i < n; i++) {
          if (data[i] < lo) lo = data[i];
          if (data[i] > hi) hi = data[i];
        }
        if (hi < lo) continue;
        g.moveTo(px + 0.5, mid - (hi / 32768) * mid);
        g.lineTo(px + 0.5, mid - (lo / 32768) * mid);
      }
      g.stroke();
    };
    lane(decodePcm(input), css.getPropertyValue('--wave-input').trim());
    g.globalAlpha = 0.75;
    lane(decodePcm(played), css.getPropertyValue('--wave-snes').trim());
    g.globalAlpha = 1;
  }, [input, played]);
  return <canvas ref={canvas} className="wave" width={1400} height={160} />;
}

interface Voice extends VoiceState {
  node: AudioBufferSourceNode | null;
}

/** The pads: each calls sdevkit_sfx_play as the game does, with the voices and priorities of the file. */
function Pads({ bank, player, conversion }: { bank: SfxBank; player: Player; conversion: (x: SfxSample) => Conversion | undefined }) {
  const voices = useRef<Voice[]>(Array.from({ length: 8 }, () => ({ end: 0, priority: 0, start: 0, effect: -1, node: null })));
  const [, tick] = useState(0);
  const [flash, setFlash] = useState('');
  useEffect(() => {
    const timer = setInterval(() => { if (player.started) tick((n) => n + 1); }, 100);
    return () => clearInterval(timer);
  }, [player]);
  const now = () => Math.floor(player.time / FRAME);

  // every effect's active sample, converted before its pad is pressed
  const ready = bank.sounds.map((s) => {
    const x = s.samples.find((y) => y.active);
    const r = x && conversion(x);
    return r && !('error' in r) ? r : null;
  });

  const play = (i: number) => {
    const fx = bank.sounds[i];
    const r = ready[i];
    if (!r) return;
    player.audio();
    const t = now();
    const v = chooseVoice(voices.current, bank.voices, fx.priority, t);
    if (v < 0) {
      setFlash(`dropped ${fx.id}`);
      setTimeout(() => setFlash(''), 1200);
      return;
    }
    const vc = voices.current[v];
    try { vc.node?.stop(); } catch { /* (ended already) */ }
    vc.node = player.play(decodePcm(r.played), DSP_RATE, player.time);
    Object.assign(vc, { end: t + r.frames, priority: fx.priority, start: t, effect: i });
    tick((n) => n + 1);
  };

  const t = now();
  return (
    <div className="lab-panel">
      <h2>Play as the game does</h2>
      <p className="note">
        Each pad calls sdevkit_sfx_play: a free voice takes the effect; if all are busy it replaces the voice of the
        lowest priority not above its own (the older of equal priority), else it is dropped.
      </p>
      <div className="pads">
        {bank.sounds.map((s, i) => (
          <button key={i} onClick={() => play(i)} disabled={!ready[i]}>{s.id} ({s.priority})</button>
        ))}
      </div>
      <div className="voices">
        {Array.from({ length: bank.voices }, (_, k) => 8 - bank.voices + k).map((k) => {
          const vc = voices.current[k];
          const busy = vc.end > t;
          return <span key={k} className={busy ? 'busy' : ''}>voice {k}: {busy ? bank.sounds[vc.effect]?.id ?? '?' : 'free'}</span>;
        })}
        {flash && <span className="warn">{flash}</span>}
      </div>
    </div>
  );
}
