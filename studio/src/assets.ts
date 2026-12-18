/**
 * The studio's asset files (docs/studio-asset-files.md) as their pages (GameView.tsx) read and write them: a JSON reader
 * that knows the lines of every object and list, so that a mistake of the build lands on its row; the writer,
 * which writes what is short on one line; and what the view shows and offers: the parts of a row, the arrows of
 * the states' drawing, the names a formula may use.
 */

/** A JSON object of an asset file, in the file's order of keys. */
export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
export type JsonObject = { [key: string]: Json };

/** The lines an object or a list of a file spans, from 1. */
export interface Span {
  start: number;
  end: number;
}

/** A file read: its value, and the lines of each object and list in it. */
export interface Read {
  value: Json;
  spans: WeakMap<object, Span>;
}

/** Reads JSON as JSON.parse does, and notes the lines of each object and list; throws "line N: why". */
export function readJson(text: string): Read {
  const spans = new WeakMap<object, Span>();
  let i = 0;
  let line = 1;
  const fail = (why: string): never => {
    throw new Error(`line ${line}: ${why}`);
  };
  const space = () => {
    while (i < text.length) {
      const c = text[i];
      if (c === '\n') line++;
      else if (c !== ' ' && c !== '\t' && c !== '\r') break;
      i++;
    }
  };
  const value = (): Json => {
    space();
    const c = text[i];
    if (c === '{') {
      const start = line;
      i++;
      const o: JsonObject = {};
      space();
      if (text[i] === '}') {
        i++;
        spans.set(o, { start, end: line });
        return o;
      }
      for (;;) {
        space();
        if (text[i] !== '"') fail('a name in quotes');
        const k = string();
        space();
        if (text[i] !== ':') fail(`':' after "${k}"`);
        i++;
        if (Object.prototype.hasOwnProperty.call(o, k)) fail(`"${k}" twice in one object`);
        o[k] = value();
        space();
        if (text[i] === ',') {
          i++;
          continue;
        }
        if (text[i] === '}') {
          i++;
          spans.set(o, { start, end: line });
          return o;
        }
        fail("',' or '}'");
      }
    }
    if (c === '[') {
      const start = line;
      i++;
      const a: Json[] = [];
      space();
      if (text[i] === ']') {
        i++;
        spans.set(a, { start, end: line });
        return a;
      }
      for (;;) {
        a.push(value());
        space();
        if (text[i] === ',') {
          i++;
          continue;
        }
        if (text[i] === ']') {
          i++;
          spans.set(a, { start, end: line });
          return a;
        }
        fail("',' or ']'");
      }
    }
    if (c === '"') return string();
    const m = /^(?:true|false|null|-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?)/.exec(text.slice(i, i + 64));
    if (!m) return fail(i >= text.length ? 'the file ends too early' : `unexpected ${JSON.stringify(text[i])}`);
    i += m[0].length;
    return JSON.parse(m[0]) as Json;
  };
  const string = (): string => {
    const from = i;
    i++;
    while (i < text.length && text[i] !== '"') {
      if (text[i] === '\n') fail('a line break in a text');
      i += text[i] === '\\' ? 2 : 1;
    }
    if (i >= text.length) fail('a text without its closing quote');
    i++;
    return JSON.parse(text.slice(from, i)) as string;
  };
  const v = value();
  space();
  if (i < text.length) fail('more after the end');
  return { value: v, spans };
}

/** How wide a line of a written file may be. */
const WIDTH = 160;

/**
 * The text of an asset file: JSON indented by 2, with an object or a list on one line when it fits (with its
 * indent and key) in 160 characters and is not one of these, which have a line for each of their parts: the
 * file's own object; an `on` with rows; an event's list of rows; a `then` with rows of its own; a table of
 * named things (two or more keys, each an object or a list: variables, pools, fonts). A change then differs
 * from the file only where it changed, once the file is written this way.
 */
