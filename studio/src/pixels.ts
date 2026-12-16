/**
 * The pixel art editor's model (docs/studio-pixel-editor.md, ADR-6HE1YR61), without the page around it: a
 * picture or a sprite file as layers of colour numbers with one palette, the tools' shapes, the frames of a
 * sheet, and the PNG and JSON the editor writes. A sprite file (`*.sprite.json`) holds its palette, its layers'
 * PNGs and its animations; the build flattens the layers into the sheet.
 */
import { isObject, list, str, writeAsset, type Json, type JsonObject } from './assets';

/** Red, green, blue, 0 to 255. */
export type Rgb = [number, number, number];

export interface Layer {
  name: string;
  /** the PNG of its pixels */
  png: string;
  shown: boolean;
  /** a colour's number a pixel, row by row */
  pixels: Uint8Array;
}

export interface Anim {
  name: string;
  /** cells of the sheet, numbered row by row from 0 */
  frames: number[];
  /** ticks a frame shows; null: the actor's frame, not the clock, chooses it */
  time: number | null;
}

/** What the editor draws on: a picture (one layer, the PNG itself), or a sprite file. */
export interface PixelDoc {
  kind: 'picture' | 'sprite';
  /** the PNG of a picture, the sprite file's JSON */
  path: string;
  width: number;
  height: number;
  palette: Rgb[];
  /** a picture's colours' alpha as its PNG has them (a sprite's colour 0 is transparent, the others opaque) */
  alpha: number[];
  /** the bottom one first */
  layers: Layer[];
  /** a sprite's width and height in pixels: 8, 16, 32 or 64 (a picture: 8, for the tiles' grid) */
  size: number;
  animations: Anim[];
  /** the sprite file as it was read, whose other keys are written back as they are */
  json: JsonObject | null;
}

// --- colours ------------------------------------------------------------------------------------------------

/** A channel as the SNES keeps it, 0 to 31. */
export const toSnes = (c: number): number => c >> 3;
/** A channel of the SNES as 0 to 255, 31 being 255. */
export const fromSnes = (v: number): number => ((v & 31) << 3) | ((v & 31) >> 2);

export function hex(c: Rgb): string {
  return `#${c.map((v) => v.toString(16).padStart(2, '0')).join('')}`;
}

export function parseHex(s: string): Rgb | null {
  const m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(s.trim());
  return m ? [parseInt(m[1], 16), parseInt(m[2], 16), parseInt(m[3], 16)] : null;
}

/** The colours of a new sprite file: 0 transparent, then greys and the colours of a small set of paints. */
export const FIRST_PALETTE: Rgb[] = [
  '#000000', '#181820', '#505060', '#a0a0b0', '#f8f8f8', '#f83838', '#f8a038', '#f8f058',
  '#58d838', '#3890f8', '#8858f8', '#f858c8', '#885030', '#305820', '#203080', '#c0a080',
].map((h) => parseHex(h)!);

// --- reading and writing ------------------------------------------------------------------------------------

export function base64Bytes(b64: string): Uint8Array {
  const s = atob(b64);
  const out = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
  return out;
}

/** A picture as the server gives it (GET /api/map/picture), when it has a palette. */
export interface IndexedPicture {
  width: number;
  height: number;
  palette: [number, number, number, number][];
  pixels: Uint8Array;
}

export function pictureDoc(path: string, p: IndexedPicture): PixelDoc {
  return {
    kind: 'picture', path, width: p.width, height: p.height,
    palette: p.palette.map((c) => [c[0], c[1], c[2]]), alpha: p.palette.map((c) => c[3]),
    layers: [{ name: 'picture', png: path, shown: true, pixels: p.pixels }],
    size: 8, animations: [], json: null,
  };
}

/** A sprite file's JSON: what it says of its layers, before their pixels are read; or why it cannot be drawn. */
export function readSprite(text: string): { json: JsonObject; size: number; palette: Rgb[]; layers: Omit<Layer, 'pixels'>[]; animations: Anim[] } | string {
  let json: Json;
  try {
    json = JSON.parse(text) as Json;
  } catch (e) {
    return `it is no JSON: ${(e as Error).message}`;
  }
  if (!isObject(json)) return 'it is no object { "sprite": 1, ... }';
  const size = typeof json.size === 'number' ? json.size : 0;
  if (![8, 16, 32, 64].includes(size)) return '"size" is 8, 16, 32 or 64';
  const palette: Rgb[] = [];
  for (const c of list(json.palette)) {
    const rgb = typeof c === 'string' ? parseHex(c) : null;
    if (!rgb) return `${JSON.stringify(c)} is no colour "#rrggbb"`;
    palette.push(rgb);
  }
  if (palette.length === 0) return 'it has no "palette"';
  const layers: Omit<Layer, 'pixels'>[] = [];
  for (const l of list(json.layers)) {
    if (!isObject(l) || typeof l.png !== 'string') return 'a layer is { "name": ..., "png": ... }';
    layers.push({ name: str(l.name) || `layer ${layers.length + 1}`, png: l.png, shown: l.shown !== false });
  }
  if (layers.length === 0) return 'it has no "layers"';
  const animations: Anim[] = Object.entries(isObject(json.animations) ? json.animations : {}).map(([name, a]) => ({
    name,
    frames: isObject(a) ? list(a.frames).filter((f): f is number => typeof f === 'number') : [],
    time: isObject(a) && typeof a.time === 'number' ? a.time : null,
  }));
  return { json, size, palette, layers, animations };
}

