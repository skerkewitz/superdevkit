/**
 * The edits of the Maps view's fourth stage (ADR-6HBMHPER) on a level file's document, without the page around
 * them: the kinds and how they are drawn (rules of auto-tiling, 16 edges), the types of object and their fields,
 * the pictures, the palettes, the levels and the numbers every level has. They change the document they are
 * given, as `Maps.edit` hands it out, and return a message when a change is not possible. The format is
 * tools/map_lab.md's; the server stays the judge of the whole file.
 */
import type { Behind, MapDoc, MapKind, MapObject, MapPictureRef, ObjectType } from './maps';

/** `base`, or `base 2`, `base 3`... when it is taken. */
export function freeName(base: string, taken: readonly string[]): string {
  let n = base, i = 2;
  while (taken.includes(n)) n = `${base} ${i++}`;
  return n;
}

/** `obj` with the key `from` called `to`, in the same place. */
export function renameKey(obj: Record<string, unknown>, from: string, to: string) {
  const all = Object.entries(obj);
  for (const [k] of all) delete obj[k];
  for (const [k, v] of all) obj[k === from ? to : k] = v;
}

// --- kinds of cell --------------------------------------------------------------------------------------------

/** The keys of a kind the editor knows; the others are the game's own, such as `solid`. */
export const KIND_KEYS = ['char', 'name', 'sheet', 'tiles', 'edges', 'blocks', 'auto', 'joins', 'unique', 'palette'];

/** A rule of auto-tiling: the pattern of the cell and its eight neighbours, its blocks, its mirroring. */
export interface Rule {
  around: string;
  blocks: number[];
  mirror?: string;
}

/** How a kind is drawn. */
export type Drawing = 'nothing' | 'block' | 'three' | 'tiles' | 'edges' | 'rules';

export function drawingOf(k: MapKind): Drawing {
  if (Array.isArray(k.auto)) return 'rules';
  if (typeof k.edges === 'number') return 'edges';
  if (Array.isArray(k.blocks)) return k.blocks.length === 3 ? 'three' : 'block';
  if (Array.isArray(k.tiles)) return 'tiles';
  return 'nothing';
}

/** Every kind's other keys: the names other kinds join. */
function renameInJoins(doc: MapDoc, from: string, to: string | null) {
  for (const o of doc.kinds) {
    if (!Array.isArray(o.joins)) continue;
    const j = (o.joins as string[]).flatMap((n) => (n === from ? (to === null ? [] : [to]) : [n]));
    if (j.length) o.joins = j; else delete o.joins;
  }
}

export function renameKind(doc: MapDoc, i: number, name: string): string | null {
  const k = doc.kinds[i];
  if (!name) return 'the kind needs a name';
  if (doc.kinds.some((o, n) => n !== i && o.name === name)) return `the name ${name} is taken`;
  renameInJoins(doc, k.name, name);
  k.name = name;
  return null;
}

/** Gives kind i another character, in every level's cells too. */
export function setChar(doc: MapDoc, i: number, c: string): string | null {
  if (!/^[ -~]$/.test(c) || c === '"' || c === '\\') return 'a kind is one character of ASCII, not " or \\';
  if (doc.kinds.some((o, n) => n !== i && o.char === c)) return `the character '${c}' is taken`;
  const old = doc.kinds[i].char;
  doc.kinds[i].char = c;
  for (const l of doc.levels) l.rows = l.rows.map((r) => r.replaceAll(old, c));
  return null;
}

/** Deletes kind i: its cells become the first kind. Returns how many cells there were. */
export function deleteKind(doc: MapDoc, i: number): number {
  if (i === 0 || i >= doc.kinds.length) return 0;
  const k = doc.kinds[i], empty = doc.kinds[0].char;
  let n = 0;
  for (const l of doc.levels) l.rows = l.rows.map((r) => r.replaceAll(k.char, () => { n++; return empty; }));
  doc.kinds.splice(i, 1);
  renameInJoins(doc, k.name, null);
  return n;
}