export function writeAsset(doc: Json): string {
  const one = (v: Json): string => {
    if (v === null || typeof v !== 'object') return JSON.stringify(v);
    if (Array.isArray(v)) return `[${v.map(one).join(', ')}]`;
    const e = Object.entries(v);
    return e.length ? `{ ${e.map(([k, x]) => `${JSON.stringify(k)}: ${one(x)}`).join(', ')} }` : '{}';
  };
  // whether a value with a key, inside an `on` or not, has a line for each of its parts
  const tall = (v: Json, key: string, inOn: boolean): boolean => {
    if (v === null || typeof v !== 'object') return false;
    if (Array.isArray(v)) {
      if (inOn && v.length > 0) return true;
      if (key === 'then' && v.some((x) => itemKind(x) === 'row')) return true;
      return v.some((x) => tall(x, '', false));
    }
    const e = Object.entries(v);
    if (e.length >= 2 && e.every(([, x]) => x !== null && typeof x === 'object')) return true;
    return e.some(([k, x]) => tall(x, k, key === 'on'));
  };
  const text = (v: Json, indent: string, before: number, key: string, inOn: boolean): string => {
    if (v === null || typeof v !== 'object') return JSON.stringify(v);
    const flat = one(v);
    if (indent !== '' && !tall(v, key, inOn) && before + flat.length <= WIDTH) return flat;
    const inner = `${indent}  `;
    if (Array.isArray(v)) {
      if (v.length === 0) return '[]';
      return `[\n${v.map((x) => inner + text(x, inner, inner.length + 1, '', false)).join(',\n')}\n${indent}]`;
    }
    const e = Object.entries(v);
    if (e.length === 0) return '{}';
    return `{\n${e.map(([k, x]) => {
      const head = `${inner}${JSON.stringify(k)}: `;
      return head + text(x, inner, head.length + 1, k, key === 'on');
    }).join(',\n')}\n${indent}}`;
  };
  return `${text(doc, '', 0, '', false)}\n`;
}

export function isObject(v: Json | undefined): v is JsonObject {
  return v !== null && typeof v === 'object' && !Array.isArray(v);
}

export function list(v: Json | undefined): Json[] {
  return Array.isArray(v) ? v : [];
}

export function str(v: Json | undefined): string {
  return typeof v === 'string' ? v : typeof v === 'number' ? String(v) : '';
}

/** The actions of a row; a row is an object with `if`, `then` or `otherwise`. */
export const ACTIONS = ['set', 'go', 'do', 'each', 'tick', 'send', 'scene'] as const;
export type ActionWord = (typeof ACTIONS)[number];

/** What an item of an event's list is: one of the actions (`each` has a `then` too), a row, or something the view does not know. */
export function itemKind(item: Json): 'row' | ActionWord | 'unknown' {
  if (!isObject(item)) return 'unknown';
  const action = ACTIONS.find((a) => a in item);
  if (action) return action;
  return 'if' in item || 'then' in item || 'otherwise' in item ? 'row' : 'unknown';
}

/** A new action of a kind, with empty parts. */
export function newAction(word: ActionWord): JsonObject {
  switch (word) {
    case 'set': return { set: '', to: '' };
    case 'each': return { each: '', then: [] };
    default: return { [word]: '' };
  }
}

/** An arrow of the states' drawing: from a state (null: from any, the kind's or scene's own rows) to another. */
export interface Arrow {
  from: string | null;
  to: string;
  /** the conditions of the rows it is in, innermost last */
  when: string[];
  /** the event it is in */
  event: string;
}

/** The `go` actions of a kind's or a scene's rows, as arrows between its states. */
export function arrows(doc: JsonObject): Arrow[] {
  const out: Arrow[] = [];
  const walk = (items: Json[], from: string | null, event: string, when: string[]) => {
    for (const it of items) {
      if (!isObject(it)) continue;
      const k = itemKind(it);
      if (k === 'go' && typeof it.go === 'string' && it.go !== '') out.push({ from, to: it.go, when, event });
      if (k === 'row') walk(list(it.then), from, event, typeof it.if === 'string' && it.if !== '' ? [...when, it.if] : when);
    }
  };
  const events = (on: Json | undefined, from: string | null) => {
    if (!isObject(on)) return;
    for (const [event, items] of Object.entries(on)) walk(list(items), from, event, []);
  };
  events(doc.on, null);
  if (isObject(doc.states)) for (const [s, st] of Object.entries(doc.states)) if (isObject(st)) events(st.on, s);
  return out;
}