/** The sprite file's text for the document: its palette, layers and animations, its other keys as they were. */
export function spriteText(doc: PixelDoc): string {
  const json: JsonObject = { ...(doc.json ?? { sprite: 1 }) };
  json.size = doc.size;
  json.palette = doc.palette.map(hex);
  json.layers = doc.layers.map((l): JsonObject => (l.shown ? { name: l.name, png: l.png } : { name: l.name, png: l.png, shown: false }));
  const animations: JsonObject = {};
  for (const a of doc.animations) animations[a.name] = a.time === null ? { frames: a.frames } : { frames: a.frames, time: a.time };
  json.animations = animations;
  // the keys in the order of the format, the others after them
  const order = ['sprite', 'size', 'first', 'palette', 'layers', 'animations'];
  const sorted: JsonObject = {};
  for (const k of order) if (k in json) sorted[k] = json[k];
  for (const [k, v] of Object.entries(json)) if (!(k in sorted)) sorted[k] = v;
  return writeAsset(sorted);
}

const CRC = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();

function crc32(data: Uint8Array): number {
  let c = 0xffffffff;
  for (const b of data) c = CRC[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

async function zlib(data: Uint8Array): Promise<Uint8Array> {
  const stream = new Blob([data.slice()]).stream().pipeThrough(new CompressionStream('deflate'));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

/** An indexed PNG of 8 bits a pixel; `alpha`, if given, the colours' alpha (a tRNS chunk up to the last below 255). */
export async function encodePng(width: number, height: number, palette: Rgb[], pixels: Uint8Array, alpha?: number[]): Promise<Uint8Array> {
  const parts: Uint8Array[] = [new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])];
  const chunk = (type: string, data: Uint8Array) => {
    const out = new Uint8Array(12 + data.length);
    const view = new DataView(out.buffer);
    view.setUint32(0, data.length);
    for (let i = 0; i < 4; i++) out[4 + i] = type.charCodeAt(i);
    out.set(data, 8);
    view.setUint32(8 + data.length, crc32(out.subarray(4, 8 + data.length)));
    parts.push(out);
  };
  const header = new Uint8Array(13);
  new DataView(header.buffer).setUint32(0, width);
  new DataView(header.buffer).setUint32(4, height);
  header.set([8, 3, 0, 0, 0], 8);
  chunk('IHDR', header);
  chunk('PLTE', new Uint8Array(palette.flat()));
  const a = alpha ?? palette.map((_, i) => (i === 0 ? 0 : 255));
  let last = -1;
  a.forEach((v, i) => { if (v !== 255 && i < palette.length) last = i; });
  if (last >= 0) chunk('tRNS', new Uint8Array(a.slice(0, last + 1)));
  const rows = new Uint8Array((width + 1) * height);
  for (let y = 0; y < height; y++) rows.set(pixels.subarray(y * width, (y + 1) * width), y * (width + 1) + 1);
  chunk('IDAT', await zlib(rows));
  chunk('IEND', new Uint8Array(0));
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) { out.set(p, at); at += p.length; }
  return out;
}

// --- the sheet's frames -------------------------------------------------------------------------------------

/** The frames of a sheet: how many across, and in all. */
export function frameCount(doc: PixelDoc): { across: number; count: number } {
  const across = Math.max(1, Math.floor(doc.width / doc.size));
  return { across, count: across * Math.max(0, Math.floor(doc.height / doc.size)) };
}

/** Where a frame's top left pixel is in the sheet. */
export function frameAt(doc: PixelDoc, frame: number): { x: number; y: number } {
  const { across } = frameCount(doc);
  return { x: (frame % across) * doc.size, y: Math.floor(frame / across) * doc.size };
}

/** The part of the sheet the canvas shows: a sprite's frame, or the whole picture. */
export function viewOf(doc: PixelDoc, frame: number): { x: number; y: number; w: number; h: number } {
  if (doc.kind === 'picture') return { x: 0, y: 0, w: doc.width, h: doc.height };
  return { ...frameAt(doc, frame), w: doc.size, h: doc.size };
}

/** The shown layers flattened: the upper over the lower where its pixel is not 0. */
export function flatten(doc: PixelDoc): Uint8Array {
  const out = new Uint8Array(doc.width * doc.height);
  for (const l of doc.layers) {
    if (!l.shown) continue;
    for (let i = 0; i < out.length; i++) if (l.pixels[i] !== 0) out[i] = l.pixels[i];
  }
  return out;
}

/** The sheet with one more row of frames at the bottom, in every layer. */
export function addRow(doc: PixelDoc): PixelDoc {
  const height = doc.height + doc.size;
  return {
    ...doc,
    height,
    layers: doc.layers.map((l) => {
      const p = new Uint8Array(doc.width * height);
      p.set(l.pixels);
      return { ...l, pixels: p };
    }),
  };
}

