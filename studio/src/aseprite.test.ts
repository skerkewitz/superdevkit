import { deflateSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { cName, importAseprite, readAseprite, sizesFor, ticks } from './aseprite';

/** A little writer of Aseprite's format (its docs/ase-file-specs.md), for files the tests need. */
class Bytes {
  parts: number[] = [];
  byte(...b: number[]) { this.parts.push(...b.map((x) => x & 255)); return this; }
  word(n: number) { return this.byte(n, n >> 8); }
  dword(n: number) { return this.byte(n, n >> 8, n >> 16, n >> 24); }
  string(s: string) { const b = new TextEncoder().encode(s); this.word(b.length); return this.byte(...b); }
  zeros(n: number) { return this.byte(...new Array(n).fill(0)); }
  get length() { return this.parts.length; }
}

type Chunk = { type: number; data: Bytes };
const layer = (name: string, o: { type?: number; level?: number; visible?: boolean; opacity?: number } = {}): Chunk => ({
  type: 0x2004,
  data: new Bytes().word((o.visible ?? true) ? 3 : 2).word(o.type ?? 0).word(o.level ?? 0).word(0).word(0).word(0).byte(o.opacity ?? 255).zeros(3).string(name),
});
/** A cel, compressed unless `raw`. */
const cel = (l: number, x: number, y: number, w: number, h: number, pixels: number[], raw = false): Chunk => {
  const d = new Bytes().word(l).word(x).word(y).byte(255).word(raw ? 0 : 2).word(0).zeros(5).word(w).word(h);
  d.byte(...(raw ? pixels : [...deflateSync(Uint8Array.from(pixels))]));
  return { type: 0x2005, data: d };
};
const linked = (l: number, frame: number): Chunk => ({ type: 0x2005, data: new Bytes().word(l).word(0).word(0).byte(255).word(1).word(0).zeros(5).word(frame) });
const palette = (colours: [number, number, number][]): Chunk => {
  const d = new Bytes().dword(colours.length).dword(0).dword(colours.length - 1).zeros(8);
  for (const c of colours) d.word(0).byte(c[0], c[1], c[2], 255);
  return { type: 0x2019, data: d };
};
const oldPalette = (colours: [number, number, number][]): Chunk => {
  const d = new Bytes().word(1).byte(0, colours.length);
  for (const c of colours) d.byte(...c);
  return { type: 0x0004, data: d };
};
const tags = (list: [string, number, number, number][]): Chunk => {
  const d = new Bytes().word(list.length).zeros(8);
  for (const [name, from, to, dir] of list) d.word(from).word(to).byte(dir).word(0).zeros(6).zeros(3).byte(0).string(name);
  return { type: 0x2018, data: d };
};

function file(o: { width: number; height: number; depth?: number; transparent?: number; frames: { ms?: number; chunks: Chunk[] }[] }): Uint8Array {
  const body = new Bytes();
  for (const f of o.frames) {
    const chunks = new Bytes();
    for (const c of f.chunks) chunks.dword(c.data.length + 6).word(c.type).byte(...c.data.parts);
    body.dword(chunks.length + 16).word(0xf1fa).word(f.chunks.length).word(f.ms ?? 100).zeros(2).dword(f.chunks.length).byte(...chunks.parts);
  }
  const head = new Bytes().dword(128 + body.length).word(0xa5e0).word(o.frames.length).word(o.width).word(o.height).word(o.depth ?? 8)
    .dword(1).word(100).dword(0).dword(0).byte(o.transparent ?? 0).zeros(3).word(0).byte(1, 1).word(0).word(0).word(16).word(16).zeros(84);
  return Uint8Array.from([...head.parts, ...body.parts]);
}

describe('reading Aseprite’s files', () => {
  it('reads layers, cels raw, compressed and linked, palettes and tags', async () => {
    const a = await readAseprite(file({
      width: 4, height: 3, frames: [
        { ms: 100, chunks: [oldPalette([[9, 9, 9]]), layer('body'), layer('group', { type: 1 }), layer('eye', { level: 1, visible: false }), palette([[0, 0, 0], [255, 0, 0], [0, 255, 0]]),
          cel(0, 1, 0, 2, 2, [1, 1, 0, 1], true), cel(2, 0, 2, 1, 1, [2]), tags([['walk', 0, 1, 0]])] },
        { ms: 50, chunks: [linked(0, 0)] },
      ],
    }));
    expect([a.width, a.height, a.depth]).toEqual([4, 3, 8]);
    expect(a.layers.map((l) => [l.name, l.type, l.level, l.visible])).toEqual([['body', 0, 0, true], ['group', 1, 0, true], ['eye', 0, 1, false]]);
    expect(a.palette.map((c) => c.slice(0, 3))).toEqual([[0, 0, 0], [255, 0, 0], [0, 255, 0]]);
    expect(a.frames.map((f) => f.duration)).toEqual([100, 50]);
    expect([...a.frames[0].cels[0].pixels]).toEqual([1, 1, 0, 1]);
    expect([...a.frames[0].cels[1].pixels]).toEqual([2]);
    expect([...a.frames[1].cels[0].pixels]).toEqual([1, 1, 0, 1]);
    expect(a.tags).toEqual([{ name: 'walk', from: 0, to: 1, direction: 0 }]);
    // the old palette when there is no new one
    const old = await readAseprite(file({ width: 1, height: 1, frames: [{ chunks: [oldPalette([[9, 8, 7]]), layer('a')] }] }));
    expect(old.palette).toEqual([[9, 8, 7, 255]]);
  });

  it('says what is wrong with a file', async () => {
    await expect(readAseprite(new Uint8Array(10))).rejects.toThrow('the file ends too early');
    await expect(readAseprite(new Uint8Array(200))).rejects.toThrow('it is no Aseprite file');
  });
});

describe('importing', () => {
  it('makes the frames cells, the layers layers, the tags animations', async () => {
    const pal = palette([[0, 0, 0], [255, 0, 0], [0, 255, 0], [0, 0, 255]]);
    const a = await readAseprite(file({
      width: 16, height: 16, transparent: 3, frames: [
        { ms: 100, chunks: [pal, layer('art'), layer('hat', { opacity: 128 }), cel(0, 2, 1, 2, 1, [1, 3]), cel(1, 0, 0, 1, 1, [0]),
          tags([['walk', 0, 2, 2], ['2 jump!', 1, 1, 0]])] },
        { ms: 100, chunks: [cel(0, -1, 15, 2, 2, [2, 2, 2, 2])] },
        { ms: 150, chunks: [] },
      ],
    }));
    const r = importAseprite(a, 'hero', 'assets');
    if (typeof r === 'string') throw new Error(r);
    const { doc, notes } = r;
    expect([doc.path, doc.size, doc.width, doc.height]).toEqual(['assets/hero.sprite.json', 16, 128, 16]);
    // colour 3 is transparent: it changes place with colour 0
    expect(doc.palette).toEqual([[0, 0, 255], [255, 0, 0], [0, 255, 0], [0, 0, 0]]);
    expect(doc.layers.map((l) => [l.name, l.png])).toEqual([['art', 'assets/hero.art.png'], ['hat', 'assets/hero.hat.png']]);
    const art = doc.layers[0].pixels;
    expect([art[1 * 128 + 2], art[1 * 128 + 3]]).toEqual([1, 0]);
    expect(doc.layers[1].pixels[0]).toBe(3);
    // frame 1 is the second cell; what lies outside the frame is cut off
    expect([art[15 * 128 + 16], art[15 * 128 + 15]]).toEqual([2, 0]);
    expect(doc.animations).toEqual([{ name: 'walk', frames: [0, 1, 2, 1], time: 6 }, { name: 'a_2_jump', frames: [1], time: null }]);
    expect(notes.join(' ')).toContain('The layer hat is drawn opaque');
    expect(notes.join(' ')).toContain('all of them show for 6 ticks');
  });

  it('keeps an indexed palette whose transparent colour lies past its end in 16 colours', async () => {
    const pal = palette(Array.from({ length: 16 }, (_, i) => [i * 16, 0, 0] as [number, number, number]));
    const a = await readAseprite(file({ width: 2, height: 1, transparent: 20, frames: [{ chunks: [pal, layer('a'), cel(0, 0, 0, 2, 1, [0, 15])] }] }));
    const r = importAseprite(a, 'x', '');
    if (typeof r === 'string') throw new Error(r);
    expect(r.doc.palette).toEqual([[0, 0, 0], [0, 0, 0], [240, 0, 0]]);
    expect([...r.doc.layers[0].pixels.subarray(0, 2)]).toEqual([1, 2]);
  });

  it('keeps the colours an RGBA file uses, in its palette’s order', async () => {
    const px = (...c: number[][]) => c.flat();
    const a = await readAseprite(file({
      width: 2, height: 1, depth: 32, frames: [{ chunks: [palette([[0, 0, 0], [10, 20, 30], [40, 50, 60]]), layer('a'), cel(0, 0, 0, 2, 1, px([40, 50, 60, 255], [10, 20, 30, 128]))] }],
    }));
    const r = importAseprite(a, 'dot', '');
    if (typeof r === 'string') throw new Error(r);
    expect(r.doc.palette).toEqual([[0, 0, 0], [10, 20, 30], [40, 50, 60]]);
    expect([...r.doc.layers[0].pixels.subarray(0, 2)]).toEqual([2, 1]);
    expect(r.doc.layers[0].png).toBe('dot.png');
    expect(r.doc.animations).toEqual([{ name: 'dot', frames: [0], time: null }]);
    expect(r.notes.join(' ')).toContain('partly transparent');
  });

  it('refuses what a sprite cannot be', async () => {
    const many = Array.from({ length: 17 }, (_, i) => [i * 10, 0, 0, 255]).flat();
    const rgba = await readAseprite(file({ width: 17, height: 1, depth: 32, frames: [{ chunks: [layer('a'), cel(0, 0, 0, 17, 1, many)] }] }));
    expect(importAseprite(rgba, 'x', '')).toMatch(/^it uses 17 colours, and sprites have 15 besides the transparent one/);
    const big = await readAseprite(file({ width: 65, height: 8, frames: [{ chunks: [layer('a')] }] }));
    expect(importAseprite(big, 'x', '')).toBe('a frame is 65 x 8 pixels, and sprites are 64 x 64 at most');
    expect(importAseprite(big, 'x', '', 16)).toBe('a frame is 65 x 8 pixels, and sprites are 64 x 64 at most');
    const small = await readAseprite(file({ width: 12, height: 8, frames: [{ chunks: [layer('a')] }] }));
    expect(sizesFor(small)).toEqual([16, 32, 64]);
    expect(importAseprite(small, 'x', '', 8)).toBe('a frame is 12 x 8 pixels, more than sprites of 8 x 8');
    const in32 = importAseprite(small, 'x', '', 32);
    expect(typeof in32 === 'string' ? in32 : [in32.doc.size, in32.doc.height]).toEqual([32, 32]);
    const tiles = await readAseprite(file({ width: 8, height: 8, frames: [{ chunks: [layer('t', { type: 2 })] }] }));
    expect(importAseprite(tiles, 'x', '')).toBe('it has no layer of pixels');
  });

  it('makes C names and ticks', () => {
    expect([cName('Walk Left'), cName('2x'), cName('!!')]).toEqual(['Walk_Left', 'a_2x', 'anim']);
    expect([ticks(100), ticks(16), ticks(1), ticks(10000)]).toEqual([6, 1, 1, 255]);
  });
});