/**
 * Where a mistake of the build at a line is: the object or list of the file that spans the fewest lines with
 * it, the outermost of those (a row written on one line, not the action in it).
 */
export function at(read: Read, line: number): object | null {
  let best: object | null = null;
  let size = Infinity;
  const visit = (v: Json) => {
    if (v === null || typeof v !== 'object') return;
    const s = read.spans.get(v);
    if (s && s.start <= line && line <= s.end && s.end - s.start < size) {
      best = v;
      size = s.end - s.start;
    }
    for (const x of Array.isArray(v) ? v : Object.values(v)) visit(x);
  };
  visit(read.value);
  return best;
}

/** A message of the build split into its place and its text: "path:N: text", "path: line N: text" or "path: text". */
export function placeOf(message: string): { path: string; line: number | null; text: string } | null {
  const m = /^([^\s:]+\.json)(?::(\d+):|: line (\d+):|:) ([\s\S]*)$/.exec(message);
  if (!m) return null;
  const n = m[2] ?? m[3];
  return { path: m[1], line: n === undefined ? null : Number(n), text: m[4] };
}

/** The kind of an asset file by its second extension, and its name. */
export function assetOf(path: string): { kind: AssetKind; name: string } | null {
  const m = /(?:^|\/)([^/]+)\.(game|anim|sprite|actor|scene)\.json$/.exec(path);
  return m ? { kind: m[2] as AssetKind, name: m[1] } : null;
}

export type AssetKind = 'game' | 'anim' | 'sprite' | 'actor' | 'scene';

/** A name a formula may use, with what it is, for the completion. */
export interface Name {
  name: string;
  /** what it is: "field", "variable", "state", "choice", "animation", "condition", ... */
  what: string;
  /** what it means, or the parameters of a function */
  text?: string;
  /** a function, whose name is followed by "(" */
  call?: boolean;
}

/** The word being typed at a place in a formula, and where it starts: what the completion completes. */
export function wordAt(text: string, caret: number): { word: string; from: number } {
  let from = caret;
  while (from > 0 && /[A-Za-z0-9_.]/.test(text[from - 1])) from--;
  return { word: text.slice(from, caret), from };
}

/** The names that start with a word (without case), those whose own start fits before the others. */
export function complete(names: Name[], word: string): Name[] {
  if (word === '' || /^\d/.test(word)) return [];
  const w = word.toLowerCase();
  const seen = new Set<string>();
  const out: Name[] = [];
  for (const pass of [0, 1]) {
    for (const n of names) {
      const l = n.name.toLowerCase();
      const fits = pass === 0 ? l.startsWith(w) : !l.startsWith(w) && l.includes(w);
      if (fits && l !== w && !seen.has(n.name)) {
        seen.add(n.name);
        out.push(n);
      }
    }
  }
  return out.slice(0, 12);
}

/** Moves an item of a list one place up (-1) or down (+1). */
export function move<T>(items: T[], i: number, by: -1 | 1) {
  const j = i + by;
  if (j < 0 || j >= items.length) return;
  [items[i], items[j]] = [items[j], items[i]];
}

/** Renames a key of an object in place, keeping its place among the keys. */
export function renameKey(o: JsonObject, from: string, to: string) {
  if (from === to || !(from in o) || to in o) return;
  const entries = Object.entries(o);
  for (const k of Object.keys(o)) delete o[k];
  for (const [k, v] of entries) o[k === from ? to : k] = v;
}

/** An entry of the menus, as the server gives it (server/src/game.rs). */
export interface MenuEntry {
  name: string;
  kind: 'condition' | 'value' | 'action';
  asks: string[];
  text: string;
  from: string;
}

/** What the menus offer, as the server gives it. */
export interface Menus {
  entries: MenuEntry[];
  maps: { name: string; file: string; cells: string[]; objects: string[] }[];
  graphics: string[];
  songs: string[];
  buttons: string[];
}

/** The project's asset files as the view reads them. */
export interface Model {
  game: JsonObject | null;
  kinds: Map<string, JsonObject>;
  scenes: Map<string, JsonObject>;
  anims: string[];
  menus: Menus | null;
}

