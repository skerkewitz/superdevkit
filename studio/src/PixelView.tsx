/**
 * The Pixels view (docs/studio-pixel-editor.md, ADR-6HE1YR61): the pixel art editor on the project's sprite
 * files and pictures. The explorer lists them; the editor draws on a picture, or on a sprite file's frames in
 * layers, with its palette in the SNES's colours and its animations played beside. The model is pixels.ts; the
 * pixels come from the server as the build reads them, and Save writes the PNGs and the sprite file. An
 * Aseprite file becomes a sprite file (aseprite.ts, ADR-6HE5WV09).
 */
import { useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { ApiError, type Api, type PixelFiles } from './api';
import { importAseprite, readAseprite, sizesFor, type AseFile } from './aseprite';
import { baseName, parent } from './paths';
import {
  addRow, base64Bytes, encodePng, fill, flatten, frameAt, frameCount, FIRST_PALETTE, fromSnes, hex, layerPng, line, neighbours,
  paint, perfect, pictureDoc, readSprite, rectangle, spriteText, toSnes, viewOf, type Anim, type PixelDoc, type Point, type Rgb,
  brush, clearRect, copyPiece, flipRect, moveFrame, rectOf, removeFrame, shade, stamp, type Piece, type Rect,
} from './pixels';

const decoder = new TextDecoder();

export const isAseprite = (path: string): boolean => /\.(aseprite|ase)$/i.test(path);

/** Where a new sprite file goes: the first folder of [assets], else beside the others. */
function newFolder(files: PixelFiles | null): string {
  return files?.folders[0] ?? (files?.sprites[0] ? parent(files.sprites[0]) : '');
}

// --- the document: loading, changing, undoing, saving ---------------------------------------------------------

export interface Pixels {
  files: PixelFiles | null;
  path: string | null;
  open: (path: string) => void;
  doc: PixelDoc | null;
  /** why the file cannot be drawn on */
  problem: string | null;
  dirty: boolean;
  /** the file changed on disk while it has changes of its own */
  changedOnDisk: boolean;
  change: (next: PixelDoc) => void;
  undo: () => void;
  redo: () => void;
  canUndo: boolean;
  canRedo: boolean;
  save: () => Promise<void>;
  reload: () => void;
  create: (name: string, size: number) => Promise<void>;
  /** writes a new sprite file and its layers, and opens it */
  make: (doc: PixelDoc) => Promise<void>;
  /** counts the changes on disk of the open Aseprite file, which the import page reads again */
  asepriteVersion: number;
}

async function loadDoc(api: Api, path: string): Promise<PixelDoc | string> {
  if (path.endsWith('.sprite.json')) {
    const s = readSprite(decoder.decode(await api.read(path)));
    if (typeof s === 'string') return `${path}: ${s}`;
    const layers = [];
    let size: [number, number] | null = null;
    for (const l of s.layers) {
      let pic;
      try {
        pic = await api.mapPicture(l.png);
      } catch (e) {
        return `the layer ${l.name}: ${(e as Error).message}`;
      }
      if (!pic.palette) return `${l.png} has no palette: a layer is an indexed PNG`;
      if (size && (size[0] !== pic.width || size[1] !== pic.height)) return `${l.png} is ${pic.width} x ${pic.height} pixels, the layer below it ${size[0]} x ${size[1]}`;
      size = [pic.width, pic.height];
      layers.push({ ...l, pixels: base64Bytes(pic.pixels) });
    }
    const [width, height] = size ?? [128, s.size];
    return { kind: 'sprite', path, width, height, palette: s.palette, alpha: [], layers, size: s.size, animations: s.animations, json: s.json };
  }
  const pic = await api.mapPicture(path);
  if (!pic.palette) return `${path} has no palette. The editor draws on indexed pictures, a pixel the number of a colour; the Pixel Lab (tools/pixel_lab.md) makes one of any picture.`;
  return pictureDoc(path, { ...pic, palette: pic.palette, pixels: base64Bytes(pic.pixels) });
}

/** Whether two documents have the same pixels, colours and animations. */
function same(a: PixelDoc, b: PixelDoc): boolean {
  if (a.width !== b.width || a.height !== b.height || a.layers.length !== b.layers.length) return false;
  if (a.kind === 'sprite' ? spriteText(a) !== spriteText(b) : JSON.stringify([a.palette, a.alpha]) !== JSON.stringify([b.palette, b.alpha])) return false;
  return a.layers.every((l, i) => l.pixels.length === b.layers[i].pixels.length && l.pixels.every((p, j) => p === b.layers[i].pixels[j]));
}

export function usePixels({ api, active, refresh, onError }: {
  api: Api;
  active: boolean;
  refresh: { count: number; dirs: ReadonlySet<string> };
  onError: (message: string) => void;
}): Pixels {
  const [files, setFiles] = useState<PixelFiles | null>(null);
  const [path, setPath] = useState<string | null>(null);
  const [doc, setDoc] = useState<PixelDoc | null>(null);
  const [saved, setSaved] = useState<PixelDoc | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [changedOnDisk, setChangedOnDisk] = useState(false);
  const [asepriteVersion, setAsepriteVersion] = useState(0);
  const [history, setHistory] = useState<{ past: PixelDoc[]; future: PixelDoc[] }>({ past: [], future: [] });
  const now = useRef({ doc, saved, path });
  now.current = { doc, saved, path };

  const list = useCallback(() => {
    api.pixelFiles().then(setFiles).catch((e) => onError(`The pictures: ${(e as Error).message}`));
  }, [api, onError]);
  useEffect(() => { if (active) list(); }, [active, list, refresh.count]);

  const load = useCallback(async (p: string) => {
    try {
      const d = await loadDoc(api, p);
      if (now.current.path !== p) return;
      if (typeof d === 'string') {
        setProblem(d);
        setDoc(null);
        setSaved(null);
      } else {
        setProblem(null);
        setDoc(d);
        setSaved(d);
      }
      setChangedOnDisk(false);
      setHistory({ past: [], future: [] });
    } catch (e) {
      onError(e instanceof ApiError || e instanceof Error ? e.message : String(e));
    }
  }, [api, onError]);

  const open = useCallback((p: string) => {
    const { doc: d, saved: s } = now.current;
    if (d && d !== s && !window.confirm(`${baseName(d.path)} has changes that are not saved. Open ${baseName(p)} anyway?`)) return;
    setPath(p);
    now.current.path = p;
    setDoc(null);
    setSaved(null);
    setProblem(null);
    if (!isAseprite(p)) void load(p);
  }, [load]);

  // a change on disk: taken when there is none here, else said
  const seen = useRef(refresh.count);
  useEffect(() => {
    if (refresh.count === seen.current) return;
    seen.current = refresh.count;
    const { doc: d, saved: s, path: p } = now.current;
    if (!p) return;
    const mine = [p, ...(d?.layers.map((l) => l.png) ?? [])];
    if (!refresh.dirs.has('') && !mine.some((f) => refresh.dirs.has(f))) return;
    if (isAseprite(p)) {
      setAsepriteVersion((v) => v + 1);
      return;
    }
    void loadDoc(api, p).then((fresh) => {
      if (now.current.path !== p) return;
      if (typeof fresh === 'string') {
        if (!d) setProblem(fresh);
        return;
      }
      if (s && same(fresh, s)) return;
      if (d && d !== s) setChangedOnDisk(true);
      else void load(p);
    }).catch(() => {});
  }, [refresh, api, load]);

  const change = useCallback((next: PixelDoc) => {
    const d = now.current.doc;
    if (!d || next === d) return;
    setHistory((h) => ({ past: [...h.past.slice(-199), d], future: [] }));
    setDoc(next);
  }, []);
  const undo = useCallback(() => {
    setHistory((h) => {
      const d = now.current.doc;
      if (!h.past.length || !d) return h;
      setDoc(h.past[h.past.length - 1]);
      return { past: h.past.slice(0, -1), future: [d, ...h.future] };
    });
  }, []);
  const redo = useCallback(() => {
    setHistory((h) => {
      const d = now.current.doc;
      if (!h.future.length || !d) return h;
      setDoc(h.future[0]);
      return { past: [...h.past, d], future: h.future.slice(1) };
    });
  }, []);

  const save = useCallback(async () => {
    const { doc: d, saved: s } = now.current;
    if (!d) return;
    try {
      if (d.kind === 'picture') {
        await api.write(d.path, await encodePng(d.width, d.height, d.palette, d.layers[0].pixels, d.alpha));
      } else {
        const colours = !s || s.palette !== d.palette;
        for (const l of d.layers) {
          const old = s?.layers.find((x) => x.png === l.png);
          if (colours || !old || old.pixels !== l.pixels) await api.write(l.png, await encodePng(d.width, d.height, d.palette, l.pixels));
        }
        await api.write(d.path, spriteText(d));
      }
      setSaved(d);
      setChangedOnDisk(false);
    } catch (e) {
      onError(`Saving ${d.path}: ${(e as Error).message}`);
    }
  }, [api, onError]);

  const make = useCallback(async (d: PixelDoc) => {
    try {
      for (const l of d.layers) await api.write(l.png, await encodePng(d.width, d.height, d.palette, l.pixels));
      await api.write(d.path, spriteText(d));
      list();
      setPath(d.path);
      now.current.path = d.path;
      setProblem(null);
      setDoc(d);
      setSaved(d);
      setHistory({ past: [], future: [] });
    } catch (e) {
      onError(`Making ${d.path}: ${(e as Error).message}`);
    }
  }, [api, list, onError]);

  /** A new sprite file of one row of frames and one layer, in the first folder of [assets]. */
  const create = useCallback(async (name: string, size: number) => {
    const folder = newFolder(files);
    const dir = folder === '' ? '' : `${folder.replace(/\/$/, '')}/`;
    const file = `${dir}${name}.sprite.json`;
    if (files?.sprites.includes(file)) {
      onError(`${file} is there already`);
      return;
    }
    await make({
      kind: 'sprite', path: file, width: 128, height: size, palette: FIRST_PALETTE, alpha: [],
      layers: [{ name: 'art', png: `${dir}${name}.png`, shown: true, pixels: new Uint8Array(128 * size) }],
      size, animations: [], json: { sprite: 1 },
    });
  }, [files, make, onError]);

  return {
    files, path, open, doc, problem, dirty: doc !== null && doc !== saved, changedOnDisk, change, undo, redo,
    canUndo: history.past.length > 0, canRedo: history.future.length > 0, save, reload: () => path && void load(path), create, make, asepriteVersion,
  };
}

// --- the explorer --------------------------------------------------------------------------------------------

export function PixelExplorer({ pixels }: { pixels: Pixels }) {
  const { files, path, dirty } = pixels;
  const make = () => {
    const name = window.prompt('The new sprite file’s name (a C name: hero, coins); its sprites are 16 x 16 pixels:')?.trim();
    if (!name) return;
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) {
      window.alert(`${name} is no C name: letters a to z, digits and _, not first a digit.`);
      return;
    }
    void pixels.create(name, 16);
  };
  const entry = (p: string, note?: string, off = false) => (
    <li key={p}>
      <div className={`map-file${p === path ? ' selected' : ''}${off ? ' off' : ''}`} onClick={() => pixels.open(p)} title={p}>
        <span className="map-file-name">{baseName(p).replace(/\.sprite\.json$|\.png$|\.aseprite$|\.ase$/i, '')}{p === path && dirty ? ' •' : ''}</span>
        {note && <span className="note">{note}</span>}
      </div>
    </li>
  );
  return (
    <div className="map-explorer">
      <div className="toolbar"><span className="sidebar-title">Sprites</span><button onClick={make} title="A new sprite file">+ Sprite</button></div>
      {files && files.sprites.length === 0 && <p className="note sidebar-note">No sprite file (*.sprite.json) yet.</p>}
      <ul className="map-files">{files?.sprites.map((p) => entry(p, parent(p)))}</ul>
      <div className="toolbar"><span className="sidebar-title">Pictures</span></div>
      <ul className="map-files">
        {files?.pictures.map((p) => entry(p.path, !p.indexed ? 'no palette' : p.height === 1 ? `palette, ${p.width} colours` : `${p.width} × ${p.height}`, !p.indexed))}
      </ul>
      {files && files.aseprite.length > 0 && <>
        <div className="toolbar"><span className="sidebar-title">Aseprite files</span></div>
        <ul className="map-files">{files.aseprite.map((p) => entry(p, 'to import'))}</ul>
      </>}
    </div>
  );
}

