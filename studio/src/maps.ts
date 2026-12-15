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