/** Moves kind i to place `to`. The first kind is what erasing leaves. */
export function moveKind(doc: MapDoc, i: number, to: number) {
  if (to < 0 || to >= doc.kinds.length || i === to) return;
  doc.kinds.splice(to, 0, ...doc.kinds.splice(i, 1));
}

/** A new kind named `name`, drawn with block 0 of `sheet` (or nothing), with the game's own keys of `like`. */
export function newKind(doc: MapDoc, name: string, like: MapKind | undefined, sheet: string | undefined): MapKind {
  const taken = doc.kinds.map((k) => k.char);
  const all = [...`${name}${name.toUpperCase()}${name.toLowerCase()}`, ...Array.from({ length: 94 }, (_, i) => String.fromCharCode(33 + i))];
  const char = all.find((c) => /^[!-~]$/.test(c) && !taken.includes(c) && c !== '"' && c !== '\\') ?? '?';
  const k: MapKind = { char, name };
  if (sheet) {
    k.sheet = sheet;
    k.blocks = [0];
    if (like?.palette && like.sheet === sheet) k.palette = like.palette;
  }
  for (const [key, v] of Object.entries(like ?? {})) if (!KIND_KEYS.includes(key)) k[key] = structuredClone(v);
  return k;
}

const ALL = '??? ?+? ???';

/**
 * The rules that draw kind `k` as it is drawn now, or null when no rules can: a block, a top, a middle and a
 * bottom, or tiles that are one block of the sheet (`tilesAcross` 8 x 8 tiles wide; `cell` pixels a block).
 */
export function asRules(k: MapKind, cell: number, tilesAcross: number): Rule[] | null {
  const one = (b: number): Rule[] => [{ around: ALL, blocks: [b] }];
  const blocks = k.blocks as number[] | undefined;
  if (Array.isArray(blocks)) {
    const [top, middle, bottom] = blocks;
    return blocks.length === 1 ? one(top)
      : [{ around: '?-? ?+? ???', blocks: [top] }, { around: '??? ?+? ?-?', blocks: [bottom] }, { around: ALL, blocks: [middle] }];
  }
  if (typeof k.edges === 'number') return null;
  const tiles = k.tiles as (number | null)[] | undefined;
  if (!Array.isArray(tiles)) return one(0);
  const n = cell / 8, t = tiles[0];
  if (t === null || tilesAcross < n) return null;
  const x = (t % tilesAcross) / n, y = Math.floor(t / tilesAcross) / n, blocksAcross = Math.floor(tilesAcross / n);
  return Number.isInteger(x) && Number.isInteger(y) && x < blocksAcross
    && tiles.every((v, i) => v === t + Math.floor(i / n) * tilesAcross + (i % n)) ? one(y * blocksAcross + x) : null;
}

/** Kind `k` drawn another way: with one block of `sheet`, with rules, with 16 edges from tile `first`, or not at all. */
export function setDrawing(k: MapKind, how: 'nothing' | 'block' | 'rules' | 'edges', sheet: string | undefined, value: number | Rule[]) {
  for (const key of ['tiles', 'edges', 'blocks', 'auto']) delete k[key];
  if (how === 'nothing' || !sheet) {
    delete k.sheet;
    delete k.palette;
    return;
  }
  k.sheet = sheet;
  if (how === 'block') k.blocks = [value as number];
  else if (how === 'edges') k.edges = value as number;
  else k.auto = value as Rule[];
}

/** The three rows of a pattern as nine characters, the cell itself the fifth, and back. */
export const aroundCells = (around: string): string[] => [...around.replaceAll(' ', '')];
export const aroundText = (cells: string[]): string => `${cells.slice(0, 3).join('')} ${cells.slice(3, 6).join('')} ${cells.slice(6).join('')}`;

/** Turns neighbour i of a rule's pattern on, from anything to joins to does not join (`by` 2: backwards). */
export function turnNeighbour(rule: Rule, i: number, by = 1) {
  if (i === 4) return;
  const cells = aroundCells(rule.around);
  cells[i] = '?+-'[('?+-'.indexOf(cells[i]) + by) % 3];
  rule.around = aroundText(cells);
}