// --- the editor --------------------------------------------------------------------------------------------

type Tool = 'select' | 'move' | 'pencil' | 'eraser' | 'shade' | 'fill' | 'line' | 'rectangle' | 'picker';
const TOOLS: { tool: Tool; icon: string; key: string; title: string }[] = [
  { tool: 'select', icon: '⬚', key: 'm', title: 'Select (M): a rectangle of the frame; Ctrl+A all of it, Esc none' },
  { tool: 'move', icon: '✥', key: 'v', title: 'Move (V): the selected pixels of the layer, or the whole frame' },
  { tool: 'pencil', icon: '✎', key: 'b', title: 'Pencil (B): lines a pixel wide at size 1; left button the first colour, right the second' },
  { tool: 'eraser', icon: '⌫', key: 'e', title: 'Eraser (E): colour 0, transparent' },
  { tool: 'shade', icon: '◐', key: 'd', title: 'Shade (D): a pixel of a colour between the first and the second steps one colour along the palette, left button towards the first, right towards the second' },
  { tool: 'fill', icon: '◧', key: 'g', title: 'Fill (G): the area of one colour' },
  { tool: 'line', icon: '╱', key: 'l', title: 'Line (L)' },
  { tool: 'rectangle', icon: '▭', key: 'u', title: 'Rectangle (U)' },
  { tool: 'picker', icon: '⊙', key: 'i', title: 'Picker (I): takes the colour of a pixel' },
];