/** The frames before and after `frame` in an animation that has it, else the cells beside it: the onion skin. */
export function neighbours(doc: PixelDoc, frame: number, anim: Anim | null): number[] {
  const { count } = frameCount(doc);
  if (anim && anim.frames.includes(frame) && anim.frames.length > 1) {
    const i = anim.frames.indexOf(frame);
    const n = anim.frames.length;
    return [...new Set([anim.frames[(i + n - 1) % n], anim.frames[(i + 1) % n]])].filter((f) => f !== frame);
  }
  return [frame - 1, frame + 1].filter((f) => f >= 0 && f < count);
}

// --- the tools ---------------------------------------------------------------------------------------------

export type Point = [number, number];

/** The pixels of a line from one point to another, both ends with it (Bresenham's). */
export function line(x0: number, y0: number, x1: number, y1: number): Point[] {
  const out: Point[] = [];
  const dx = Math.abs(x1 - x0);
  const dy = -Math.abs(y1 - y0);
  const sx = x0 < x1 ? 1 : -1;
  const sy = y0 < y1 ? 1 : -1;
  let err = dx + dy;
  for (;;) {
    out.push([x0, y0]);
    if (x0 === x1 && y0 === y1) break;
    const e2 = 2 * err;
    if (e2 >= dy) { err += dy; x0 += sx; }
    if (e2 <= dx) { err += dx; y0 += sy; }
  }
  return out;
}

/** The outline of the rectangle with these two corners. */
export function rectangle(x0: number, y0: number, x1: number, y1: number): Point[] {
  const [l, r, t, b] = [Math.min(x0, x1), Math.max(x0, x1), Math.min(y0, y1), Math.max(y0, y1)];
  const out: Point[] = [];
  for (let x = l; x <= r; x++) { out.push([x, t]); if (b !== t) out.push([x, b]); }
  for (let y = t + 1; y < b; y++) { out.push([l, y]); if (r !== l) out.push([r, y]); }
  return out;
}

/**
 * A pencil's stroke kept a pixel wide, as Aseprite's pixel-perfect mode: where three pixels in a row make an
 * L, the corner goes. `stroke` grows as the pointer moves; this says which of its pixels to keep.
 */
export function perfect(stroke: Point[]): Point[] {
  const out: Point[] = [];
  for (const p of stroke) {
    if (out.length > 0 && out[out.length - 1][0] === p[0] && out[out.length - 1][1] === p[1]) continue;
    out.push(p);
    while (out.length >= 3) {
      const [a, b, c] = out.slice(-3);
      const corner = (a[0] === b[0] || a[1] === b[1]) && (b[0] === c[0] || b[1] === c[1]) && a[0] !== c[0] && a[1] !== c[1];
      if (!corner) break;
      out.splice(out.length - 2, 1);
    }
  }
  return out;
}

/** Fills the area of one colour that has (x, y), its pixels touching by their sides, inside `bounds`. */
export function fill(pixels: Uint8Array, width: number, x: number, y: number, colour: number, bounds: { x: number; y: number; w: number; h: number }): Uint8Array {
  const out = pixels.slice();
  const inside = (px: number, py: number) => px >= bounds.x && py >= bounds.y && px < bounds.x + bounds.w && py < bounds.y + bounds.h;
  if (!inside(x, y)) return out;
  const from = out[y * width + x];
  if (from === colour) return out;
  const todo: Point[] = [[x, y]];
  while (todo.length) {
    const [px, py] = todo.pop()!;
    if (!inside(px, py) || out[py * width + px] !== from) continue;
    out[py * width + px] = colour;
    todo.push([px + 1, py], [px - 1, py], [px, py + 1], [px, py - 1]);
  }
  return out;
}

/** The layer's pixels with these points in a colour, those outside `bounds` left out. */
export function paint(pixels: Uint8Array, width: number, points: Point[], colour: number, bounds: { x: number; y: number; w: number; h: number }): Uint8Array {
  const out = pixels.slice();
  for (const [x, y] of points) {
    if (x >= bounds.x && y >= bounds.y && x < bounds.x + bounds.w && y < bounds.y + bounds.h) out[y * width + x] = colour;
  }
  return out;
}

/** Whether a colour is used by a pixel of any layer. */
export function used(doc: PixelDoc, colour: number): boolean {
  return doc.layers.some((l) => l.pixels.includes(colour));
}

/** A name for a new layer's PNG: beside the sprite file, `NAME.LAYER.png`, one no other layer has. */
export function layerPng(doc: PixelDoc, layer: string): string {
  const dir = doc.path.includes('/') ? doc.path.slice(0, doc.path.lastIndexOf('/') + 1) : '';
  const base = doc.path.slice(dir.length).replace(/\.sprite\.json$/, '');
  const safe = layer.toLowerCase().replace(/[^a-z0-9_]+/g, '_').replace(/^_+|_+$/g, '') || 'layer';
  let png = `${dir}${base}.${safe}.png`;
  for (let n = 2; doc.layers.some((l) => l.png === png); n++) png = `${dir}${base}.${safe}${n}.png`;
  return png;
}