/** Lets a rule also fit mirrored along `axis`, or not. */
export function toggleMirror(rule: Rule, axis: 'x' | 'y') {
  const m = ['x', 'y'].filter((o) => (rule.mirror ?? '').includes(o) !== (o === axis)).join('');
  if (m) rule.mirror = m; else delete rule.mirror;
}

/** The blocks of a sheet `cells` large: how many it has. */
export const blockCount = (width: number, height: number, cell: number): number => Math.floor(width / cell) * Math.floor(height / cell);

// --- types of object ------------------------------------------------------------------------------------------

const objectsOfType = (doc: MapDoc, type: string): MapObject[] =>
  doc.levels.flatMap((l) => ((l.objects ?? []) as MapObject[]).filter((o) => o.type === type));
const typesIn = (doc: MapDoc): Record<string, ObjectType> => (doc.objects ?? {}) as Record<string, ObjectType>;

/** A new type of object, on the level's grid, with block 0 of `sheet` as its picture. */
export function newType(doc: MapDoc, name: string, sheet: string | undefined): string | null {
  if (!name) return 'the type needs a name';
  if (Object.hasOwn(typesIn(doc), name)) return `the type ${name} is there already`;
  const t: ObjectType = { snap: doc.cell };
  if (sheet) Object.assign(t, { sheet, block: 0 });
  doc.objects = { ...typesIn(doc), [name]: t };
  return null;
}

export function renameType(doc: MapDoc, from: string, to: string): string | null {
  if (!to) return 'the type needs a name';
  if (to !== from && Object.hasOwn(typesIn(doc), to)) return `the type ${to} is there already`;
  const all = objectsOfType(doc, from);
  renameKey(typesIn(doc), from, to);
  for (const o of all) o.type = to;
  return null;
}

/** Deletes a type with its objects; returns how many objects it had. */
export function deleteType(doc: MapDoc, type: string): number {
  const n = objectsOfType(doc, type).length;
  for (const l of doc.levels) {
    if (!Array.isArray(l.objects)) continue;
    l.objects = (l.objects as MapObject[]).filter((o) => o.type !== type);
    if (!(l.objects as MapObject[]).length) delete l.objects;
  }
  delete typesIn(doc)[type];
  if (!Object.keys(typesIn(doc)).length) delete doc.objects;
  return n;
}

/** The grid of a type, across and down; a line has one. */
export function setSnap(t: ObjectType, across: number, down: number) {
  t.snap = across === down || t.line ? across : [across, down];
}

/** Makes a type a line across the level (its objects lose their y) or a place (they get y 0). */
export function setLine(doc: MapDoc, type: string, line: boolean) {
  const t = typesIn(doc)[type];
  for (const o of objectsOfType(doc, type)) if (line) delete o.y; else o.y ??= 0;
  if (line) {
    t.line = true;
    if (Array.isArray(t.snap)) t.snap = t.snap[0];
  } else delete t.line;
}

/** A new field: a number from 0 to 255, or choices with the first one `none`. Every object gets the first value. */
export function addField(doc: MapDoc, type: string, kind: 'number' | 'choice'): string {
  const t = typesIn(doc)[type];
  const name = freeName(kind, Object.keys(t.fields ?? {}));
  t.fields = { ...t.fields, [name]: kind === 'number' ? [0, 255] : { none: {} } };
  for (const o of objectsOfType(doc, type)) o[name] = kind === 'number' ? 0 : 'none';
  return name;
}

const FIELD_ROLES = ['picture', 'repeat', 'carries'] as const;

export function renameField(doc: MapDoc, type: string, from: string, to: string): string | null {
  const t = typesIn(doc)[type];
  if (!to) return 'the field needs a name';
  if (to === 'type' || to === 'x' || to === 'y') return `${to} is the object's own`;
  if (to !== from && Object.hasOwn(t.fields ?? {}, to)) return `the field ${to} is there already`;
  renameKey(t.fields as Record<string, unknown>, from, to);
  for (const key of FIELD_ROLES) if (t[key] === from) t[key] = to;
  for (const o of objectsOfType(doc, type)) renameKey(o, from, to);
  return null;
}

