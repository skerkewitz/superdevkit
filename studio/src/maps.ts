/**
 * The level files of the Map Lab (`*.map.json`, tools/map_lab.md has the format): reading and writing their
 * text as tools/map_lab.html does, and the edits of the level's cells, without the page around them. How a
 * cell looks is not chosen here: the server answers with the looks of the kit's converter (server/src/maps.rs).
 */

/** A kind of cell, with the keys the editor uses; the others are kept as they are. */
export interface MapKind {
  char: string;
  name: string;
  unique?: boolean;
  [key: string]: unknown;
}

export interface MapLevel {
  name?: string;
  rows: string[];
  values?: Record<string, number>;
  palettes?: Record<string, string>;
  [key: string]: unknown;
}

export interface MapDoc {
  map_lab: number;
  cell: number;
  sheets?: Record<string, string>;
  palettes?: Record<string, string[]>;
  kinds: MapKind[];
  values?: Record<string, [number, number]>;
  levels: MapLevel[];
  [key: string]: unknown;
}

/** The text of a level file as a document; null when it is not one the editor can work on. */
export function readLevelFile(text: string): MapDoc | null {
  let doc: unknown;
  try {
    doc = JSON.parse(text);
  } catch {
    return null;
  }
  if (doc === null || typeof doc !== 'object' || Array.isArray(doc)) return null;
  const d = doc as Partial<MapDoc>;
  const kinds = Array.isArray(d.kinds) && d.kinds.length > 0 && d.kinds.every((k) => k && typeof k === 'object' && typeof k.char === 'string');
  const levels = Array.isArray(d.levels) && d.levels.length > 0
    && d.levels.every((l) => l && typeof l === 'object' && Array.isArray(l.rows) && l.rows.length > 0 && l.rows.every((r) => typeof r === 'string'));
  return kinds && levels && typeof d.cell === 'number' ? (d as MapDoc) : null;
}

/**
 * The text of a document as tools/map_lab.html writes it (write there): JSON indented by 2, with what is short
 * and has no texts in a list on one line (a kind, an object, a list of numbers), and a palette eight colours a
 * line. The document itself is never one line. So a saved change differs from the file only where it changed.
 */
