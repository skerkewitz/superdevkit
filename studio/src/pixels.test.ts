import { readFileSync } from 'node:fs';
import { inflateSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import {
  addRow, encodePng, fill, flatten, frameAt, frameCount, fromSnes, hex, layerPng, line, neighbours, paint, parseHex, perfect,
  readSprite, rectangle, spriteText, toSnes, viewOf, type PixelDoc,
  brush, clearRect, copyPiece, flipPiece, flipRect, moveFrame, rectOf, removeFrame, shade, stamp,
} from './pixels';

const catchme = new URL('../../examples/studio/catchme/assets/', import.meta.url);

function doc(width: number, height: number, layers: number[][], size = 2): PixelDoc {
  return {
    kind: 'sprite', path: 'assets/hero.sprite.json', width, height, palette: [[0, 0, 0], [255, 0, 0], [0, 255, 0]], alpha: [],
    layers: layers.map((p, i) => ({ name: `l${i}`, png: `assets/l${i}.png`, shown: true, pixels: new Uint8Array(p) })),
    size, animations: [], json: null,
  };
}

/** The chunks of a PNG, by type. */
function chunks(png: Uint8Array): Map<string, Uint8Array> {
  const out = new Map<string, Uint8Array>();
  const view = new DataView(png.buffer, png.byteOffset);
  for (let at = 8; at < png.length;) {
    const n = view.getUint32(at);
    out.set(String.fromCharCode(...png.subarray(at + 4, at + 8)), png.subarray(at + 8, at + 8 + n));
    at += 12 + n;
  }
  return out;
}

describe('colours', () => {
  it('keeps the SNES’s five bits a channel', () => {
    expect([0, 7, 8, 255].map(toSnes)).toEqual([0, 0, 1, 31]);
    expect([0, 1, 31].map(fromSnes)).toEqual([0, 8, 255]);
    for (let v = 0; v < 32; v++) expect(toSnes(fromSnes(v))).toBe(v);
    expect(hex([248, 8, 255])).toBe('#f808ff');
    expect(parseHex('#F808ff')).toEqual([248, 8, 255]);
    expect(parseHex('red')).toBeNull();
  });
});

describe('the tools', () => {
  it('draws lines and rectangles', () => {
    expect(line(0, 0, 3, 1)).toEqual([[0, 0], [1, 0], [2, 1], [3, 1]]);
    expect(line(2, 2, 2, 2)).toEqual([[2, 2]]);
    expect(rectangle(0, 0, 2, 1).sort()).toEqual([[0, 0], [0, 1], [1, 0], [1, 1], [2, 0], [2, 1]].sort());
    expect(rectangle(1, 1, 1, 3)).toHaveLength(3);
  });

  it('keeps a stroke a pixel wide', () => {
    // a stroke that goes right, then down: the corner between goes
    expect(perfect([[0, 0], [1, 0], [1, 1], [2, 1], [2, 2]])).toEqual([[0, 0], [1, 1], [2, 2]]);
    // a straight line and a repeated point stay as they are
    expect(perfect([[0, 0], [1, 0], [1, 0], [2, 0]])).toEqual([[0, 0], [1, 0], [2, 0]]);
  });

  it('fills an area inside its frame', () => {
    const px = new Uint8Array([0, 0, 1, 0, 0, 1, 1, 0, 0, 0, 0, 0]); // 4 x 3
    expect([...fill(px, 4, 0, 0, 2, { x: 0, y: 0, w: 4, h: 3 })]).toEqual([2, 2, 1, 2, 2, 1, 1, 2, 2, 2, 2, 2]);
    expect([...fill(px, 4, 0, 0, 2, { x: 0, y: 0, w: 2, h: 2 })]).toEqual([2, 2, 1, 0, 2, 1, 1, 0, 0, 0, 0, 0]);
    expect([...paint(px, 4, [[3, 0], [9, 9]], 2, { x: 2, y: 0, w: 2, h: 3 })]).toEqual([0, 0, 1, 2, 0, 1, 1, 0, 0, 0, 0, 0]);
  });
});

describe('the sheet', () => {
  it('flattens the shown layers, the upper over the lower', () => {
    const d = doc(2, 1, [[1, 1], [2, 0], [2, 2]]);
    d.layers[2].shown = false;
    expect([...flatten(d)]).toEqual([2, 1]);
  });

  it('has frames row by row, an onion skin and rows to add', () => {
    const d = doc(4, 4, [Array(16).fill(0)]);
    expect(frameCount(d)).toEqual({ across: 2, count: 4 });
    expect(frameAt(d, 3)).toEqual({ x: 2, y: 2 });
    expect(viewOf(d, 1)).toEqual({ x: 2, y: 0, w: 2, h: 2 });
    expect(neighbours(d, 0, null)).toEqual([1]);
    expect(neighbours(d, 2, { name: 'a', frames: [0, 2, 3], time: 8 })).toEqual([0, 3]);
    expect(neighbours(d, 0, { name: 'a', frames: [0, 2], time: 8 })).toEqual([2]);
    const more = addRow(d);
    expect([more.height, more.layers[0].pixels.length, frameCount(more).count]).toEqual([6, 24, 6]);
    expect(layerPng(d, 'Shadow 2')).toBe('assets/hero.shadow_2.png');
  });

  it('writes an indexed PNG with colour 0 transparent', async () => {
    const png = await encodePng(3, 2, [[0, 0, 0], [248, 8, 16]], new Uint8Array([0, 1, 1, 1, 0, 0]));
    const c = chunks(png);
    expect([...c.get('IHDR')!]).toEqual([0, 0, 0, 3, 0, 0, 0, 2, 8, 3, 0, 0, 0]);
    expect([...c.get('PLTE')!]).toEqual([0, 0, 0, 248, 8, 16]);
    expect([...c.get('tRNS')!]).toEqual([0]);
    expect([...inflateSync(c.get('IDAT')!)]).toEqual([0, 0, 1, 1, 0, 1, 0, 0]);
    // a picture whose colours are all opaque has no tRNS
    expect(chunks(await encodePng(1, 1, [[0, 0, 0]], new Uint8Array([0]), [255])).has('tRNS')).toBe(false);
  });
});

describe('sprite files', () => {
  it('reads CatchMe’s and writes it back as it is', () => {
    const text = readFileSync(new URL('sprites.sprite.json', catchme), 'utf8');
    const s = readSprite(text);
    if (typeof s === 'string') throw new Error(s);
    expect(s.size).toBe(16);
    expect(s.palette).toHaveLength(16);
    expect(s.layers).toEqual([{ name: 'art', png: 'assets/sprites.png', shown: true }]);
    expect(s.animations.find((a) => a.name === 'cheese')).toEqual({ name: 'cheese', frames: [22], time: null });
    const d: PixelDoc = {
      kind: 'sprite', path: 'assets/sprites.sprite.json', width: 128, height: 48, palette: s.palette, alpha: [],
      layers: s.layers.map((l) => ({ ...l, pixels: new Uint8Array(0) })), size: s.size, animations: s.animations, json: s.json,
    };
    expect(spriteText(d)).toBe(text);
    d.layers[0].shown = false;
    expect(spriteText(d)).toContain('"layers": [{ "name": "art", "png": "assets/sprites.png", "shown": false }]');
  });

  it('says why it cannot draw one', () => {
    expect(readSprite('{')).toMatch(/^it is no JSON/);
    expect(readSprite('{ "sprite": 1, "size": 12 }')).toBe('"size" is 8, 16, 32 or 64');
    expect(readSprite('{ "sprite": 1, "size": 16, "palette": ["red"] }')).toBe('"red" is no colour "#rrggbb"');
    expect(readSprite('{ "sprite": 1, "size": 16, "palette": ["#000000"], "layers": [] }')).toBe('it has no "layers"');
  });
});

describe('stage 4: selections, flips, shading, brushes, frames', () => {
  const all = { x: 0, y: 0, w: 4, h: 2 };

  it('makes a selection of two corners, cut to the frame', () => {
    expect(rectOf([3, 1], [1, 0], all)).toEqual({ x: 1, y: 0, w: 3, h: 2 });
    expect(rectOf([-2, -2], [9, 0], all)).toEqual({ x: 0, y: 0, w: 4, h: 1 });
    expect(rectOf([5, 5], [6, 6], all)).toBeNull();
  });

  it('copies, clears and puts down pieces, colour 0 clear in a sprite', () => {
    const px = Uint8Array.from([1, 2, 0, 0, 0, 1, 0, 0]);
    const piece = copyPiece(px, 4, { x: 0, y: 0, w: 2, h: 2 });
    expect([...piece.pixels]).toEqual([1, 2, 0, 1]);
    expect([...clearRect(px, 4, { x: 0, y: 0, w: 2, h: 1 })]).toEqual([0, 0, 0, 0, 0, 1, 0, 0]);
    const under = Uint8Array.from([2, 2, 2, 2, 2, 2, 2, 2]);
    // moved one to the right and one down: the rest cut off at the frame
    expect([...stamp(under, 4, piece, 3, 1, all, true)]).toEqual([2, 2, 2, 2, 2, 2, 2, 1]);
    expect([...stamp(under, 4, piece, 2, 0, all, true)]).toEqual([2, 2, 1, 2, 2, 2, 2, 1]);
    expect([...stamp(under, 4, piece, 2, 0, all, false)]).toEqual([2, 2, 1, 2, 2, 2, 0, 1]);
  });

  it('flips a piece and a rectangle in place', () => {
    const p = { w: 3, h: 2, pixels: Uint8Array.from([1, 2, 3, 4, 5, 6]) };
    expect([...flipPiece(p, 'h').pixels]).toEqual([3, 2, 1, 6, 5, 4]);
    expect([...flipPiece(p, 'v').pixels]).toEqual([4, 5, 6, 1, 2, 3]);
    const px = Uint8Array.from([1, 2, 3, 9, 4, 5, 6, 9]);
    expect([...flipRect(px, 4, { x: 0, y: 0, w: 3, h: 2 }, 'h')]).toEqual([3, 2, 1, 9, 6, 5, 4, 9]);
  });

  it('paints with a square brush', () => {
    expect(brush([[5, 5]], 1)).toEqual([[5, 5]]);
    expect(brush([[5, 5]], 2)).toEqual([[5, 5], [6, 5], [5, 6], [6, 6]]);
    expect(brush([[5, 5]], 3).length).toBe(9);
    expect(brush([[5, 5], [6, 5]], 2).length).toBe(6);
  });

  it('shades along the ramp of the two colours, each pixel once a stroke', () => {
    const px = Uint8Array.from([2, 3, 4, 7]);
    const b = { x: 0, y: 0, w: 4, h: 1 };
    const pts: [number, number][] = [[0, 0], [1, 0], [2, 0], [3, 0], [0, 0]];
    expect([...shade(px, 4, pts, 2, 4, 1, b)]).toEqual([3, 4, 4, 7]);
    expect([...shade(px, 4, pts, 2, 4, -1, b)]).toEqual([2, 2, 3, 7]);
    // the ramp the other way round: towards 2
    expect([...shade(px, 4, pts, 4, 2, 1, b)]).toEqual([2, 2, 3, 7]);
  });

  it('moves and removes frames in every layer, the animations following', () => {
    // a sheet of four frames of 1 x 1 in two layers
    const d = { ...doc(4, 1, [[1, 2, 3, 4], [5, 6, 7, 8]], 1), animations: [{ name: 'walk', frames: [0, 1, 3], time: 8 }, { name: 'stand', frames: [3], time: null }] };
    const moved = moveFrame(d, 3, 1);
    expect(moved.layers.map((l) => [...l.pixels])).toEqual([[1, 4, 2, 3], [5, 8, 6, 7]]);
    expect(moved.animations.map((a) => a.frames)).toEqual([[0, 2, 1], [1]]);
    const back = moveFrame(d, 0, 2);
    expect([...back.layers[0].pixels]).toEqual([2, 3, 1, 4]);
    expect(back.animations[0].frames).toEqual([2, 0, 3]);
    const removed = removeFrame(d, 1);
    expect(removed.layers.map((l) => [...l.pixels])).toEqual([[1, 3, 4, 0], [5, 7, 8, 0]]);
    expect(removed.animations.map((a) => a.frames)).toEqual([[0, 2], [2]]);
    expect(moveFrame(d, 1, 1)).toBe(d);
  });
});