export function deleteField(doc: MapDoc, type: string, name: string) {
  const t = typesIn(doc)[type];
  delete t.fields?.[name];
  if (t.fields && !Object.keys(t.fields).length) delete t.fields;
  for (const key of FIELD_ROLES) if (t[key] === name) delete t[key];
  for (const o of objectsOfType(doc, type)) delete o[name];
}

/** A number field's smallest or largest; the objects' numbers are kept within. */
export function setRange(doc: MapDoc, type: string, name: string, end: 0 | 1, v: number): string | null {
  const f = typesIn(doc)[type].fields?.[name];
  if (!Array.isArray(f)) return null;
  if (!Number.isInteger(v)) return 'a whole number';
  const next: [number, number] = end === 0 ? [v, Math.max(v, f[1])] : [Math.min(v, f[0]), v];
  f[0] = next[0];
  f[1] = next[1];
  for (const o of objectsOfType(doc, type)) o[name] = Math.max(f[0], Math.min(f[1], Number(o[name]) || 0));
  return null;
}

/** The choices of a field, or null for a number. */
function choicesOf(doc: MapDoc, type: string, field: string): Record<string, MapPictureRef> | null {
  const f = typesIn(doc)[type].fields?.[field];
  return f && !Array.isArray(f) ? f : null;
}

export function addChoice(doc: MapDoc, type: string, field: string): string {
  const f = choicesOf(doc, type, field)!;
  const name = freeName('new', Object.keys(f));
  f[name] = {};
  return name;
}

export function renameChoice(doc: MapDoc, type: string, field: string, from: string, to: string): string | null {
  const f = choicesOf(doc, type, field)!;
  if (!to) return 'the choice needs a name';
  if (to !== from && Object.hasOwn(f, to)) return `the choice ${to} is there already`;
  renameKey(f, from, to);
  for (const o of objectsOfType(doc, type)) if (o[field] === from) o[field] = to;
  return null;
}

/** Deletes a choice; its objects get the first one left. Returns how many objects had it. */
export function deleteChoice(doc: MapDoc, type: string, field: string, name: string): number | string {
  const f = choicesOf(doc, type, field)!;
  if (Object.keys(f).length === 1) return 'a field of choices keeps one';
  delete f[name];
  const first = Object.keys(f)[0];
  let n = 0;
  for (const o of objectsOfType(doc, type)) if (o[field] === name) { o[field] = first; n++; }
  return n;
}

/** The picture of a type or a choice: a block of a sheet, `size` blocks large, or none. */
export function setLook(p: MapPictureRef, sheet: string | null, block = 0, size: [number, number] = [1, 1]) {
  delete p.sheet;
  delete p.block;
  delete p.size;
  if (!sheet) {
    delete p.palette;
    return;
  }
  p.sheet = sheet;
  p.block = block;
  if (size[0] * size[1] > 1) p.size = size;
}

// --- pictures -------------------------------------------------------------------------------------------------

/** What uses a sheet, by name: kinds, types, the layer behind, palettes. */
export function usesOfSheet(doc: MapDoc, name: string): string[] {
  const list = doc.kinds.filter((k) => k.sheet === name).map((k) => k.name);
  for (const [t, o] of Object.entries(typesIn(doc))) {
    const pictures = [o, ...Object.values(o.fields ?? {}).flatMap((f) => (Array.isArray(f) ? [] : Object.values(f)))];
    if (pictures.some((p) => p.sheet === name)) list.push(t);
    else if (pictures.some((p) => p.palette === name)) list.push(`the colours of ${t}`);
  }
  const behind = doc.behind as Behind | undefined;
  if (behind?.pictures.some((p) => p.sheet === name)) list.push('the layer behind');
  if ([...doc.kinds, ...(behind?.pictures ?? [])].some((t) => t.palette === name)
    || doc.levels.some((l) => Object.entries(l.palettes ?? {}).flat().includes(name))) list.push('a palette');
  return list;
}