/** Where a formula is: an actor kind's rows, a scene's, or the game file's; in a state or not. */
export interface Place {
  kind?: string;
  scene?: string;
  state?: string | null;
}

/** The fields every actor has (docs/studio-asset-files.md, Actor files). */
const HEAD = ['x', 'y', 'anim', 'frame', 'palette', 'shown'];

/** The names of an object's keys, when it is one. */
export function keys(v: Json | undefined): string[] {
  return isObject(v) ? Object.keys(v) : [];
}

/** The choices of a field's type, when it has choices. */
function choices(t: Json): string[] {
  return Array.isArray(t) && t.every((x) => typeof x === 'string') ? (t as string[]) : [];
}

/** The fields of a kind: its own, then every actor's, then a walker's and its state. */
export function fieldsOf(model: Model, kind: string): { name: string; what: string }[] {
  const doc = model.kinds.get(kind);
  if (!doc) return [];
  const own = isObject(doc.fields) ? Object.entries(doc.fields).map(([n, t]) => ({
    name: n,
    what: choices(t).length ? `field: ${choices(t).join(', ')}` : `field: ${list(t).join(' to ')}`,
  })) : [];
  const out = [...own, ...HEAD.map((n) => ({ name: n, what: 'every actor has it' }))];
  if (isObject(doc.walk)) out.push({ name: 'dir', what: 'where it walks' }, { name: 'cell_x', what: 'its cell' }, { name: 'cell_y', what: 'its cell' });
  if (keys(doc.states).length) out.push({ name: 'state', what: `its state: ${keys(doc.states).join(', ')}` });
  return out;
}

/** The variables of the game file and of a scene (all scenes' without one). */
function variables(model: Model, scene?: string): Name[] {
  const out: Name[] = keys(model.game?.variables).map((n) => ({ name: n, what: 'variable' }));
  for (const [s, doc] of model.scenes) {
    if (scene && s !== scene) continue;
    for (const n of keys(doc.variables)) out.push({ name: n, what: `variable of the scene ${s}` });
  }
  return out;
}

/** The kinds of actor with one actor, whose fields formulas name as `mouse.x`. */
export function oneKinds(model: Model): string[] {
  return [...model.kinds].filter(([, d]) => d.one === true).map(([n]) => n);
}

/** The names a formula may use at a place, for the completion. */
export function formulaNames(model: Model, place: Place): Name[] {
  const out: Name[] = [];
  if (place.kind) {
    out.push(...fieldsOf(model, place.kind));
    out.push(...keys(model.kinds.get(place.kind)?.states).map((s) => ({ name: s, what: 'state' })));
  }
  if (place.scene) {
    const doc = model.scenes.get(place.scene);
    out.push({ name: 'time', what: 'ticks since the scene or its state began' });
    if (keys(doc?.states).length) {
      out.push({ name: 'state', what: `the scene's state: ${keys(doc?.states).join(', ')}` });
      out.push(...keys(doc?.states).map((s) => ({ name: s, what: 'state of the scene' })));
    }
  }
  out.push(...variables(model, place.scene));
  for (const k of oneKinds(model)) for (const f of fieldsOf(model, k)) out.push({ name: `${k}.${f.name}`, what: `of the ${k}: ${f.what}` });
  for (const [k, doc] of model.kinds) {
    if (!isObject(doc.fields)) continue;
    for (const [f, t] of Object.entries(doc.fields)) for (const c of choices(t)) out.push({ name: c, what: `a ${f} of ${k}` });
  }
  out.push(...model.anims.map((a) => ({ name: a, what: 'animation' })));
  for (const m of model.menus?.maps ?? []) out.push(...m.cells.map((c) => ({ name: c, what: `kind of cell of ${m.name}` })));
  out.push({ name: 'map_width', what: "the map's width in cells" }, { name: 'map_height', what: "the map's height in cells" });
  out.push({ name: 'clock', what: 'the animations’ clock' });
  out.push(...(model.menus?.entries ?? []).filter((e) => e.kind !== 'action').map(entryName));
  out.push(...(model.menus?.buttons ?? []).map((b) => ({ name: b, what: 'a button' })));
  out.push(...(model.menus?.songs ?? []).map((s) => ({ name: s, what: 'a song' })));
  return out;
}