/** What Ctrl+C and Ctrl+X keep, for Ctrl+V in this file or another. */
let clipboard: Piece | null = null;

/** Draws the part `view` of a document into a canvas, `zoom` pixels a pixel, with its onion skin and grids. */
function paintCanvas(canvas: HTMLCanvasElement, doc: PixelDoc, view: { x: number; y: number; w: number; h: number }, zoom: number,
  colours: Rgb[], onion: number[], grid: { pixels: boolean; tiles: boolean }, sel: Rect | null = null) {
  canvas.width = view.w * zoom;
  canvas.height = view.h * zoom;
  const ctx = canvas.getContext('2d');
  if (!ctx) return;
  const image = new ImageData(view.w, view.h);
  const flat = flatten(doc);
  const put = (frame: { x: number; y: number }, alpha: number) => {
    for (let y = 0; y < view.h; y++) {
      for (let x = 0; x < view.w; x++) {
        const sx = frame.x + x;
        const sy = frame.y + y;
        if (sx >= doc.width || sy >= doc.height) continue;
        const c = flat[sy * doc.width + sx];
        if (c === 0 && doc.kind === 'sprite') continue;
        if (doc.kind === 'picture' && (doc.alpha[c] ?? 255) === 0) continue;
        const rgb = colours[c] ?? [255, 0, 255];
        const i = (y * view.w + x) * 4;
        image.data.set([rgb[0], rgb[1], rgb[2], alpha], i);
      }
    }
  };
  for (const f of onion) put(frameAt(doc, f), 70);
  put(view, 255);
  const small = document.createElement('canvas');
  small.width = view.w;
  small.height = view.h;
  small.getContext('2d')?.putImageData(image, 0, 0);
  ctx.imageSmoothingEnabled = false;
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  ctx.drawImage(small, 0, 0, view.w * zoom, view.h * zoom);
  const lines = (step: number, style: string) => {
    ctx.strokeStyle = style;
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (let x = step; x < view.w; x += step) { ctx.moveTo(x * zoom + 0.5, 0); ctx.lineTo(x * zoom + 0.5, view.h * zoom); }
    for (let y = step; y < view.h; y += step) { ctx.moveTo(0, y * zoom + 0.5); ctx.lineTo(view.w * zoom, y * zoom + 0.5); }
    ctx.stroke();
  };
  if (grid.pixels && zoom >= 8) lines(1, 'rgba(255,255,255,0.08)');
  if (grid.tiles) lines(8, 'rgba(110,200,255,0.45)');
  if (sel) {
    // the selection, in the frame's own pixels: a dashed line in black and white, seen on any colour
    const r = [sel.x * zoom + 0.5, sel.y * zoom + 0.5, sel.w * zoom - 1, sel.h * zoom - 1] as const;
    ctx.lineWidth = 1;
    ctx.setLineDash([4, 4]);
    ctx.strokeStyle = '#000';
    ctx.strokeRect(...r);
    ctx.lineDashOffset = 4;
    ctx.strokeStyle = '#fff';
    ctx.strokeRect(...r);
    ctx.setLineDash([]);
    ctx.lineDashOffset = 0;
  }
}

/** A frame of the sheet, small. */
function Thumb({ doc, frame, colours, zoom }: { doc: PixelDoc; frame: number; colours: Rgb[]; zoom: number }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    if (ref.current) paintCanvas(ref.current, doc, viewOf(doc, frame), zoom, colours, [], { pixels: false, tiles: false });
  }, [doc, frame, colours, zoom]);
  return <canvas ref={ref} className="pixel-thumb" />;
}

/** An animation as the game plays it: a frame for `time` ticks of 1/60 s each. */
function Player({ doc, anim, colours }: { doc: PixelDoc; anim: Anim; colours: Rgb[] }) {
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (anim.time === null || anim.frames.length < 2) return;
    let id = 0;
    let last = performance.now();
    let ticks = 0;
    const step = (t: number) => {
      ticks += (t - last) / (1000 / 60);
      last = t;
      setTick(Math.floor(ticks));
      id = requestAnimationFrame(step);
    };
    id = requestAnimationFrame(step);
    return () => cancelAnimationFrame(id);
  }, [anim]);
  if (anim.frames.length === 0) return <p className="note">No frames yet.</p>;
  const i = anim.time === null ? 0 : Math.floor(tick / anim.time) % anim.frames.length;
  const frame = anim.frames[i] ?? 0;
  return <div className="pixel-player"><Thumb doc={doc} frame={frame} colours={colours} zoom={Math.max(2, Math.floor(64 / doc.size))} /><span className="note">frame {frame}</span></div>;
}