/**
 * Whether a kind, a type of object or the layer behind takes blocks from the sheet: then its pixels become tiles,
 * and it has to be a multiple of 8 pixels wide and high. A sheet that only gives its colours (a palette strip of
 * 16 x 1) need not be.
 */
export function takesBlocks(doc: MapDoc, name: string): boolean {
  if (doc.kinds.some((k) => k.sheet === name)) return true;
  for (const o of Object.values(typesIn(doc))) {
    const pictures = [o, ...Object.values(o.fields ?? {}).flatMap((f) => (Array.isArray(f) ? [] : Object.values(f)))];
    if (pictures.some((p) => p.sheet === name)) return true;
  }
  return (doc.behind as Behind | undefined)?.pictures.some((p) => p.sheet === name) ?? false;
}

/** Adds the picture at `file` as a sheet, named after it; returns the name. */
export function addSheet(doc: MapDoc, file: string): string {
  const taken = [...Object.keys(doc.sheets ?? {}), ...Object.keys(doc.palettes ?? {})];
  const base = (file.split('/').at(-1) ?? file).replace(/\.png$|\.sprite\.json$/i, '').replace(/_gfx$/, '').replace(/[^A-Za-z0-9_]+/g, '_') || 'picture';
  const name = freeName(base, taken).replace(/ (\d+)$/, '_$1');
  doc.sheets = { ...doc.sheets, [name]: file };
  return name;
}

// --- palettes -------------------------------------------------------------------------------------------------

const hex2 = (n: number) => n.toString(16).padStart(2, '0');
export const hex = (r: number, g: number, b: number): string => `#${hex2(r)}${hex2(g)}${hex2(b)}`;
export const rgbOf = (c: string): [number, number, number] => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16)) as [number, number, number];
/** A channel as the SNES has it: 5 bits. */
export const snes = (v: number): number => Math.max(0, Math.min(255, Math.round(v))) & 0xf8;
export const snesColour = (c: string): string => hex(...rgbOf(c).map(snes) as [number, number, number]);

/** A colour turned by `hue` degrees, its saturation and brightness changed by percent of what they are. */
export function shifted(c: string, hue: number, saturation: number, brightness: number): string {
  const [r, g, b] = rgbOf(c), max = Math.max(r, g, b), d = max - Math.min(r, g, b);
  const h = d === 0 ? 0 : max === r ? (g - b) / d : max === g ? 2 + (b - r) / d : 4 + (r - g) / d;
  const H = ((((h * 60 + hue) % 360) + 360) % 360) / 60, S = max ? Math.min(1, (d / max) * (1 + saturation / 100)) : 0;
  const V = Math.min(255, max * (1 + brightness / 100));
  const [R, G, B] = [5, 3, 1].map((n) => {
    const k = (n + H) % 6;
    return snes(V - V * S * Math.max(0, Math.min(k, 4 - k, 1)));
  });
  return hex(R, G, B);
}

/** The places (kinds, pictures behind) whose palette a level can change: their palette's name, or their sheet's. */
export function slotsOf(doc: MapDoc, hasColours: (name: string) => boolean): string[] {
  const behind = doc.behind as Behind | undefined;
  const slots = [...doc.kinds, ...(behind?.pictures ?? [])].filter((t) => t.sheet)
    .map((t) => (t.palette as string | undefined) ?? (t.sheet as string));
  return [...new Set(slots)].filter(hasColours);
}

/** Puts palette `name` in the place of `slot` in level `level` (its own again when `name` is the slot). */
export function replaceInLevel(doc: MapDoc, level: number, slot: string, name: string) {
  const l = doc.levels[level], all = { ...l.palettes, [slot]: name };
  if (name === slot) delete all[slot];
  if (Object.keys(all).length) l.palettes = all; else delete l.palettes;
}

