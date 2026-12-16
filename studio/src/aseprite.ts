/**
 * Aseprite's files (`.aseprite`, `.ase`) brought into the studio as a sprite file (docs/studio-pixel-editor.md,
 * stage 3; ADR-6HCXJQ9H, ADR-6HE5WV09): the reader of the format (Aseprite's docs/ase-file-specs.md), and the
 * import, which makes its frames the cells of a sheet, its image layers the layers, its tags the animations,
 * and its colours a palette of at most 16, colour 0 the transparent one. Nothing is reduced: a picture of more
 * colours is refused, with what to do in Aseprite.
 */
import type { JsonObject } from './assets';
import { layerPng, type Anim, type PixelDoc, type Rgb } from './pixels';

export interface AseLayer {
  name: string;
  /** 0 an image, 1 a group, 2 a tilemap */
  type: number;
  /** its depth in the tree of groups */
  level: number;
  visible: boolean;
  background: boolean;
  reference: boolean;
  opacity: number;
  blend: number;
}

export interface AseCel {
  layer: number;
  x: number;
  y: number;
  w: number;
  h: number;
  opacity: number;
  z: number;
  /** the pixels in the file's colour depth: a byte (indexed), two (grey, alpha) or four (red, green, blue, alpha) */
  pixels: Uint8Array;
}

export interface AseFile {
  width: number;
  height: number;
  /** bits a pixel: 8 indexed, 16 grey, 32 RGBA */
  depth: number;
  /** the colour that is transparent in an indexed sprite's layers that are not the background */
  transparent: number;
  palette: [number, number, number, number][];
  layers: AseLayer[];
  frames: { duration: number; cels: AseCel[] }[];
  tags: { name: string; from: number; to: number; direction: number }[];
}