export function PixelLab({ pixels, api, files }: { pixels: Pixels; api: Api; files: PixelFiles | null }) {
  const { doc, problem, path } = pixels;
  const [tool, setTool] = useState<Tool>('pencil');
  const [colour, setColour] = useState<[number, number]>([1, 0]);
  const [zoom, setZoom] = useState(16);
  const [frame, setFrame] = useState(0);
  const [layer, setLayer] = useState(0);
  const [animName, setAnimName] = useState<string | null>(null);
  const [grid, setGrid] = useState({ pixels: true, tiles: false });
  const [onionOn, setOnionOn] = useState(true);
  const [shownIn, setShownIn] = useState('');
  const [strip, setStrip] = useState<Rgb[] | null>(null);
  const [brushSize, setBrushSize] = useState(1);
  // the selection, in the frame's own pixels, so it stays where it is from frame to frame
  const [sel, setSel] = useState<Rect | null>(null);
  const [playing, setPlaying] = useState(false);
  // the document while a tool is being dragged, with the pixels it would draw
  const [draft, setDraft] = useState<PixelDoc | null>(null);
  const [draftSel, setDraftSel] = useState<Rect | null>(null);
  const drag = useRef<{
    start: Point; stroke: Point[]; colour: number; before: PixelDoc; button: number;
    lifted?: { region: Rect; piece: Piece; base: Uint8Array };
  } | null>(null);
  const [dragFrame, setDragFrame] = useState<number | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const actions = useRef<Record<string, () => void> | null>(null);
  // the pixels last pasted or moved, floating over the layer as it was below them: moved again, they leave
  // it as it was, as long as nothing else changed the document
  const floating = useRef<{ doc: PixelDoc; layer: number; sel: Rect; at: Rect; piece: Piece; base: Uint8Array } | null>(null);
  const sameRect = (a: Rect, b: Rect) => a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h;

  // a new file: its first frame and layer, a zoom that shows it whole
  useEffect(() => {
    setFrame(0);
    setAnimName(null);
    setDraft(null);
    setShownIn('');
    setSel(null);
    setPlaying(false);
  }, [path]);
  const loaded = doc?.path;
  useEffect(() => {
    if (!doc) return;
    setLayer(doc.layers.length - 1);
    const v = viewOf(doc, 0);
    setZoom(Math.max(1, Math.min(32, Math.floor(512 / Math.max(v.w, v.h)))));
  }, [loaded]);

  // the colours the sheet is shown in: its own, or a palette strip's (the colours of its first row)
  useEffect(() => {
    if (shownIn === '') { setStrip(null); return; }
    let live = true;
    api.mapPicture(shownIn).then((p) => {
      if (!live || !p.palette) return;
      const px = base64Bytes(p.pixels);
      setStrip(Array.from({ length: p.width }, (_, i) => { const c = p.palette![px[i]] ?? [0, 0, 0, 255]; return [c[0], c[1], c[2]] as Rgb; }));
    }).catch(() => setStrip(null));
    return () => { live = false; };
  }, [api, shownIn]);

  const shown = draft ?? doc;
  const colours: Rgb[] = shown ? shown.palette.map((c, i) => (strip && i > 0 && strip[i] ? strip[i] : c)) : [];
  const { count } = shown ? frameCount(shown) : { count: 0 };
  const anim = shown?.animations.find((a) => a.name === animName) ?? null;
  const view = shown ? viewOf(shown, Math.min(frame, Math.max(0, count - 1))) : null;
  const onion = shown && shown.kind === 'sprite' && onionOn && !playing ? neighbours(shown, frame, anim) : [];
  const shownSel = draftSel ?? sel;

  useEffect(() => {
    if (canvas.current && shown && view) paintCanvas(canvas.current, shown, view, zoom, colours, onion, grid, shownSel);
  });

  // the chosen animation played on the canvas, as the game plays it (8 ticks a frame when it has no time)
  const playAnim = playing ? anim : null;
  useEffect(() => {
    if (!playAnim || playAnim.frames.length === 0) return;
    let id = 0;
    const start = performance.now();
    const time = playAnim.time ?? 8;
    const step = (t: number) => {
      const ticks = Math.floor((t - start) / (1000 / 60));
      setFrame(playAnim.frames[Math.floor(ticks / time) % playAnim.frames.length]);
      id = requestAnimationFrame(step);
    };
    id = requestAnimationFrame(step);
    return () => cancelAnimationFrame(id);
  }, [playAnim]);
  useEffect(() => { if (!anim) setPlaying(false); }, [anim]);

  const lab = useRef({ doc, frame, count, anim });
  lab.current = { doc, frame, count, anim };
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key.toLowerCase() === 's') { e.preventDefault(); void pixels.save(); return; }
      // in a field, the other keys are the field's
      if ((e.target as HTMLElement).closest('input, textarea, select, .cm-editor')) return;
      if (mod && e.key.toLowerCase() === 'z') { e.preventDefault(); if (e.shiftKey) pixels.redo(); else pixels.undo(); return; }
      if (mod && e.key.toLowerCase() === 'y') { e.preventDefault(); pixels.redo(); return; }
      const act = actions.current;
      const k = e.key.toLowerCase();
      if (mod && act && ['c', 'x', 'v', 'a', 'd'].includes(k)) {
        e.preventDefault();
        ({ c: act.copy, x: act.cut, v: act.paste, a: act.selectAll, d: act.deselect } as Record<string, () => void>)[k]();
        return;
      }
      if (mod || e.altKey) return;
      if (act && e.shiftKey && (k === 'h' || k === 'v')) { e.preventDefault(); (k === 'h' ? act.flipH : act.flipV)(); return; }
      if (act && (e.key === 'Delete' || e.key === 'Backspace')) { e.preventDefault(); act.clear(); return; }
      if (e.key === 'Escape') { setSel(null); setPlaying(false); return; }
      if (e.key === 'Enter') { setPlaying((p) => !p); return; }
      if (e.key === '[') { setBrushSize((n) => Math.max(1, n - 1)); return; }
      if (e.key === ']') { setBrushSize((n) => Math.min(8, n + 1)); return; }
      const t2 = TOOLS.find((x) => x.key === e.key.toLowerCase());
      if (t2) { setTool(t2.tool); return; }
      const { count: n } = lab.current;
      if (e.key === ',') setFrame((f) => (f + n - 1) % Math.max(1, n));
      else if (e.key === '.') setFrame((f) => (f + 1) % Math.max(1, n));
      else if (e.key === '+' || e.key === '=') setZoom((z) => Math.min(64, z + (z >= 8 ? 4 : 1)));
      else if (e.key === '-') setZoom((z) => Math.max(1, z - (z > 8 ? 4 : 1)));
      else if (e.key.toLowerCase() === 'x') setColour(([a, b]) => [b, a]);
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [pixels]);

  actions.current = null;
  if (!path) return <div className="empty">Choose a sprite file or a picture on the left.</div>;
  if (isAseprite(path)) return <AsepriteImport key={path} path={path} pixels={pixels} api={api} />;
  if (problem) return <div className="empty">{problem}</div>;
  if (!doc || !shown || !view) return <div className="empty">reading…</div>;

  const current = Math.min(layer, doc.layers.length - 1);
  const at = (e: ReactPointerEvent<HTMLCanvasElement>): Point => {
    const r = e.currentTarget.getBoundingClientRect();
    return [view.x + Math.floor((e.clientX - r.left) / zoom), view.y + Math.floor((e.clientY - r.top) / zoom)];
  };
  const withLayer = (d: PixelDoc, px: Uint8Array): PixelDoc => ({ ...d, layers: d.layers.map((l, i) => (i === current ? { ...l, pixels: px } : l)) });
  const draw = (d: PixelDoc, points: Point[], c: number) => withLayer(d, paint(d.layers[current].pixels, d.width, brush(points, brushSize), c, view));
  // a sprite's colour 0 is transparent: the ramp starts at colour 1 then
  const ramp = (c: number) => (doc.kind === 'sprite' ? Math.max(1, c) : c);
  const shadeOn = (d: PixelDoc, points: Point[], button: number) =>
    withLayer(d, shade(d.layers[current].pixels, d.width, brush(points, brushSize), ramp(colour[1]), ramp(colour[0]), button === 2 ? -1 : 1, view));
  // the selection in the sheet's pixels, and what the selection tools work on: it, or the whole frame
  const abs = (r: Rect): Rect => ({ x: view.x + r.x, y: view.y + r.y, w: r.w, h: r.h });
  const rel = (r: Rect): Rect => ({ x: r.x - view.x, y: r.y - view.y, w: r.w, h: r.h });
  const region = sel ? abs(sel) : view;
  const clear = doc.kind === 'sprite';
  const layerPixels = doc.layers[current].pixels;
  actions.current = {
    copy: () => { clipboard = copyPiece(layerPixels, doc.width, region); },
    cut: () => { clipboard = copyPiece(layerPixels, doc.width, region); pixels.change(withLayer(doc, clearRect(layerPixels, doc.width, region))); },
    paste: () => {
      if (!clipboard) return;
      const x = sel ? region.x : view.x;
      const y = sel ? region.y : view.y;
      const next = withLayer(doc, stamp(layerPixels, doc.width, clipboard, x, y, view, clear));
      pixels.change(next);
      const r = rectOf([x, y], [x + clipboard.w - 1, y + clipboard.h - 1], view);
      setSel(r && rel(r));
      if (r) floating.current = { doc: next, layer: current, sel: r, at: { x, y, w: clipboard.w, h: clipboard.h }, piece: clipboard, base: layerPixels };
      setTool('move');
    },
    clear: () => { if (sel) pixels.change(withLayer(doc, clearRect(layerPixels, doc.width, region))); },
    selectAll: () => setSel({ x: 0, y: 0, w: view.w, h: view.h }),
    deselect: () => setSel(null),
    flipH: () => pixels.change(withLayer(doc, flipRect(layerPixels, doc.width, region, 'h'))),
    flipV: () => pixels.change(withLayer(doc, flipRect(layerPixels, doc.width, region, 'v'))),
  };

  const down = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    if (e.button !== 0 && e.button !== 2) return;
    e.preventDefault();
    setPlaying(false);
    const p = at(e);
    const c = colour[e.button === 2 ? 1 : 0];
    if (tool === 'select') {
      e.currentTarget.setPointerCapture(e.pointerId);
      drag.current = { start: p, stroke: [p], colour: c, before: doc, button: e.button };
      const r = rectOf(p, p, view);
      setDraftSel(r && rel(r));
      return;
    }
    if (tool === 'move') {
      if (!doc.layers[current].shown) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      const f = floating.current;
      const lifted = f && sel && f.doc === doc && f.layer === current && sameRect(f.sel, region)
        ? { region: f.at, piece: f.piece, base: f.base }
        : { region, piece: copyPiece(layerPixels, doc.width, region), base: clearRect(layerPixels, doc.width, region) };
      drag.current = { start: p, stroke: [p], colour: c, before: doc, button: e.button, lifted };
      return;
    }
    if (tool === 'picker') {
      const v = flatten(doc)[p[1] * doc.width + p[0]] ?? 0;
      setColour(([a, b]) => (e.button === 2 ? [a, v] : [v, b]));
      return;
    }
    if (tool === 'fill') {
      pixels.change(withLayer(doc, fill(doc.layers[current].pixels, doc.width, p[0], p[1], c, view)));
      return;
    }
    if (!doc.layers[current].shown) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { start: p, stroke: [p], colour: tool === 'eraser' ? 0 : c, before: doc, button: e.button };
    setDraft(tool === 'shade' ? shadeOn(doc, [p], e.button) : draw(doc, [p], drag.current.colour));
  };
  const move = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    const d = drag.current;
    if (!d) return;
    const p = at(e);
    if (tool === 'select') {
      const r = rectOf(d.start, p, view);
      setDraftSel(r && rel(r));
    } else if (tool === 'move' && d.lifted) {
      const { region: from, piece, base } = d.lifted;
      const dx = p[0] - d.start[0];
      const dy = p[1] - d.start[1];
      setDraft(withLayer(d.before, stamp(base, d.before.width, piece, from.x + dx, from.y + dy, view, clear)));
      if (sel) {
        const r = rectOf([from.x + dx, from.y + dy], [from.x + dx + from.w - 1, from.y + dy + from.h - 1], view);
        setDraftSel(r && rel(r));
      }
    } else if (tool === 'pencil' || tool === 'eraser' || tool === 'shade') {
      const last = d.stroke[d.stroke.length - 1];
      if (last[0] === p[0] && last[1] === p[1]) return;
      d.stroke.push(...line(last[0], last[1], p[0], p[1]).slice(1));
      if (tool === 'shade') setDraft(shadeOn(d.before, d.stroke, d.button));
      else setDraft(draw(d.before, tool === 'pencil' && brushSize === 1 ? perfect(d.stroke) : d.stroke, d.colour));
    } else if (tool === 'line') {
      setDraft(draw(d.before, line(d.start[0], d.start[1], p[0], p[1]), d.colour));
    } else if (tool === 'rectangle') {
      setDraft(draw(d.before, rectangle(d.start[0], d.start[1], p[0], p[1]), d.colour));
    }
  };
  const up = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    const d = drag.current;
    if (!d) return;
    drag.current = null;
    if (tool === 'select') {
      const p = at(e);
      // a click without a drag selects nothing, as in Aseprite
      setSel(p[0] === d.start[0] && p[1] === d.start[1] ? null : draftSel);
    } else if (tool === 'move' && sel && draft && draftSel && d.lifted) {
      setSel(draftSel);
      const p = at(e);
      const { region: from, piece, base } = d.lifted;
      const to = { ...from, x: from.x + p[0] - d.start[0], y: from.y + p[1] - d.start[1] };
      floating.current = { doc: draft, layer: current, sel: abs(draftSel), at: to, piece, base };
    }
    if (draft) pixels.change(draft);
    setDraft(null);
    setDraftSel(null);
  };

  const setPalette = (palette: Rgb[], alpha = doc.alpha) => pixels.change({ ...doc, palette, alpha });
  const [a] = colour;
  const rgb = doc.palette[a] ?? [0, 0, 0];
  const setChannel = (k: number, v: number) => {
    const next = doc.palette.slice();
    const c: Rgb = [...rgb];
    c[k] = fromSnes(Math.max(0, Math.min(31, v)));
    next[a] = c;
    setPalette(next);
  };
  const most = doc.kind === 'sprite' ? 16 : 256;
  const strips = (files?.pictures ?? []).filter((p) => p.indexed && p.height === 1 && p.path !== doc.path);

  const setAnims = (animations: Anim[]) => pixels.change({ ...doc, animations });
  const editAnim = (f: (a: Anim) => Anim) => anim && setAnims(doc.animations.map((x) => (x.name === anim.name ? f(x) : x)));
  const newAnim = () => {
    const name = window.prompt('The new animation’s name (a C name: hero_walk):')?.trim();
    if (!name) return;
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name) || doc.animations.some((x) => x.name === name)) {
      window.alert(`${name} is no C name, or there is an animation of that name already.`);
      return;
    }
    setAnims([...doc.animations, { name, frames: [frame], time: 8 }]);
    setAnimName(name);
  };
  const renameAnim = () => {
    if (!anim) return;
    const to = window.prompt(`A new name for ${anim.name}. What an actor's "anim" names does not change with it; the Game view's check says where it is used.`, anim.name)?.trim();
    if (!to || to === anim.name) return;
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(to) || doc.animations.some((x) => x.name === to)) {
      window.alert(`${to} is no C name, or there is an animation of that name already.`);
      return;
    }
    editAnim((x) => ({ ...x, name: to }));
    setAnimName(to);
  };

  const moveTo = (from: number, to: number) => {
    if (!Number.isInteger(from) || from < 0 || from >= count || from === to || to < 0 || to >= count) return;
    pixels.change(moveFrame(doc, from, to));
    setFrame(to);
  };
  const removeThis = () => {
    const users = doc.animations.filter((x) => x.frames.includes(frame)).map((x) => x.name);
    const said = users.length ? ` It leaves ${users.join(', ')}; an actor that shows one of them by its frame number may show another frame.` : '';
    if (!window.confirm(`Take frame ${frame} away? The frames after it move one place back, and the animations follow them.${said}`)) return;
    pixels.change(removeFrame(doc, frame));
  };

  const setLayers = (layers: PixelDoc['layers']) => pixels.change({ ...doc, layers });
  const newLayer = () => {
    const name = window.prompt('The new layer’s name:', `layer ${doc.layers.length + 1}`)?.trim();
    if (!name) return;
    if (doc.layers.some((l) => l.name === name)) { window.alert(`There is a layer called ${name} already.`); return; }
    setLayers([...doc.layers.slice(0, current + 1), { name, png: layerPng(doc, name), shown: true, pixels: new Uint8Array(doc.width * doc.height) }, ...doc.layers.slice(current + 1)]);
    setLayer(current + 1);
  };
  const moveLayer = (i: number, by: number) => {
    const j = i + by;
    if (j < 0 || j >= doc.layers.length) return;
    const next = doc.layers.slice();
    [next[i], next[j]] = [next[j], next[i]];
    setLayers(next);
    if (current === i) setLayer(j);
  };

  return (
    <div className="pixel-lab">
      <div className="lab-bar map-bar">
        <h2>{baseName(doc.path).replace(/\.sprite\.json$|\.png$/i, '')} <span className="note">{doc.kind === 'sprite' ? `sprites of ${doc.size} x ${doc.size}` : `picture, ${doc.width} x ${doc.height}`}</span></h2>
        <button className="primary" onClick={() => void pixels.save()} disabled={!pixels.dirty} title="Save (Ctrl+S)">Save</button>
        <button onClick={pixels.undo} disabled={!pixels.canUndo} title="Undo (Ctrl+Z)">↶</button>
        <button onClick={pixels.redo} disabled={!pixels.canRedo} title="Redo (Ctrl+Y)">↷</button>
        <span className="pixel-sep" />
        {TOOLS.map((t) => <button key={t.tool} className={tool === t.tool ? 'on' : ''} onClick={() => setTool(t.tool)} title={t.title} aria-label={t.tool}>{t.icon}</button>)}
        <label className="note" title="The pencil’s, eraser’s, shading’s, line’s and rectangle’s width in pixels ([ and ])">size <input className="pixel-size" type="number" min={1} max={8} value={brushSize} onChange={(e) => setBrushSize(Math.max(1, Math.min(8, Number(e.target.value) || 1)))} /></label>
        <button onClick={() => actions.current?.flipH()} title="Flip left to right (Shift+H): the selection, or the frame, of this layer">⇋</button>
        <button onClick={() => actions.current?.flipV()} title="Flip top to bottom (Shift+V): the selection, or the frame, of this layer">⥮</button>
        {shownSel && <span className="note">selection {shownSel.w} × {shownSel.h}</span>}
        <span className="pixel-sep" />
        <button onClick={() => setZoom((z) => Math.max(1, z - (z > 8 ? 4 : 1)))} title="Smaller (-)">−</button>
        <span className="note">{zoom}×</span>
        <button onClick={() => setZoom((z) => Math.min(64, z + (z >= 8 ? 4 : 1)))} title="Larger (+)">+</button>
        <label className="note"><input type="checkbox" checked={grid.pixels} onChange={(e) => setGrid({ ...grid, pixels: e.target.checked })} /> pixels</label>
        <label className="note"><input type="checkbox" checked={grid.tiles} onChange={(e) => setGrid({ ...grid, tiles: e.target.checked })} /> 8 × 8 tiles</label>
        {doc.kind === 'sprite' && <label className="note" title="The frames before and after it, faintly"><input type="checkbox" checked={onionOn} onChange={(e) => setOnionOn(e.target.checked)} /> onion skin</label>}
        {strips.length > 0 && (
          <label className="note">shown in <select value={shownIn} onChange={(e) => setShownIn(e.target.value)}>
            <option value="">its own colours</option>
            {strips.map((p) => <option key={p.path} value={p.path}>{baseName(p.path).replace(/\.png$/i, '')}</option>)}
          </select></label>
        )}
      </div>
      {pixels.changedOnDisk && <div className="notice">{doc.path} was changed on disk. <button onClick={pixels.reload}>Take the disk’s</button> or save to keep yours.</div>}
      <div className="pixel-work">
        <div className="pixel-stage">
          <canvas
            ref={canvas}
            className="pixel-canvas"
            onPointerDown={down}
            onPointerMove={move}
            onPointerUp={up}
            onPointerCancel={up}
            onContextMenu={(e) => e.preventDefault()}
          />
          {doc.kind === 'sprite' && (
            <div className="pixel-frames">
              {Array.from({ length: count }, (_, f) => {
                const order = anim?.frames.flatMap((x, i) => (x === f ? [i + 1] : [])) ?? [];
                const where = order.length ? `, ${order.map((n) => `the ${n}. of ${anim?.name}`).join(' and ')}` : '';
                return (
                  <button
                    key={f}
                    className={`pixel-frame${f === frame ? ' on' : ''}${order.length ? ' in-anim' : ''}${dragFrame !== null && dragFrame !== f ? ' drop' : ''}`}
                    onClick={() => setFrame(f)}
                    title={`frame ${f}${where}; drag it to move it`}
                    draggable
                    onDragStart={(e) => { e.dataTransfer.setData('text/plain', String(f)); setDragFrame(f); }}
                    onDragEnd={() => setDragFrame(null)}
                    onDragOver={(e) => e.preventDefault()}
                    onDrop={(e) => { e.preventDefault(); const from = Number(e.dataTransfer.getData('text/plain')); setDragFrame(null); moveTo(from, f); }}
                  >
                    <Thumb doc={shown} frame={f} colours={colours} zoom={Math.max(1, Math.floor(32 / doc.size))} />
                    <span>{f}</span>
                  </button>
                );
              })}
              <button className="pixel-frame add" onClick={() => pixels.change(addRow(doc))} title="Another row of frames">+ row</button>
            </div>
          )}
          {doc.kind === 'sprite' && (
            <div className="toolbar pixel-frame-tools">
              <span className="note">frame {frame}</span>
              <button onClick={() => moveTo(frame, frame - 1)} disabled={frame === 0} title="Moves this frame one place back; the animations follow it">◀ move</button>
              <button onClick={() => moveTo(frame, frame + 1)} disabled={frame >= count - 1} title="Moves this frame one place on; the animations follow it">move ▶</button>
              <button onClick={removeThis} title="Takes this frame away: the frames after it move one place back, the animations follow them">remove frame</button>
            </div>
          )}
        </div>
        <div className="map-side pixel-side">
          <div className="sidebar-title">Colours</div>
          <div className="pixel-swatches">
            {doc.palette.map((c, i) => (
              <button
                key={i}
                className={`pixel-swatch${i === colour[0] ? ' a' : ''}${i === colour[1] ? ' b' : ''}`}
                style={{ background: (doc.kind === 'sprite' && i === 0) || (doc.alpha[i] ?? 255) === 0 ? undefined : hex(colours[i] ?? c) }}
                onClick={() => setColour(([, b]) => [i, b])}
                onContextMenu={(e) => { e.preventDefault(); setColour(([x]) => [x, i]); }}
                title={`colour ${i}${doc.kind === 'sprite' && i === 0 ? ', transparent' : ''}: left button first, right button second`}
              >{i === 0 && doc.kind === 'sprite' ? '0' : ''}</button>
            ))}
          </div>
          <div className="pixel-colour">
            <span className="note pixel-colour-name">colour {a}{doc.kind === 'sprite' && a === 0 ? ' (transparent)' : ''}{strip ? `, shown in ${baseName(shownIn).replace(/\.png$/i, '')}’s` : ''}</span>
            {['R', 'G', 'B'].map((n, k) => (
              <label key={n} title="0 to 31, as the SNES has it">{n} <input type="number" min={0} max={31} value={toSnes(rgb[k])} onChange={(e) => setChannel(k, Number(e.target.value))} /></label>
            ))}
            <span className="note">{hex(rgb)}</span>
          </div>
          <div className="toolbar">
            <button disabled={doc.palette.length >= most} onClick={() => setPalette([...doc.palette, [0, 0, 0]], doc.kind === 'picture' ? [...doc.alpha, 255] : doc.alpha)} title={doc.kind === 'sprite' ? 'Sprites have 16 colours at most' : ''}>+ colour</button>
            <button disabled={doc.palette.length <= 1 || doc.layers.some((l) => l.pixels.includes(doc.palette.length - 1))} onClick={() => setPalette(doc.palette.slice(0, -1), doc.alpha.slice(0, doc.palette.length - 1))} title="Takes the last colour away, when no pixel has it">− colour</button>
          </div>

          {doc.kind === 'sprite' && <>
            <div className="sidebar-title">Layers</div>
            <ul className="pixel-layers">
              {doc.layers.map((l, i) => ({ l, i })).reverse().map(({ l, i }) => (
                <li key={l.png} className={i === current ? 'selected' : ''} onClick={() => setLayer(i)}>
                  <input type="checkbox" checked={l.shown} title="Shown" onClick={(e) => e.stopPropagation()} onChange={(e) => setLayers(doc.layers.map((x, j) => (j === i ? { ...x, shown: e.target.checked } : x)))} />
                  <span className="grow" title={l.png}>{l.name}</span>
                  <button onClick={(e) => { e.stopPropagation(); moveLayer(i, 1); }} disabled={i === doc.layers.length - 1} title="Up">↑</button>
                  <button onClick={(e) => { e.stopPropagation(); moveLayer(i, -1); }} disabled={i === 0} title="Down">↓</button>
                  <button
                    onClick={(e) => { e.stopPropagation(); if (window.confirm(`Take the layer ${l.name} away? Its PNG, ${l.png}, stays on disk.`)) { setLayers(doc.layers.filter((_, j) => j !== i)); setLayer(Math.max(0, i - 1)); } }}
                    disabled={doc.layers.length === 1}
                    title="Take it away"
                  >×</button>
                </li>
              ))}
            </ul>
            <div className="toolbar"><button onClick={newLayer}>+ layer</button></div>

            <div className="sidebar-title">Animations</div>
            <ul className="pixel-anims">
              {doc.animations.map((x) => (
                <li key={x.name} className={x.name === animName ? 'selected' : ''} onClick={() => { setAnimName(x.name); if (x.frames.length) setFrame(x.frames[0]); }}>
                  <span className="grow">{x.name}</span><span className="note">{x.frames.length} {x.frames.length === 1 ? 'frame' : 'frames'}</span>
                </li>
              ))}
            </ul>
            <div className="toolbar"><button onClick={newAnim} title="A new animation, starting with this frame">+ animation</button></div>
            {anim && (
              <div className="pixel-anim">
                <Player doc={shown} anim={anim} colours={colours} />
                <button className="pixel-play" onClick={() => setPlaying((x) => !x)} disabled={anim.frames.length === 0} title="Plays it on the canvas (Enter); a stroke or Esc stops it">{playing ? '■ stop' : '▶ play on the canvas'}</button>
                <div className="pixel-chips">
                  {anim.frames.map((f, i) => (
                    <span key={i} className="pixel-chip">
                      <button className="link" onClick={() => setFrame(f)}>{f}</button>
                      <button className="link" title="Take it out" onClick={() => editAnim((x) => ({ ...x, frames: x.frames.filter((_, j) => j !== i) }))}>×</button>
                    </span>
                  ))}
                  <button onClick={() => editAnim((x) => ({ ...x, frames: [...x.frames, frame] }))} title="Adds the frame drawn now">+ frame {frame}</button>
                </div>
                <label className="note" title="Empty: the actor's frame chooses, not the clock">ticks a frame <input type="number" min={1} max={255} value={anim.time ?? ''} onChange={(e) => editAnim((x) => ({ ...x, time: e.target.value === '' ? null : Math.max(1, Math.min(255, Number(e.target.value))) }))} /></label>
                <div className="toolbar">
                  <button onClick={renameAnim}>Rename</button>
                  <button onClick={() => { if (window.confirm(`Take the animation ${anim.name} away?`)) { setAnims(doc.animations.filter((x) => x.name !== anim.name)); setAnimName(null); } }}>Remove</button>
                </div>
              </div>
            )}
          </>}
        </div>
      </div>
    </div>
  );
}