/** Every place of the document that names a palette gets f(name); undefined takes the name away. */
export function changePaletteNames(doc: MapDoc, f: (name: string) => string | undefined) {
  const behind = doc.behind as Behind | undefined;
  for (const t of [...doc.kinds, ...(behind?.pictures ?? [])]) {
    if (typeof t.palette !== 'string') continue;
    const n = f(t.palette);
    if (n === undefined) delete t.palette; else t.palette = n;
  }
  for (const t of Object.values(typesIn(doc))) {
    for (const p of [t, ...Object.values(t.fields ?? {}).flatMap((x) => (Array.isArray(x) ? [] : Object.values(x)))]) {
      if (typeof p.palette !== 'string') continue;
      const n = f(p.palette);
      if (n === undefined) delete p.palette; else p.palette = n;
    }
  }
  for (const l of doc.levels) {
    if (!l.palettes) continue;
    const all = Object.entries(l.palettes).map(([from, to]) => [f(from), f(to)]).filter(([from, to]) => from !== undefined && to !== undefined);
    if (all.length) l.palettes = Object.fromEntries(all) as Record<string, string>; else delete l.palettes;
  }
}

/** Where a palette is used, in words. */
export function usesOfPalette(doc: MapDoc, name: string): string[] {
  const behind = doc.behind as Behind | undefined;
  return [
    ...doc.kinds.filter((k) => k.palette === name).map((k) => k.name),
    ...(behind?.pictures ?? []).filter((p) => p.palette === name).map((p) => `the picture behind from cell ${p.from}`),
    ...doc.levels.flatMap((l, i) => Object.entries(l.palettes ?? {}).filter(([, to]) => to === name)
      .map(([from]) => `${l.name ?? `level ${i + 1}`}, for ${from}`)),
  ];
}

/** A new palette of the file, a copy of `colours`, named after `from`; returns its name. */
export function copyPalette(doc: MapDoc, from: string, colours: string[]): string {
  const name = freeName(from, [...Object.keys(doc.sheets ?? {}), ...Object.keys(doc.palettes ?? {})]).replace(/ (\d+)$/, '_$1');
  doc.palettes = { ...doc.palettes, [name]: colours.map(snesColour) };
  return name;
}

export function renamePalette(doc: MapDoc, from: string, to: string): string | null {
  if (!to) return 'the palette needs a name';
  if (to !== from && [...Object.keys(doc.sheets ?? {}), ...Object.keys(doc.palettes ?? {})].includes(to)) return `the name ${to} is taken`;
  renameKey(doc.palettes as Record<string, unknown>, from, to);
  changePaletteNames(doc, (n) => (n === from ? to : n));
  return null;
}

/** Deletes a palette of the file: what used it gets its picture's colours back. */
export function deletePalette(doc: MapDoc, name: string) {
  changePaletteNames(doc, (n) => (n === name ? undefined : n));
  delete doc.palettes?.[name];
  if (doc.palettes && !Object.keys(doc.palettes).length) delete doc.palettes;
}

// --- levels ---------------------------------------------------------------------------------------------------

/**
 * Level `i` in another size; `dx`, `dy` cells come in at the left and top (negative: go). Objects outside go;
 * returns how many.
 */
export function resizeLevel(doc: MapDoc, i: number, w: number, h: number, dx: number, dy: number): number {
  const l = doc.levels[i], empty = doc.kinds[0].char, c = doc.cell;
  l.rows = Array.from({ length: h }, (_, y) => Array.from({ length: w }, (_, x) => l.rows[y - dy]?.[x - dx] ?? empty).join(''));
  if (!Array.isArray(l.objects)) return 0;
  const before = (l.objects as MapObject[]).length;
  for (const o of l.objects as MapObject[]) {
    o.x += dx * c;
    if (o.y !== undefined) o.y += dy * c;
  }
  l.objects = (l.objects as MapObject[]).filter((o) => o.x >= 0 && o.x < w * c && (o.y === undefined || (o.y >= 0 && o.y < h * c)));
  const gone = before - (l.objects as MapObject[]).length;
  if (!(l.objects as MapObject[]).length) delete l.objects;
  return gone;
}