async function inflate(data: Uint8Array): Promise<Uint8Array> {
  const stream = new Blob([data.slice()]).stream().pipeThrough(new DecompressionStream('deflate'));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

/** Reads an Aseprite file; throws an Error that says what is wrong with it. */
export async function readAseprite(bytes: Uint8Array): Promise<AseFile> {
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const need = (at: number, n: number) => {
    if (at + n > bytes.length) throw new Error('the file ends too early');
  };
  need(0, 128);
  if (v.getUint16(4, true) !== 0xa5e0) throw new Error('it is no Aseprite file');
  const frameCount = v.getUint16(6, true);
  const width = v.getUint16(8, true);
  const height = v.getUint16(10, true);
  const depth = v.getUint16(12, true);
  if (![8, 16, 32].includes(depth)) throw new Error(`a colour depth of ${depth} bits, which Aseprite does not write`);
  const flags = v.getUint32(14, true);
  const speed = v.getUint16(18, true);
  const transparent = v.getUint8(28);
  const string = (at: number): [string, number] => {
    need(at, 2);
    const n = v.getUint16(at, true);
    need(at + 2, n);
    return [new TextDecoder().decode(bytes.subarray(at + 2, at + 2 + n)), at + 2 + n];
  };
  const file: AseFile = { width, height, depth, transparent, palette: [], layers: [], frames: [], tags: [] };
  const linked: { frame: number; cel: number; from: number }[] = [];
  // the palette of the old chunks, taken when there is no new one
  let oldPalette: [number, number, number, number][] = [];
  const pending: Promise<void>[] = [];
  let at = 128;
  for (let f = 0; f < frameCount; f++) {
    need(at, 16);
    const size = v.getUint32(at, true);
    if (v.getUint16(at + 4, true) !== 0xf1fa) throw new Error(`frame ${f} does not start as a frame does`);
    const old = v.getUint16(at + 6, true);
    const duration = v.getUint16(at + 8, true) || speed;
    const chunks = v.getUint32(at + 12, true) || (old === 0xffff ? 0 : old);
    const frame = { duration, cels: [] as AseCel[] };
    file.frames.push(frame);
    let c = at + 16;
    for (let k = 0; k < chunks; k++) {
      need(c, 6);
      const csize = v.getUint32(c, true);
      const type = v.getUint16(c + 4, true);
      if (csize < 6) throw new Error(`a chunk of frame ${f} is ${csize} bytes`);
      need(c, csize);
      const d = c + 6;
      if (type === 0x2004) {
        const lflags = v.getUint16(d, true);
        const [name] = string(d + 16);
        file.layers.push({
          name, type: v.getUint16(d + 2, true), level: v.getUint16(d + 4, true), visible: (lflags & 1) !== 0,
          background: (lflags & 8) !== 0, reference: (lflags & 64) !== 0,
          opacity: flags & 1 ? v.getUint8(d + 12) : 255, blend: v.getUint16(d + 10, true),
        });
      } else if (type === 0x2005) {
        const layer = v.getUint16(d, true);
        const ctype = v.getUint16(d + 7, true);
        const cel: AseCel = {
          layer, x: v.getInt16(d + 2, true), y: v.getInt16(d + 4, true), opacity: v.getUint8(d + 6),
          z: v.getInt16(d + 9, true), w: 0, h: 0, pixels: new Uint8Array(0),
        };
        const bpp = depth / 8;
        if (ctype === 0 || ctype === 2) {
          cel.w = v.getUint16(d + 16, true);
          cel.h = v.getUint16(d + 18, true);
          const data = bytes.subarray(d + 20, c + csize);
          if (ctype === 0) cel.pixels = data.slice(0, cel.w * cel.h * bpp);
          else pending.push(inflate(data).then((p) => { cel.pixels = p.subarray(0, cel.w * cel.h * bpp); }));
          frame.cels.push(cel);
        } else if (ctype === 1) {
          linked.push({ frame: f, cel: frame.cels.length, from: v.getUint16(d + 16, true) });
          frame.cels.push(cel);
        }
        // a tilemap's cel (3) is left out with its layer
      } else if (type === 0x2019) {
        const total = v.getUint32(d, true);
        const first = v.getUint32(d + 4, true);
        const last = v.getUint32(d + 8, true);
        while (file.palette.length < total) file.palette.push([0, 0, 0, 255]);
        let p = d + 20;
        for (let i = first; i <= last; i++) {
          const eflags = v.getUint16(p, true);
          file.palette[i] = [v.getUint8(p + 2), v.getUint8(p + 3), v.getUint8(p + 4), v.getUint8(p + 5)];
          p += 6;
          if (eflags & 1) p = string(p)[1];
        }
      } else if ((type === 0x0004 || type === 0x0011) && oldPalette.length === 0) {
        const scale = type === 0x0011 ? (x: number) => Math.round((x * 255) / 63) : (x: number) => x;
        const packets = v.getUint16(d, true);
        const old: [number, number, number, number][] = [];
        let p = d + 2;
        let index = 0;
        for (let k2 = 0; k2 < packets; k2++) {
          index += v.getUint8(p);
          const n = v.getUint8(p + 1) || 256;
          p += 2;
          for (let i = 0; i < n; i++, p += 3) old[index++] = [scale(v.getUint8(p)), scale(v.getUint8(p + 1)), scale(v.getUint8(p + 2)), 255];
        }
        oldPalette = Array.from(old, (x) => x ?? [0, 0, 0, 255]);
      } else if (type === 0x2018) {
        const n = v.getUint16(d, true);
        let p = d + 10;
        for (let i = 0; i < n; i++) {
          const from = v.getUint16(p, true);
          const to = v.getUint16(p + 2, true);
          const direction = v.getUint8(p + 4);
          const [name, next] = string(p + 17);
          file.tags.push({ name, from, to, direction });
          p = next;
        }
      }
      c += csize;
    }
    at += size;
  }
  await Promise.all(pending);
  if (file.palette.length === 0) file.palette = oldPalette;
  for (const l of linked) {
    const cel = file.frames[l.frame].cels[l.cel];
    const source = file.frames[l.from]?.cels.find((x) => x.layer === cel.layer && x.pixels.length > 0);
    if (source) Object.assign(cel, { w: source.w, h: source.h, pixels: source.pixels, x: cel.x, y: cel.y });
  }
  for (const fr of file.frames) fr.cels = fr.cels.filter((x) => x.w > 0 && x.h > 0);
  return file;
}

/** A name a C compiler takes, made of a tag's or a layer's. */
export function cName(s: string): string {
  const n = s.trim().replace(/[^A-Za-z0-9_]+/g, '_').replace(/^_+|_+$/g, '');
  return n === '' ? 'anim' : /^[0-9]/.test(n) ? `a_${n}` : n;
}

/** Aseprite's frames of a tag in the order it plays them once. */
function tagFrames(from: number, to: number, direction: number): number[] {
  const up: number[] = [];
  for (let i = from; i <= to; i++) up.push(i);
  const down = [...up].reverse();
  if (direction === 1) return down;
  if (direction === 2) return [...up, ...down.slice(1, -1)];
  if (direction === 3) return [...down, ...up.slice(1, -1)];
  return up;
}

/** Milliseconds as ticks of 1/60 s, 1 to 255. */
export const ticks = (ms: number): number => Math.max(1, Math.min(255, Math.round((ms * 60) / 1000)));

/** The sizes of sprite a frame of the file fits in. */
export function sizesFor(ase: AseFile): number[] {
  return [8, 16, 32, 64].filter((s) => s >= Math.max(ase.width, ase.height));
}

/**
 * The sprite file an Aseprite file becomes, `NAME.sprite.json` in `folder`, its sprites `size` pixels wide and high
 * (the smallest the frames fit in, if not given), with what was left out or changed on the way; or why it cannot
 * become one.
 */
export function importAseprite(ase: AseFile, name: string, folder: string, wanted?: number): { doc: PixelDoc; notes: string[] } | string {
  const notes: string[] = [];
  const fits = sizesFor(ase);
  if (fits.length === 0) return `a frame is ${ase.width} x ${ase.height} pixels, and sprites are 64 x 64 at most`;
  if (wanted !== undefined && !fits.includes(wanted)) return `a frame is ${ase.width} x ${ase.height} pixels, more than sprites of ${wanted} x ${wanted}`;
  const size = wanted ?? fits[0];
  if (ase.width !== size || ase.height !== size) notes.push(`The frames are ${ase.width} x ${ase.height} pixels; they lie at the top left of sprites of ${size} x ${size}.`);
  const across = 128 / size;
  const rows = Math.ceil(ase.frames.length / across);
  const width = 128;
  const height = rows * size;
  if ((width / 8) * (height / 8) > 512) return `${ase.frames.length} frames of ${size} x ${size} pixels are more than the sprites' 512 tiles`;

  // the layers: images, visible when their groups are too
  // the groups above the layer at each depth: whether they are shown, and their names
  const shownTree: boolean[] = [];
  const groups: string[] = [];
  const images: { index: number; layer: AseLayer; shown: boolean; path: string }[] = [];
  ase.layers.forEach((l, index) => {
    const shown = l.visible && (l.level === 0 || shownTree[l.level - 1] !== false);
    shownTree[l.level] = shown;
    shownTree.length = l.level + 1;
    groups[l.level] = l.name.trim();
    groups.length = l.level + 1;
    const path = groups.join('/');
    if (l.type === 2) notes.push(`The tilemap layer ${l.name} is left out.`);
    else if (l.type === 0 && l.reference) notes.push(`The reference layer ${l.name} is left out.`);
    else if (l.type === 0) {
      images.push({ index, layer: l, shown, path });
      if (l.opacity !== 255 || l.blend !== 0) notes.push(`The layer ${l.name} is drawn opaque and over the ones below it, as the SNES draws sprites, not with its opacity and blend mode.`);
    }
  });
  if (images.length === 0) return 'it has no layer of pixels';

  // the colours: a colour's number in the sprite file of each colour of the file (indexed) or each RGB
  const palette: Rgb[] = [[0, 0, 0]];
  let pick: (cel: AseCel, i: number) => number;
  let semi = false;
  let opaqueBackground = false;
  if (ase.depth === 8) {
    const t = ase.transparent;
    const used = new Set<number>();
    for (const fr of ase.frames) {
      for (const cel of fr.cels) {
        const bg = ase.layers[cel.layer]?.background === true;
        for (const p of cel.pixels) {
          if (p !== t || bg) used.add(p);
          if (p === t && bg) opaqueBackground = true;
        }
      }
    }
    used.delete(t);
    const colour = (i: number): Rgb => {
      const c = ase.palette[i] ?? [0, 0, 0, 255];
      return [c[0], c[1], c[2]];
    };
    const map = new Map<number, number>();
    if (ase.palette.length <= 16 && t < ase.palette.length) {
      // the palette as it is, colour 0 and the transparent one changing places
      palette[0] = colour(t);
      for (let i = 0; i < Math.max(ase.palette.length, 1); i++) {
        if (i === t) continue;
        const to = i === 0 ? t : i;
        palette[to] = colour(i);
        map.set(i, to);
      }
      for (let i = 0; i < palette.length; i++) palette[i] ??= [0, 0, 0];
    } else {
      if (used.size > 15) return `it uses ${used.size} colours besides the transparent one, and sprites have 15. In Aseprite, Sprite > Color Mode > Indexed with a palette of 16 colours makes it fit.`;
      palette[0] = colour(t);
      for (const i of [...used].sort((a, b) => a - b)) {
        map.set(i, palette.length);
        palette.push(colour(i));
      }
      if (ase.palette.length > 16) notes.push(`The palette has ${ase.palette.length} colours; the ${used.size} the pixels use are kept.`);
    }
    // colour t is transparent, in the background layer too: a sprite has no other
    pick = (cel, i) => map.get(cel.pixels[i]) ?? 0;
  } else {
    const bpp = ase.depth / 8;
    const rgbOf = (cel: AseCel, i: number): Rgb | null => {
      const p = i * bpp;
      const alpha = bpp === 4 ? cel.pixels[p + 3] : cel.pixels[p + 1];
      if (alpha === 0) return null;
      if (alpha !== 255) semi = true;
      return bpp === 4 ? [cel.pixels[p], cel.pixels[p + 1], cel.pixels[p + 2]] : [cel.pixels[p], cel.pixels[p], cel.pixels[p]];
    };
    const found = new Map<number, Rgb>();
    for (const fr of ase.frames) {
      for (const cel of fr.cels) {
        if (ase.layers[cel.layer]?.type !== 0) continue;
        for (let i = 0; i < cel.w * cel.h; i++) {
          const c = rgbOf(cel, i);
          if (c) found.set((c[0] << 16) | (c[1] << 8) | c[2], c);
        }
      }
    }
    if (found.size > 15) return `it uses ${found.size} colours, and sprites have 15 besides the transparent one. In Aseprite, Sprite > Color Mode > Indexed with a palette of 16 colours makes it fit.`;
    // in the order of the file's palette, where it has them
    const rank = (c: Rgb) => {
      const i = ase.palette.findIndex((p) => p[0] === c[0] && p[1] === c[1] && p[2] === c[2]);
      return i < 0 ? 1e6 : i;
    };
    const sorted = [...found.entries()].sort((a, b) => rank(a[1]) - rank(b[1]));
    const map = new Map<number, number>();
    for (const [key, c] of sorted) {
      map.set(key, palette.length);
      palette.push(c);
    }
    pick = (cel, i) => {
      const c = rgbOf(cel, i);
      return c ? map.get((c[0] << 16) | (c[1] << 8) | c[2]) ?? 0 : 0;
    };
  }
  if (semi) notes.push('Pixels that are partly transparent are opaque: a sprite\'s pixel is its colour or transparent.');
  if (opaqueBackground) notes.push(`The background layer has pixels of colour ${ase.transparent}, which is transparent in sprites.`);
  if (ase.frames.some((fr) => fr.cels.some((x) => x.opacity !== 255))) notes.push('Cels with an opacity of their own are drawn opaque.');
  if (ase.frames.some((fr) => fr.cels.some((x) => x.z !== 0))) notes.push('Cels moved before or behind other layers (their z-index) stay in their own layer.');

  // the layers' pixels, a frame a cell
  const doc: PixelDoc = {
    kind: 'sprite', path: `${folder === '' ? '' : `${folder.replace(/\/$/, '')}/`}${name}.sprite.json`, width, height,
    palette, alpha: [], layers: [], size, animations: [], json: { sprite: 1 } as JsonObject,
  };
  const taken = new Set<string>();
  for (const { index, shown, path } of images) {
    let lname = path.replace(/^\/+|\/+$/g, '') || `layer ${index + 1}`;
    for (let n = 2; taken.has(lname); n++) lname = `${path} ${n}`;
    taken.add(lname);
    const pixels = new Uint8Array(width * height);
    ase.frames.forEach((fr, f) => {
      const ox = (f % across) * size;
      const oy = Math.floor(f / across) * size;
      for (const cel of fr.cels) {
        if (cel.layer !== index) continue;
        for (let y = 0; y < cel.h; y++) {
          for (let x = 0; x < cel.w; x++) {
            const fx = cel.x + x;
            const fy = cel.y + y;
            if (fx < 0 || fy < 0 || fx >= ase.width || fy >= ase.height) continue;
            const c = pick(cel, y * cel.w + x);
            if (c !== 0) pixels[(oy + fy) * width + ox + fx] = c;
          }
        }
      }
    });
    const png = images.length === 1 ? doc.path.replace(/\.sprite\.json$/, '.png') : layerPng(doc, lname);
    doc.layers.push({ name: lname, png, shown, pixels });
  }

  // the tags: the animations, a frame's time the ticks of its milliseconds
  const animations: Anim[] = [];
  const names = new Set<string>();
  const tags = ase.tags.length > 0 ? ase.tags : [{ name, from: 0, to: ase.frames.length - 1, direction: 0 }];
  for (const tag of tags) {
    let n = cName(tag.name);
    for (let k = 2; names.has(n); k++) n = `${cName(tag.name)}_${k}`;
    names.add(n);
    const frames = tagFrames(Math.min(tag.from, ase.frames.length - 1), Math.min(tag.to, ase.frames.length - 1), tag.direction);
    const counts = new Map<number, number>();
    for (const f of new Set(frames)) {
      const t = ticks(ase.frames[f].duration);
      counts.set(t, (counts.get(t) ?? 0) + 1);
    }
    const time = [...counts.entries()].sort((a, b) => b[1] - a[1] || a[0] - b[0])[0]?.[0] ?? 6;
    if (counts.size > 1) notes.push(`The frames of ${n} show for different times; all of them show for ${time} ticks (${Math.round((time * 1000) / 60)} ms) now.`);
    if (n !== tag.name) notes.push(`The tag ${tag.name} is the animation ${n}, a name the C takes.`);
    animations.push({ name: n, frames, time: frames.length > 1 ? time : null });
  }
  doc.animations = animations;
  return { doc, notes };
}