/** The actions a `do` may call. */
export function actionNames(model: Model): Name[] {
  return (model.menus?.entries ?? []).filter((e) => e.kind === 'action').map(entryName);
}

function entryName(e: MenuEntry): Name {
  return { name: e.name, what: e.kind, text: `${e.name}(${e.asks.join(', ')})${e.text ? `: ${e.text}` : ''}`, call: true };
}

/** What a `set` may set at a place: the actor's fields, a one-kind's, a variable, a cell of the map. */
export function targetNames(model: Model, place: Place): Name[] {
  const out: Name[] = [];
  if (place.kind) out.push(...fieldsOf(model, place.kind).filter((f) => f.name !== 'state' && f.name !== 'cell_x' && f.name !== 'cell_y'));
  for (const k of oneKinds(model)) {
    for (const f of fieldsOf(model, k)) if (f.name !== 'state' && f.name !== 'cell_x' && f.name !== 'cell_y') out.push({ name: `${k}.${f.name}`, what: `of the ${k}: ${f.what}` });
  }
  out.push(...variables(model, place.scene));
  if (model.menus?.maps.length) out.push({ name: 'cell(cell_x, cell_y)', what: 'a cell of the map' });
  return out;
}

/** The states a `go` may name at a place: the kind's or the scene's own, then every scene's as `scene.state`. */
export function goTargets(model: Model, place: Place): string[] {
  const own = place.kind ? keys(model.kinds.get(place.kind)?.states) : place.scene ? keys(model.scenes.get(place.scene)?.states) : [];
  const scenes = [...model.scenes].flatMap(([s, d]) => (s === place.scene ? [] : keys(d.states).map((st) => `${s}.${st}`)));
  return [...own, ...scenes];
}

/** The events a kind's rows may have: the build's, touches of the one-kinds, and its own (sent by `send`). */
export function kindEvents(model: Model, kind: string): { name: string; what: string }[] {
  const doc = model.kinds.get(kind);
  const out = [
    { name: 'spawn', what: 'once the level’s actors are all in their slots' },
    { name: 'tick', what: 'each time a scene ticks the kind' },
  ];
  if (isObject(doc?.walk)) out.push({ name: 'cell', what: 'each time it stands exactly on a cell' });
  for (const k of oneKinds(model)) if (k !== kind) out.push({ name: `touch ${k}`, what: `when its hitbox meets the ${k}’s` });
  return out;
}

/** The game's own events of a kind: those its rows have that are not the build's. */
export function ownEvents(doc: JsonObject): string[] {
  const names = new Set<string>();
  const add = (on: Json | undefined) => keys(on).forEach((e) => {
    if (!['spawn', 'tick', 'cell'].includes(e) && !e.includes(' ')) names.add(e);
  });
  add(doc.on);
  if (isObject(doc.states)) for (const s of Object.values(doc.states)) if (isObject(s)) add(s.on);
  return [...names];
}

/** A variable's parts, from its two forms in a file: `[lo, hi]`, or `{ range, start, saved, debug }`. */
export function variableParts(v: Json): { lo: number; hi: number; start: number | null; saved: boolean; debug: string } {
  const range = Array.isArray(v) ? v : isObject(v) ? list(v.range) : [];
  const o = isObject(v) ? v : {};
  return {
    lo: Number(range[0] ?? 0), hi: Number(range[1] ?? 0),
    start: typeof o.start === 'number' ? o.start : null, saved: o.saved === true, debug: str(o.debug),
  };
}

/** A variable as a file has it: `[lo, hi]` when it has nothing else. */
export function variableOf(p: ReturnType<typeof variableParts>): Json {
  if (p.start === null && !p.saved && p.debug === '') return [p.lo, p.hi];
  const o: JsonObject = { range: [p.lo, p.hi] };
  if (p.start !== null) o.start = p.start;
  if (p.saved) o.saved = true;
  if (p.debug !== '') o.debug = p.debug;
  return o;
}