// --- importing Aseprite's files ---------------------------------------------------------------------------------

/** An Aseprite file: what it holds, the sprite file it becomes, and the button that makes it. */
function AsepriteImport({ path, pixels, api }: { path: string; pixels: Pixels; api: Api }) {
  const [ase, setAse] = useState<AseFile | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  // the size of the game's other sprites, which the build wants of all of them
  const [theirs, setTheirs] = useState<number | null>(null);
  const [size, setSize] = useState<number | null>(null);
  const other = pixels.files?.sprites[0];
  useEffect(() => {
    if (!other) return;
    let live = true;
    api.read(other).then((b) => {
      const s = readSprite(new TextDecoder().decode(b));
      if (live && typeof s !== 'string') setTheirs(s.size);
    }).catch(() => {});
    return () => { live = false; };
  }, [api, other]);
  const [name, setName] = useState(() => baseName(path).replace(/\.(aseprite|ase)$/i, '').replace(/[^A-Za-z0-9_]+/g, '_').replace(/^([0-9])/, 'a_$1'));
  useEffect(() => {
    let live = true;
    api.read(path).then((b) => readAseprite(b)).then((a) => {
      if (live) {
        setAse(a);
        setFailed(null);
      }
    }).catch((e) => { if (live) setFailed((e as Error).message); });
    return () => { live = false; };
  }, [api, path, pixels.asepriteVersion]);
  if (failed) return <div className="empty">{path} cannot be read: {failed}.</div>;
  if (!ase) return <div className="empty">reading…</div>;
  const okName = /^[A-Za-z_][A-Za-z0-9_]*$/.test(name);
  const fits = sizesFor(ase);
  const chosen = size ?? (theirs !== null && fits.includes(theirs) ? theirs : fits[0]);
  const result = okName ? importAseprite(ase, name, newFolder(pixels.files), chosen) : 'the name is no C name: letters a to z, digits and _, not first a digit';
  const taken = typeof result === 'string' ? [] : [result.doc.path, ...result.doc.layers.map((l) => l.png)].filter((p) => p === result.doc.path
    ? pixels.files?.sprites.includes(p) : pixels.files?.pictures.some((x) => x.path === p));
  const mode = ase.depth === 8 ? `indexed, ${ase.palette.length} colours` : ase.depth === 16 ? 'grey' : 'RGBA';
  const images = ase.layers.filter((l) => l.type === 0).length;
  return (
    <div className="pixel-lab">
      <div className="lab-bar">
        <h2>{baseName(path)} <span className="note">Aseprite, {ase.width} x {ase.height}, {mode}, {ase.frames.length} {ase.frames.length === 1 ? 'frame' : 'frames'}, {images} {images === 1 ? 'layer' : 'layers'}, {ase.tags.length} {ase.tags.length === 1 ? 'tag' : 'tags'}</span></h2>
      </div>
      <div className="lab-panel pixel-import">
        <p>It becomes a sprite file: its frames the cells of a sheet, its layers the layers, its tags the animations. The Aseprite file stays as it is.</p>
        <label>Name <input value={name} onChange={(e) => setName(e.target.value.trim())} /></label>
        {fits.length > 0 && (
          <label>Sprites of <select value={chosen} onChange={(e) => setSize(Number(e.target.value))}>
            {fits.map((s) => <option key={s} value={s}>{s} x {s}</option>)}
          </select> pixels{theirs !== null && chosen !== theirs && <span className="bad"> — the game’s other sprites are {theirs} x {theirs}, and the build takes one size</span>}</label>
        )}
        {typeof result === 'string' ? <p className="bad">It cannot become a sprite file: {result}.</p> : <>
          <p className="note">{result.doc.path}, with {result.doc.layers.map((l) => l.png).join(', ')}; sprites of {result.doc.size} x {result.doc.size}, {result.doc.palette.length} colours; the animations {result.doc.animations.map((a) => `${a.name} (${a.frames.join(', ')})`).join(', ')}.</p>
          {result.notes.length > 0 && <ul className="pixel-notes">{result.notes.map((n) => <li key={n}>{n}</li>)}</ul>}
          <div className="pixel-frames">
            {Array.from({ length: ase.frames.length }, (_, f) => (
              <div key={f} className="pixel-frame"><Thumb doc={result.doc} frame={f} colours={result.doc.palette} zoom={Math.max(1, Math.floor(48 / result.doc.size))} /><span>{f}</span></div>
            ))}
          </div>
          {taken.length > 0 && <p className="bad">{taken.join(', ')} {taken.length === 1 ? 'is' : 'are'} there already: choose another name.</p>}
          <div className="toolbar"><button className="primary" disabled={taken.length > 0} onClick={() => void pixels.make(result.doc)}>Make the sprite file</button></div>
        </>}
      </div>
    </div>
  );
}