const levelNames = (doc: MapDoc) => doc.levels.map((l, i) => l.name ?? `level ${i + 1}`);

/** A new level at place `at`, all of the first kind, with the numbers of level `like`. */
export function newLevel(doc: MapDoc, at: number, name: string, w: number, h: number, like: number) {
  const l: MapDoc['levels'][number] = { name: freeName(name || 'level', levelNames(doc)), rows: Array(h).fill(doc.kinds[0].char.repeat(w)) };
  const values = doc.levels[like]?.values;
  if (values) l.values = structuredClone(values);
  doc.levels.splice(at, 0, l);
}

export function duplicateLevel(doc: MapDoc, i: number) {
  const l = doc.levels[i];
  doc.levels.splice(i + 1, 0, { ...structuredClone(l), name: freeName(l.name ?? 'level', levelNames(doc)) });
}

export function deleteLevel(doc: MapDoc, i: number): string | null {
  if (doc.levels.length === 1) return 'a level file keeps one level';
  doc.levels.splice(i, 1);
  return null;
}

export function moveLevel(doc: MapDoc, i: number, to: number) {
  if (to < 0 || to >= doc.levels.length || i === to) return;
  doc.levels.splice(to, 0, ...doc.levels.splice(i, 1));
}

// --- the numbers every level has (`values`) -------------------------------------------------------------------

const NAME = /^[A-Za-z_][A-Za-z0-9_]*$/;

/** A new number every level has, from `min` to `max`; every level gets `min`. */
export function addValue(doc: MapDoc, name: string, min: number, max: number): string | null {
  if (!NAME.test(name)) return 'a number is named as in C: letters, digits and _, not first a digit';
  if (Object.hasOwn(doc.values ?? {}, name)) return `the number ${name} is there already`;
  if (!Number.isInteger(min) || !Number.isInteger(max) || min > max) return 'the smallest and the largest are whole numbers, the smallest first';
  doc.values = { ...doc.values, [name]: [min, max] };
  for (const l of doc.levels) l.values = { ...l.values, [name]: min };
  return null;
}

export function renameValue(doc: MapDoc, from: string, to: string): string | null {
  if (!NAME.test(to)) return 'a number is named as in C: letters, digits and _, not first a digit';
  if (to !== from && Object.hasOwn(doc.values ?? {}, to)) return `the number ${to} is there already`;
  renameKey(doc.values as Record<string, unknown>, from, to);
  for (const l of doc.levels) if (l.values) renameKey(l.values, from, to);
  return null;
}

export function deleteValue(doc: MapDoc, name: string) {
  delete doc.values?.[name];
  if (doc.values && !Object.keys(doc.values).length) delete doc.values;
  for (const l of doc.levels) {
    if (!l.values) continue;
    delete l.values[name];
    if (!Object.keys(l.values).length) delete l.values;
  }
}

/** A number's smallest or largest; the levels' numbers are kept within. */
export function setValueRange(doc: MapDoc, name: string, end: 0 | 1, v: number): string | null {
  const r = doc.values?.[name];
  if (!r) return null;
  if (!Number.isInteger(v)) return 'a whole number';
  const next: [number, number] = end === 0 ? [v, Math.max(v, r[1])] : [Math.min(v, r[0]), v];
  doc.values![name] = next;
  for (const l of doc.levels) if (l.values && name in l.values) l.values[name] = Math.max(next[0], Math.min(next[1], l.values[name]));
  return null;
}

// --- a new level file -----------------------------------------------------------------------------------------

/** The document of a new level file: one level of `w` x `h` empty cells of `cell` pixels. */
export function newLevelFile(name: string, cell: number, w: number, h: number): MapDoc {
  return { map_lab: 1, cell, sheets: {}, kinds: [{ char: ' ', name: 'empty' }], levels: [{ name, rows: Array(h).fill(' '.repeat(w)) }] };
}