export function writeLevelFile(doc: unknown): string {
  const short = (v: unknown): string | null => {
    if (v === null || typeof v !== 'object') return JSON.stringify(v);
    if (Array.isArray(v)) return v.every((x) => x === null || typeof x === 'number') ? `[${v.map(short).join(', ')}]` : null;
    const entries = Object.entries(v);
    if (!entries.every(([, x]) => short(x) !== null)) return null;
    return entries.length ? `{ ${entries.map(([k, x]) => `${JSON.stringify(k)}: ${short(x)}`).join(', ')} }` : '{}';
  };
  const text = (v: unknown, indent: string): string => {
    const one = indent === '' ? null : short(v);
    if (one !== null && (one.length <= 110 || typeof v !== 'object' || v === null)) return one;
    const inner = `${indent}  `;
    if (Array.isArray(v)) {
      if (v.length && v.every((x) => typeof x === 'string' && /^#[0-9a-f]{6}$/i.test(x))) {
        const lines = [];
        for (let i = 0; i < v.length; i += 8) lines.push(inner + v.slice(i, i + 8).map((x) => JSON.stringify(x)).join(', '));
        return `[\n${lines.join(',\n')}\n${indent}]`;
      }
      return `[\n${v.map((x) => inner + text(x, inner)).join(',\n')}\n${indent}]`;
    }
    const entries = Object.entries(v as object);
    return `{\n${entries.map(([k, x]) => `${inner}${JSON.stringify(k)}: ${text(x, inner)}`).join(',\n')}\n${indent}}`;
  };
  return `${text(doc, '')}\n`;
}

/** A message of the build split into its place and its text: "path, line N: text" or "path: line N: text". */
export function placeOf(message: string): { path: string; line: number; text: string } | null {
  const m = /^(.+?)(?:, |: )line (\d+): ([\s\S]*)$/.exec(message);
  return m ? { path: m[1], line: Number(m[2]), text: m[3] } : null;
}

/** A cell changed by an edit: where, what it was, what it became. */
export interface CellChange {
  x: number;
  y: number;
  from: string;
  to: string;
}

/** The rows of a level as a grid of characters, to edit. */
export function gridOf(rows: string[]): string[][] {
  return rows.map((r) => [...r]);
}

/** Changes cell (x, y) as a part of an edit; a cell the edit has changed before keeps its "from". */
function change(cells: string[][], edit: CellChange[], x: number, y: number, c: string) {
  const from = cells[y]?.[x];
  if (from === undefined || from === c) return;
  edit.push({ x, y, from, to: c });
  cells[y][x] = c;
}

/**
 * Paints cell (x, y) with the character `c` as a part of the stroke `edit`. A unique kind moves there (paint
 * in tools/map_lab.html): the stroke begins anew, so that dragging it leaves no trail, and where it was
 * before the stroke `erase`, the first kind's character, is left.
 */
export function paint(cells: string[][], edit: CellChange[], x: number, y: number, c: string, unique: boolean, erase: string) {
  if (cells[y]?.[x] === undefined) return;
  if (unique) {
    for (const e of edit.splice(0).reverse()) cells[e.y][e.x] = e.from;
    cells.forEach((row, cy) => row.forEach((other, cx) => {
      if (other === c && (cx !== x || cy !== y)) change(cells, edit, cx, cy, erase);
    }));
  }
  change(cells, edit, x, y, c);
}

/** Fills the area of cells like (x, y), joined at their sides, with `c`. */
export function fill(cells: string[][], edit: CellChange[], x: number, y: number, c: string) {
  const from = cells[y]?.[x];
  if (from === undefined || from === c) return;
  const todo: [number, number][] = [[x, y]];
  while (todo.length) {
    const [cx, cy] = todo.pop()!;
    if (cells[cy]?.[cx] !== from) continue;
    change(cells, edit, cx, cy, c);
    todo.push([cx - 1, cy], [cx + 1, cy], [cx, cy - 1], [cx, cy + 1]);
  }
}

/** The cells on the line from a to b, so that a quick stroke has no holes. */
export function lineBetween(a: { x: number; y: number }, b: { x: number; y: number }): { x: number; y: number }[] {
  const n = Math.max(Math.abs(b.x - a.x), Math.abs(b.y - a.y));
  const out = [];
  for (let i = 0; i <= n; i++) out.push({ x: Math.round(a.x + ((b.x - a.x) * i) / (n || 1)), y: Math.round(a.y + ((b.y - a.y) * i) / (n || 1)) });
  return out;
}

/** How many cells of each character a level has. */
export function countKinds(rows: string[]): Map<string, number> {
  const counts = new Map<string, number>();
  for (const r of rows) for (const c of r) counts.set(c, (counts.get(c) ?? 0) + 1);
  return counts;
}

/** A level's name as the list shows it: its own, or "level N". */
export function levelName(doc: MapDoc, i: number): string {
  return doc.levels[i]?.name ?? `level ${i + 1}`;
}

/** The colours of a palette as the page draws them: those of the file's `palettes`, or a sheet's own (null: none). */
export function coloursOf(doc: MapDoc, name: string, own: (sheet: string) => string[] | null): string[] | null {
  return doc.palettes?.[name] ?? own(name);
}

/** The palette a slot (a kind's palette, or its sheet's) has in a level: another, if the level puts one there. */
export function inLevel(doc: MapDoc, level: number, slot: string): string {
  return doc.levels[level]?.palettes?.[slot] ?? slot;
}

// --- the objects of a level (tools/map_lab.md, "A type of object") -----------------------------------------------

/** A picture of the page: a block of a sheet, or `size` blocks wide and high, in another sheet's colours. */
export interface MapPictureRef {
  sheet?: string;
  block?: number;
  size?: [number, number];
  palette?: string;
  gap?: number;
  [key: string]: unknown;
}

/** A type of object: its grid, how many a level has, its fields and its picture. */
export interface ObjectType extends MapPictureRef {
  snap: number | [number, number];
  count?: [number, number];
  line?: boolean;
  /** a field's smallest and largest number, or its choices by name, each perhaps with a picture */
  fields?: Record<string, [number, number] | Record<string, MapPictureRef>>;
  picture?: string;
  repeat?: string;
  carries?: string;
}

/** An object of a level: its type, its place in pixels of the level (a line has no y), its fields. */
export interface MapObject {
  type: string;
  x: number;
  y?: number;
  [field: string]: unknown;
}

export const typesOf = (doc: MapDoc): Record<string, ObjectType> => (doc.objects ?? {}) as Record<string, ObjectType>;
export const objectsOf = (doc: MapDoc, level: number): MapObject[] => (doc.levels[level]?.objects ?? []) as MapObject[];

/** The grid of a type, across and down. */
export function snapOf(t: ObjectType): [number, number] {
  return Array.isArray(t.snap) ? [t.snap[0], t.snap[1]] : [t.snap, t.snap];
}

/** Where an object of type `t` lands for the point (x, y): on its grid, within the level of w x h pixels. */
export function snapped(t: ObjectType, x: number, y: number, w: number, h: number): { x: number; y: number } {
  const [sx, sy] = snapOf(t);
  const to = (v: number, size: number, s: number) => Math.max(0, Math.min(Math.floor((size - 1) / s), Math.round(v / s))) * s;
  return { x: to(x, w, sx), y: to(y, h, sy) };
}

/** A new object at (x, y), with the fields of `like` where they fit, else the first choices and smallest numbers. */
export function newObject(t: ObjectType, type: string, x: number, y: number, like?: MapObject): MapObject {
  const o: MapObject = { type, x };
  if (!t.line) o.y = y;
  for (const [name, f] of Object.entries(t.fields ?? {})) {
    const last = like?.[name];
    if (Array.isArray(f)) o[name] = typeof last === 'number' && last >= f[0] && last <= f[1] ? last : f[0];
    else o[name] = typeof last === 'string' && Object.hasOwn(f, last) ? last : Object.keys(f)[0];
  }
  return o;
}

/** The objects in the order the page keeps them: by their types' order, then from left to right. */
export function sortObjects(doc: MapDoc, objects: MapObject[]): MapObject[] {
  const order = Object.keys(typesOf(doc));
  return objects.sort((a, b) => order.indexOf(a.type) - order.indexOf(b.type) || a.x - b.x);
}

/** The one object of a type that a level has at most once, or none. */
export function onlyOne(doc: MapDoc, objects: MapObject[], type: string): MapObject | undefined {
  return typesOf(doc)[type]?.count?.[1] === 1 ? objects.find((o) => o.type === type) : undefined;
}

/** An object's picture: the one of its choice, or of its type; without a sheet it is drawn as a frame. */
export function pictureOfObject(doc: MapDoc, o: MapObject): MapPictureRef {
  const t = typesOf(doc)[o.type];
  if (!t) return {};
  const f = t.picture ? t.fields?.[t.picture] : undefined;
  const own = f && !Array.isArray(f) ? f[String(o[t.picture!])] : undefined;
  return own?.sheet ? own : t.sheet ? t : own ?? {};
}

export interface Box { x: number; y: number; w: number; h: number }

/**
 * The boxes an object covers, in pixels of the level: the first is the object, the others its repetitions.
 * A picture has its middle in the middle of the cell at the object's place; a line is as high as the level.
 */
export function boxesOf(doc: MapDoc, o: MapObject, height: number): Box[] {
  const t = typesOf(doc)[o.type], c = doc.cell;
  if (!t) return [{ x: o.x, y: o.y ?? 0, w: c, h: c }];
  if (t.line) return [{ x: o.x - 2, y: 0, w: 4, h: height }];
  const pic = pictureOfObject(doc, o), [w, h] = pic.size ?? [1, 1];
  const n = t.repeat ? Math.max(1, Number(o[t.repeat]) || 1) : 1;
  return Array.from({ length: n }, (_, i) => ({
    x: o.x + c / 2 - (w * c) / 2 + i * (pic.gap ?? c), y: (o.y ?? 0) + c / 2 - (h * c) / 2, w: w * c, h: h * c,
  }));
}

/**
 * The object at a point: one that is itself there before one whose repetitions are; of several the chosen one,
 * then the last of the chosen type, then the last.
 */
export function objectAt(doc: MapDoc, objects: MapObject[], x: number, y: number, height: number,
  selected: MapObject | null, type: string | null): MapObject | null {
  const within = (b: Box) => x >= b.x && x < b.x + b.w && y >= b.y && y < b.y + b.h;
  const best = (list: MapObject[]) => list.find((o) => o === selected) ?? [...list].reverse().find((o) => o.type === type) ?? list.at(-1);
  return best(objects.filter((o) => within(boxesOf(doc, o, height)[0])))
    ?? best(objects.filter((o) => boxesOf(doc, o, height).some(within))) ?? null;
}

/** Whether a level has as many objects of a type as the type allows. */
export function countFits(t: ObjectType, n: number): boolean {
  return !t.count || (n >= t.count[0] && n <= t.count[1]);
}

/**
 * The kinds of actor each type of object of a level file spawns (docs/studio-asset-files.md, `spawn`): from the
 * kinds' documents, by the level file's C name in `[levels]`.
 */
export function spawnsOf(kinds: ReadonlyMap<string, unknown>, mapName: string): Map<string, string[]> {
  const out = new Map<string, string[]>();
  for (const [kind, doc] of kinds) {
    const spawn = (doc as { spawn?: Record<string, Record<string, unknown>> })?.spawn?.[mapName];
    if (!spawn || typeof spawn !== 'object') continue;
    for (const type of Object.keys(spawn)) out.set(type, [...(out.get(type) ?? []), kind]);
  }
  return out;
}

// --- the layer behind (tools/map_lab.md, "Layers") ------------------------------------------------------------

export interface BehindPicture {
  from: number;
  sheet: string;
  palette?: string;
  /** a row of blocks a text, the blocks apart by spaces, `m` after one that is mirrored */
  rows: string[];
  [key: string]: unknown;
}

export interface Behind {
  speed: number;
  pictures: BehindPicture[];
  [key: string]: unknown;
}

export const behindOf = (doc: MapDoc): Behind | undefined => doc.behind as Behind | undefined;

/**
 * How far the layer behind lies to the right of the level when the camera is at `left` pixels: it moves at its
 * own speed, as in the game.
 */
export function behindShift(left: number, speed: number): number {
  return Math.round(left) - Math.floor(left * speed);
}

/** The picture behind at column `col` of the layer: the last whose `from`, a cell of the level, is reached. */
export function pictureAt(b: Behind, col: number): number {
  let n = 0;
  b.pictures.forEach((p, i) => { if (p.from <= col / b.speed) n = i; });
  return n;
}

/** The block at (x, y) of a picture behind, which repeats across: its number and whether it is mirrored. */
export function blockAt(p: BehindPicture, x: number, y: number): { block: number; mirrored: boolean } | null {
  const row = p.rows[y]?.split(' ');
  if (!row || x < 0) return null;
  const b = row[x % row.length];
  return { block: parseInt(b, 10) || 0, mirrored: b.endsWith('m') };
}

/** A part of a sheet chosen as a stamp: its corner in blocks, and its size. */
export interface Stamp { x: number; y: number; w: number; h: number }

const wrap = (a: number, n: number) => ((a % n) + n) % n;

/**
 * The block a stamp lays at (x, y) of the layer, for a stroke begun at `from`, so that dragging repeats it; the
 * sheet is `across` blocks wide. Mirrored, the stamp is turned left to right.
 */
export function stamped(stamp: Stamp, mirrored: boolean, across: number, from: { x: number; y: number }, x: number, y: number): string {
  const i = wrap(x - from.x, stamp.w), j = wrap(y - from.y, stamp.h);
  return `${(stamp.y + j) * across + stamp.x + (mirrored ? stamp.w - 1 - i : i)}${mirrored ? 'm' : ''}`;
}

/** Sets the block at (x, y) of picture `n`, where the layer shows that picture. */
export function setBehind(b: Behind, n: number, x: number, y: number, block: string) {
  const p = b.pictures[n];
  if (!p || x < 0 || y < 0 || y >= p.rows.length || pictureAt(b, x) !== n) return;
  const row = p.rows[y].split(' ');
  row[x % row.length] = block;
  p.rows[y] = row.join(' ');
}

/** Fills the area of equal blocks at (x, y) of picture `n`, joined at their sides, with what `block` gives. */
export function fillBehind(b: Behind, n: number, x: number, y: number, block: (x: number, y: number) => string) {
  const p = b.pictures[n], w = p.rows[0].split(' ').length, from = p.rows[y]?.split(' ')[wrap(x, w)];
  if (from === undefined) return;
  const todo: [number, number][] = [[x, y]], done = new Set<number>();
  while (todo.length) {
    const [cx, cy] = todo.pop()!, at = wrap(cx, w) + cy * w;
    if (cy < 0 || cy >= p.rows.length || done.has(at) || p.rows[cy].split(' ')[wrap(cx, w)] !== from) continue;
    done.add(at);
    todo.push([cx - 1, cy], [cx + 1, cy], [cx, cy - 1], [cx, cy + 1]);
  }
  const x0 = x - wrap(x, w);
  for (const at of done) {
    const row = p.rows[Math.floor(at / w)].split(' ');
    row[at % w] = block(x0 + (at % w), Math.floor(at / w));
    p.rows[Math.floor(at / w)] = row.join(' ');
  }
}

/** A picture behind of `w` x `h` blocks, all block 0, or the blocks of `old` where it has them. */
export function resized(old: string[], w: number, h: number): string[] {
  const rows = old.map((r) => r.split(' '));
  return Array.from({ length: h }, (_, y) => Array.from({ length: w }, (_, x) => rows[y]?.[x] ?? '0').join(' '));
}

/** A new layer behind with one picture of `sheet`, a screen wide (256 pixels) and as high as the level. */
export function newBehind(doc: MapDoc, level: number, sheet: string): Behind {
  return { speed: 0.5, pictures: [{ from: 0, sheet, rows: resized([], Math.ceil(256 / doc.cell), doc.levels[level].rows.length) }] };
}
