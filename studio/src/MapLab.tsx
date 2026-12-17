/**
 * The Map Lab in the studio: the editor of a game's levels (`*.map.json`, tools/map_lab.md), as
 * tools/map_lab.html is outside it, in stages (ADR-6HBMHPER); this is the third: the level explorer, the
 * editor's core, the objects and the layer behind (ADR-6HEG22RP). The explorer in the sidebar lists the
 * project's level files and the levels of the open one; the Lab beside it paints, fills and erases cells, with
 * undo, sets the numbers of a level, places and moves objects, and paints the layer behind. It works on
 * the studio's copy of the file, the one a tab of the Project view shows as text, so the two see each other's
 * changes and one Save writes them.
 *
 * The page chooses no cell's look: after every change the server checks the text with the kit's converter and
 * answers with the look of every cell (server/src/maps.rs). The objects and the layer behind, which have no
 * rules, the page draws itself. A painted cell shows its kind's own look at once
 * and its real one when the answer comes, a moment later; its neighbours change with it then.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { Api, MapFile, MapLook, MapLooks, MapPicture } from './api';
import { baseName, parent } from './paths';
import {
  behindOf, behindShift, blockAt, boxesOf, countFits, countKinds, fill, fillBehind, gridOf, inLevel, levelName, lineBetween,
  newBehind, newObject, objectAt, objectsOf, onlyOne, paint, pictureAt, pictureOfObject, placeOf, readLevelFile, resized,
  setBehind, snapped, sortObjects, stamped, typesOf, writeLevelFile,
  type Behind, type CellChange, type MapDoc, type MapObject, type MapPictureRef, type Stamp,
} from './maps';

const TILE = 8;

/** A picture as the page draws it: its colour numbers and palette, or its colours. */
interface Picture {
  width: number;
  height: number;
  /** a colour number a pixel, for a picture with a palette */
  indices: Uint8Array | null;
  /** red, green, blue, alpha a pixel, for one without */
  rgba: Uint8Array | null;
  /** its palette as #rrggbb */
  colours: string[] | null;
}

function pictureOf(p: MapPicture): Picture {
  const bytes = Uint8Array.from(atob(p.pixels), (c) => c.charCodeAt(0));
  const hex = (n: number) => n.toString(16).padStart(2, '0');
  return {
    width: p.width,
    height: p.height,
    indices: p.palette ? bytes : null,
    rgba: p.palette ? null : bytes,
    colours: p.palette ? p.palette.map(([r, g, b]) => `#${hex(r)}${hex(g)}${hex(b)}`) : null,
  };
}

/** What the explorer and the Lab share: the files, the document, the server's looks, the pictures, undo. */
export interface Maps {
  files: MapFile[];
  /** the open level file and level */
  path: string | null;
  level: number;
  setLevel: (level: number) => void;
  doc: MapDoc | null;
  /** the server's answer for the text as it is, or the last one while it is asked for */
  looks: MapLooks | null;
  /** whether `looks` is the answer for the text as it is */
  current: boolean;
  /** the rows the answer was for, of the open level */
  answered: string[] | null;
  pictures: ReadonlyMap<string, Picture>;
  /** replaces the document with a changed one, as one step of undo */
  edit: (change: (doc: MapDoc) => void) => void;
  undo: () => void;
  redo: () => void;
  canUndo: boolean;
  canRedo: boolean;
}

interface MapsOptions {
  api: Api;
  /** the open level file, null for none */
  path: string | null;
  /** the studio's copy of its text, null while it is not read */
  text: string | null;
  onChange: (text: string) => void;
  /** what changed on disk (App's refresh): new level files, changed pictures */
  refresh: { count: number; dirs: ReadonlySet<string> };
  onError: (message: string) => void;
}

/**
 * The state of the Maps view. It lives in the App, so the open level, the pictures and undo stay while the
 * other views are shown.
 */
export function useMaps({ api, path, text, onChange, refresh, onError }: MapsOptions): Maps {
  const [files, setFiles] = useState<MapFile[]>([]);
  const [levels, setLevels] = useState<ReadonlyMap<string, number>>(new Map());
  const [answer, setAnswer] = useState<{ path: string; text: string; looks: MapLooks } | null>(null);
  const [pictures, setPictures] = useState<ReadonlyMap<string, Picture>>(new Map());
  const [pictureRevision, setPictureRevision] = useState(0);
  // undo and redo of each file: its texts before each change
  const history = useRef(new Map<string, { undo: string[]; redo: string[] }>());
  const [, setHistoryRevision] = useState(0);

  const doc = useMemo(() => (text === null ? null : readLevelFile(text)), [text]);
  const level = Math.min(path === null ? 0 : levels.get(path) ?? 0, Math.max(0, (doc?.levels.length ?? 1) - 1));
  const setLevel = useCallback((l: number) => {
    if (path !== null) setLevels((old) => new Map(old).set(path, l));
  }, [path]);

  // the level files, again whenever something changed on disk
  useEffect(() => {
    let live = true;
    api.mapFiles().then((f) => { if (live) setFiles(f); }).catch((e) => onError((e as Error).message));
    return () => { live = false; };
  }, [api, refresh.count, onError]);

  // a picture changed on disk is read again, and the looks with it
  const seenRefresh = useRef(refresh.count);
  useEffect(() => {
    if (refresh.count === seenRefresh.current) return;
    seenRefresh.current = refresh.count;
    const sheets = answer?.looks.sheets ?? [];
    // a sprite file's sheet is its layers', whose PNGs the page does not know: any change in its folder (ADR-6HFKQTGA)
    const changed = (f: string) => refresh.dirs.has(f) || (f.endsWith('.sprite.json') && refresh.dirs.has(parent(f)));
    if (refresh.dirs.has('') || sheets.some((s) => changed(s.file))) {
      setPictures(new Map());
      setPictureRevision((n) => n + 1);
    }
  }, [refresh, answer]);

  // the server's looks for the text as it is: one request at a time, then one for the newest text
  const asking = useRef(false);
  const wanted = useRef<{ path: string; text: string; revision: number } | null>(null);
  const ask = useCallback(() => {
    const w = wanted.current;
    if (asking.current || w === null) return;
    asking.current = true;
    wanted.current = null;
    api.mapLooks(w.path, w.text)
      .then((looks) => setAnswer({ path: w.path, text: w.text, looks }))
      .catch((e) => onError((e as Error).message))
      .finally(() => {
        asking.current = false;
        ask();
      });
  }, [api, onError]);
  useEffect(() => {
    if (path === null || text === null) return;
    wanted.current = { path, text, revision: pictureRevision };
    ask();
  }, [path, text, pictureRevision, ask]);

  // the pictures of the sheets, each read once
  const looks = answer && answer.path === path ? answer.looks : null;
  useEffect(() => {
    for (const s of looks?.sheets ?? []) {
      if (pictures.has(s.name)) continue;
      api.mapPicture(s.file)
        .then((p) => setPictures((old) => new Map(old).set(s.name, pictureOf(p))))
        .catch(() => {});   // (the build's message about it is among the errors)
    }
  }, [api, looks, pictures]);

  const entry = (p: string) => {
    let h = history.current.get(p);
    if (!h) history.current.set(p, (h = { undo: [], redo: [] }));
    return h;
  };

  const edit = (change: (d: MapDoc) => void) => {
    if (path === null || text === null || !doc) return;
    const copy = structuredClone(doc);
    change(copy);
    const next = writeLevelFile(copy);
    if (next === text) return;
    const h = entry(path);
    h.undo.push(text);
    h.redo = [];
    setHistoryRevision((n) => n + 1);
    onChange(next);
  };

  const step = (back: boolean) => {
    if (path === null || text === null) return;
    const h = entry(path);
    const from = back ? h.undo : h.redo, to = back ? h.redo : h.undo;
    const t = from.pop();
    if (t === undefined) return;
    to.push(text);
    setHistoryRevision((n) => n + 1);
    onChange(t);
  };

  const h = path === null ? null : history.current.get(path);
  const answeredDoc = useMemo(() => (answer && answer.path === path ? readLevelFile(answer.text) : null), [answer, path]);
  return {
    files, path, level, setLevel, doc, looks,
    current: answer !== null && answer.path === path && answer.text === text,
    answered: answeredDoc?.levels[level]?.rows ?? null,
    pictures, edit,
    undo: () => step(true),
    redo: () => step(false),
    canUndo: (h?.undo.length ?? 0) > 0,
    canRedo: (h?.redo.length ?? 0) > 0,
  };
}

/** The level explorer, in the sidebar: the project's level files, and the levels of the open one. */
export function MapExplorer({ maps, dirty, onOpen }: { maps: Maps; dirty: ReadonlySet<string>; onOpen: (path: string) => void }) {
  const { files, path, doc, level } = maps;
  return (
    <div className="map-explorer">
      <div className="toolbar"><span className="sidebar-title">Level files</span></div>
      {files.length === 0 && <p className="note sidebar-note">No level file (*.map.json) in this project.</p>}
      <ul className="map-files">
        {files.map((f) => (
          <li key={f.path}>
            <div className={`map-file${f.path === path ? ' selected' : ''}`} onClick={() => onOpen(f.path)} title={f.path}>
              <span className="tree-icon">{f.path === path ? '▾' : '▸'}</span>
              <span className="map-file-name">{baseName(f.path)}{dirty.has(f.path) ? ' •' : ''}</span>
              <span className="note">{parent(f.path)}</span>
            </div>
            {f.path === path && doc && (
              <ul className="map-levels">
                {doc.levels.map((l, i) => (
                  <li key={i} className={i === level ? 'selected' : ''} onClick={() => maps.setLevel(i)}>
                    <span>{levelName(doc, i)}</span>
                    <span className="note">{l.rows[0]?.length ?? 0} × {l.rows.length}</span>
                  </li>
                ))}
              </ul>
            )}
            {f.path === path && !f.listed && (
              <p className="note map-unlisted">Not in superdevkit.toml yet: the build makes its header once <code>[levels] maps</code> lists it.</p>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}

/** The picture of a sheet in a palette, as a canvas; colour 0 is transparent, as on the SNES. */
function useImages(maps: Maps) {
  const cache = useRef(new Map<string, { colours: string; canvas: HTMLCanvasElement }>());
  const { doc, pictures } = maps;
  return useCallback((sheet: string, paletteName: string): HTMLCanvasElement | null => {
    const p = pictures.get(sheet);
    if (!p || !doc) return null;
    const colours = doc.palettes?.[paletteName] ?? pictures.get(paletteName)?.colours ?? p.colours;
    const key = `${sheet}/${paletteName}`, text = colours?.join() ?? '';
    const old = cache.current.get(key);
    if (old && old.colours === text && old.canvas.width === p.width && old.canvas.height === p.height) return old.canvas;
    const canvas = document.createElement('canvas');
    canvas.width = p.width;
    canvas.height = p.height;
    const g = canvas.getContext('2d');
    if (!g) return null;
    const image = g.createImageData(p.width, p.height);
    if (p.indices && colours) {
      const rgb = colours.map((c) => parseInt(c.slice(1), 16));
      p.indices.forEach((n, i) => {
        const c = rgb[n] ?? 0;
        image.data.set([c >> 16, (c >> 8) & 255, c & 255, n === 0 ? 0 : 255], i * 4);
      });
    } else if (p.rgba) {
      image.data.set(p.rgba);
    }
    g.putImageData(image, 0, 0);
    cache.current.set(key, { colours: text, canvas });
    return canvas;
    // (a new map of pictures or a new document makes new images: their colours may have changed)
  }, [doc, pictures]);
}

/** Draws block `block` of sheet `s`, a cell large, at (px, py), mirrored left to right, top to bottom or both. */
function drawBlock(g: CanvasRenderingContext2D, s: HTMLCanvasElement, block: number, px: number, py: number, cell: number, mx = false, my = false) {
  const across = Math.floor(s.width / cell);
  if (across === 0) return;
  const sx = (block % across) * cell, sy = Math.floor(block / across) * cell;
  g.save();
  g.translate(px + (mx ? cell : 0), py + (my ? cell : 0));
  g.scale(mx ? -1 : 1, my ? -1 : 1);
  g.drawImage(s, sx, sy, cell, cell, 0, 0, cell, cell);
  g.restore();
}

/** Draws a look at (px, py): the backdrop (or nothing, for the level over the layer behind), then its block or tiles. */
function drawLook(g: CanvasRenderingContext2D, look: MapLook | undefined, px: number, py: number, cell: number, backdrop: string | null,
  image: (sheet: string) => HTMLCanvasElement | null) {
  if (backdrop === null) g.clearRect(px, py, cell, cell);
  else {
    g.fillStyle = backdrop;
    g.fillRect(px, py, cell, cell);
  }
  if (!look || look.sheet === null) return;
  const s = image(look.sheet);
  if (!s) return;
  if (look.block !== null) {
    drawBlock(g, s, look.block, px, py, cell, look.x, look.y);
    return;
  }
  const n = cell / TILE, across = Math.floor(s.width / TILE);
  look.tiles?.forEach((t, i) => {
    if (t === null || across === 0) return;
    g.drawImage(s, (t % across) * TILE, Math.floor(t / across) * TILE, TILE, TILE, px + (i % n) * TILE, py + Math.floor(i / n) * TILE, TILE, TILE);
  });
}

interface LabProps {
  maps: Maps;
  dirty: boolean;
  onSave: () => void;
  /** a place in a file, from a message of the build: shown in the Project view */
  onPlace: (path: string, line: number) => void;
  /** the kinds of actor each type of object of this file spawns (the asset files' `spawn`) */
  spawns: ReadonlyMap<string, string[]>;
}

type Tool = 'paint' | 'fill';
type Layer = 'objects' | 'level' | 'behind';
/** The layers, the one in front first, with their keys. */
const LAYERS: [Layer, string, string][] = [['objects', 'Objects', 'O'], ['level', 'Level', 'L'], ['behind', 'Behind', 'K']];
const OBJECT_COLOUR = '#ff4fd8';

/**
 * The Lab, beside the level explorer: the layers and what the chosen one is made of at the left (the kinds and
 * numbers of the level, the types of object and the chosen object, or the blocks of the layer behind), the
 * level with its layers at the right.
 */
export function MapLab({ maps, dirty, onSave, onPlace, spawns }: LabProps) {
  const { doc, looks, level } = maps;
  const [kind, setKind] = useState(1);
  const [tool, setTool] = useState<Tool>('paint');
  const [zoom, setZoom] = useState(2);
  const [grid, setGrid] = useState(false);
  const [status, setStatus] = useState('');
  const [layer, setLayer] = useState<Layer>('level');
  const [hidden, setHidden] = useState<ReadonlySet<Layer>>(new Set());
  const [type, setType] = useState<string | null>(null);
  const [selected, setSelected] = useState<number | null>(null);
  const [picture, setPicture] = useState(0);
  const [stamp, setStamp] = useState<Stamp>({ x: 0, y: 0, w: 1, h: 1 });
  const [mirrored, setMirrored] = useState(false);
  // the camera: the left edge of the view, in pixels of the level, which the layer behind follows at its speed
  const [left, setLeft] = useState(0);
  const canvas = useRef<HTMLCanvasElement>(null);
  const behindCanvas = useRef<HTMLCanvasElement>(null);
  const objectsCanvas = useRef<HTMLCanvasElement>(null);
  const view = useRef<HTMLDivElement>(null);
  const image = useImages(maps);
  // a stroke of the mouse: its cells as they are painted, its changes, the last cell
  const stroke = useRef<{ cells: string[][]; edit: CellChange[]; last: { x: number; y: number }; char: string } | null>(null);
  // an object being placed or dragged: the level's objects with it, it, where it was taken, whether it moved
  const drag = useRef<{ objects: MapObject[]; o: MapObject; dx: number; dy: number; changed: boolean } | null>(null);
  // a stroke on the layer behind: the layer as it becomes, where it began and is, whether it lays block 0
  const behindStroke = useRef<{ behind: Behind; from: { x: number; y: number }; at: { x: number; y: number }; erase: boolean } | null>(null);
  // the object of each type chosen last, which a new one is like
  const lastOf = useRef<Record<string, MapObject>>({});

  const rows = doc?.levels[level]?.rows ?? null;
  const cell = doc?.cell ?? 16;
  const width = rows?.[0]?.length ?? 0, height = rows?.length ?? 0;
  const W = width * cell, H = height * cell;
  const kindOf = useMemo(() => new Map(doc?.kinds.map((k, i) => [k.char, i]) ?? []), [doc]);
  const chosen = doc && kind < doc.kinds.length ? kind : 0;
  const types = useMemo(() => (doc ? typesOf(doc) : {}), [doc]);
  const typeNames = Object.keys(types);
  const chosenType = type !== null && Object.hasOwn(types, type) ? type : typeNames[0] ?? null;
  const objects = useMemo(() => (doc ? objectsOf(doc, level) : []), [doc, level]);
  const selectedObject = selected === null ? null : objects[selected] ?? null;
  const behind = doc ? behindOf(doc) : undefined;
  const pic = behind ? Math.min(picture, behind.pictures.length - 1) : 0;
  const has = (l: Layer) => l === 'level' || (l === 'objects' ? typeNames.length > 0 : behind !== undefined);
  const editing: Layer = has(layer) ? layer : 'level';

  // another file or level: nothing chosen in it
  useEffect(() => {
    setSelected(null);
    setPicture(0);
  }, [maps.path, level]);

  // the backdrop: colour 0 of the first sheet, in the level's palette
  const backdrop = useMemo(() => {
    if (!doc) return '#000';
    const first = Object.keys(doc.sheets ?? {})[0];
    if (first === undefined) return '#000';
    const name = inLevel(doc, level, first);
    return (doc.palettes?.[name] ?? maps.pictures.get(name)?.colours ?? maps.pictures.get(first)?.colours)?.[0] ?? '#000';
  }, [doc, level, maps.pictures]);

  /** The look of cell (x, y) of `cells`: the server's while the cell is as it answered, else its kind's own. */
  const lookAt = useCallback((cells: string[][] | string[], x: number, y: number): MapLook | undefined => {
    const c = cells[y][x];
    const answered = looks?.levels[level];
    if (answered && maps.answered && maps.answered[y]?.[x] === c && answered.width === width && answered.height === height) {
      return looks?.looks[answered.cells[y][x]];
    }
    const k = kindOf.get(c);
    return k === undefined ? undefined : looks?.kinds[k];
  }, [looks, level, maps.answered, kindOf, width, height]);

  const paletteOf = useCallback((look: MapLook) => (doc ? inLevel(doc, level, look.palette ?? look.sheet ?? '') : ''), [doc, level]);
  /** A sheet in the colours of `palette` (its own when none), as the open level has them. */
  const sheetImage = useCallback((sheet: string, palette?: string) => (doc ? image(sheet, inLevel(doc, level, palette ?? sheet)) : null), [doc, level, image]);
  const across = (sheet: string) => Math.floor((maps.pictures.get(sheet)?.width ?? 0) / cell);

  const drawCell = useCallback((g: CanvasRenderingContext2D, cells: string[][] | string[], x: number, y: number) => {
    const look = lookAt(cells, x, y);
    drawLook(g, look, x * cell, y * cell, cell, null, (sheet) => image(sheet, look ? paletteOf(look) : sheet));
  }, [lookAt, cell, image, paletteOf]);

  // the whole level, whenever the text, the answer or the pictures change
  useEffect(() => {
    const g = canvas.current?.getContext('2d');
    if (!g || !rows || stroke.current) return;
    for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) drawCell(g, rows, x, y);
  }, [rows, width, height, drawCell]);

  /** The backdrop and the layer behind, as the game shows it with the camera at `left`. */
  const drawBehind = useCallback((b: Behind | undefined) => {
    const g = behindCanvas.current?.getContext('2d');
    if (!g) return;
    g.fillStyle = backdrop;
    g.fillRect(0, 0, W, H);
    if (!b || hidden.has('behind')) return;
    const shift = behindShift(left, b.speed);
    for (let col = Math.max(0, Math.floor(-shift / cell)); col * cell + shift < W; col++) {
      const p = b.pictures[pictureAt(b, col)];
      const s = sheetImage(p.sheet, p.palette);
      if (!s) continue;
      p.rows.forEach((_, y) => {
        const at = blockAt(p, col, y);
        if (at) drawBlock(g, s, at.block, col * cell + shift, y * cell, cell, at.mirrored);
      });
    }
  }, [backdrop, W, H, hidden, left, cell, sheetImage]);
  useEffect(() => {
    if (!behindStroke.current) drawBehind(behind);
  }, [behind, drawBehind]);

  /** Draws an object's picture (a block, or several) with its top left corner at (px, py). */
  const drawPicture = useCallback((g: CanvasRenderingContext2D, p: MapPictureRef, px: number, py: number) => {
    if (!p.sheet) return;
    const s = sheetImage(p.sheet, p.palette);
    if (!s) return;
    const [w, h] = p.size ?? [1, 1], n = Math.floor(s.width / cell);
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) drawBlock(g, s, (p.block ?? 0) + y * n + x, px + x * cell, py + y * cell, cell);
  }, [sheetImage, cell]);

  /** The objects, those of the chosen type in front of the others, the chosen one in front of all. */
  const drawObjects = useCallback((list: MapObject[], sel: MapObject | null) => {
    const g = objectsCanvas.current?.getContext('2d');
    if (!g || !doc) return;
    g.clearRect(0, 0, W, H);
    if (hidden.has('objects')) return;
    const rank = (o: MapObject) => (o === sel ? 2 : o.type === chosenType ? 1 : 0);
    for (const o of [...list].sort((a, b) => rank(a) - rank(b))) {
      const t = types[o.type], all = boxesOf(doc, o, H), p = pictureOfObject(doc, o);
      if (!t) continue;
      const f = t.carries ? t.fields?.[t.carries] : undefined;
      const carried = f && !Array.isArray(f) ? f[String(o[t.carries!])] : undefined;
      if (t.line) {
        g.fillStyle = OBJECT_COLOUR;
        g.fillRect(o.x, 0, 1, H);
      }
      all.forEach((b, i) => {
        g.globalAlpha = i ? 0.6 : 1;
        if (p.sheet) drawPicture(g, p, b.x, b.y);
        else if (!t.line) {
          g.strokeStyle = OBJECT_COLOUR;
          g.strokeRect(b.x + 0.5, b.y + 0.5, b.w - 1, b.h - 1);
        }
      });
      g.globalAlpha = 1;
      if (carried?.sheet) drawPicture(g, carried, all[0].x + all[0].w / 2 - cell / 2, all[0].y - cell + 2);
      if (o === sel) {
        const end = all[all.length - 1];
        g.strokeStyle = '#fff';
        g.strokeRect(all[0].x - 0.5, all[0].y - 0.5, end.x + end.w - all[0].x + 1, all[0].h + 1);
      }
    }
  }, [doc, W, H, hidden, chosenType, types, drawPicture, cell]);
  useEffect(() => {
    if (!drag.current) drawObjects(objects, selectedObject);
  }, [objects, selectedObject, drawObjects]);

  const pixelAt = (e: React.PointerEvent): { x: number; y: number } => {
    const r = objectsCanvas.current!.getBoundingClientRect();
    return { x: (e.clientX - r.left) / zoom, y: (e.clientY - r.top) / zoom };
  };
  const cellAt = (e: React.PointerEvent): { x: number; y: number } | null => {
    const p = pixelAt(e), x = Math.floor(p.x / cell), y = Math.floor(p.y / cell);
    return x >= 0 && y >= 0 && x < width && y < height ? { x, y } : null;
  };
  /** The cell of the layer behind under the pointer; it counts on through the repetitions of a picture. */
  const behindCellAt = (e: React.PointerEvent, b: Behind) => {
    const p = pixelAt(e);
    return { x: Math.floor((p.x - behindShift(left, b.speed)) / cell), y: Math.floor(p.y / cell) };
  };

  // --- the level's cells

  const apply = (s: NonNullable<typeof stroke.current>, x: number, y: number) => {
    if (!doc) return;
    const before = s.edit.length;
    const k = doc.kinds[kindOf.get(s.char) ?? 0];
    if (tool === 'fill') fill(s.cells, s.edit, x, y, s.char);
    else paint(s.cells, s.edit, x, y, s.char, k.unique === true, doc.kinds[0].char);
    const g = canvas.current?.getContext('2d');
    if (!g || s.edit.length === before && !k.unique) return;
    // the changed cells with their kind's own look, until the server answers
    for (let cy = 0; cy < height; cy++) for (let cx = 0; cx < width; cx++) {
      if (s.cells[cy][cx] !== rows?.[cy][cx] || k.unique) drawCell(g, s.cells, cx, cy);
    }
  };

  const levelDown = (e: React.PointerEvent) => {
    if (!doc || !rows) return;
    const at = cellAt(e);
    if (!at) return;
    if (e.button === 1) {                                         // the middle button takes the kind
      setKind(kindOf.get(rows[at.y][at.x]) ?? 0);
      return;
    }
    const char = e.button === 2 ? doc.kinds[0].char : doc.kinds[chosen].char;
    e.currentTarget.setPointerCapture(e.pointerId);
    stroke.current = { cells: gridOf(rows), edit: [], last: at, char };
    apply(stroke.current, at.x, at.y);
  };

  // --- the objects

  const commitObjects = (list: MapObject[], keep: MapObject | null) => {
    maps.edit((d) => {
      d.levels[level].objects = sortObjects(d, list);
      setSelected(keep ? list.indexOf(keep) : null);
    });
  };
  const removeObject = (i: number) => {
    const list = structuredClone(objects);
    list.splice(i, 1);
    commitObjects(list, null);
  };

  const objectsDown = (e: React.PointerEvent) => {
    if (!doc) return;
    const p = pixelAt(e), hit = objectAt(doc, objects, p.x, p.y, H, selectedObject, chosenType);
    if (e.button === 2) {
      if (hit) removeObject(objects.indexOf(hit));
      return;
    }
    if (e.button !== 0) return;
    const list = structuredClone(objects);
    let o = hit ? list[objects.indexOf(hit)] : null, changed = false;
    if (!o) {
      if (chosenType === null) return;
      const t = types[chosenType], half = t.line ? 0 : cell / 2, at = snapped(t, p.x - half, p.y - half, W, H);
      o = onlyOne(doc, list, chosenType) ?? null;             // a type a level has once: its object moves there
      if (!o) {
        o = newObject(t, chosenType, at.x, at.y, lastOf.current[chosenType]);
        list.push(o);
      } else {
        o.x = at.x;
        if (o.y !== undefined) o.y = at.y;
      }
      changed = true;
    }
    setType(o.type);
    lastOf.current[o.type] = o;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { objects: list, o, dx: p.x - o.x, dy: p.y - (o.y ?? 0), changed };
    drawObjects(list, o);
    if (!changed && hit) setSelected(objects.indexOf(hit));
  };

  // --- the layer behind

  const behindBlock = (s: NonNullable<typeof behindStroke.current>, x: number, y: number) =>
    (s.erase ? '0' : stamped(stamp, mirrored, across(s.behind.pictures[pic].sheet), s.from, x, y));
  const paintBehind = (s: NonNullable<typeof behindStroke.current>, x: number, y: number) => {
    const w = s.erase ? 1 : stamp.w, h = s.erase ? 1 : stamp.h;
    for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) setBehind(s.behind, pic, x + i, y + j, behindBlock(s, x + i, y + j));
  };
  const commitBehind = (b: Behind) => maps.edit((d) => { d.behind = b; });

  const behindDown = (e: React.PointerEvent) => {
    if (!behind) return;
    const at = behindCellAt(e, behind), n = pictureAt(behind, Math.max(0, at.x)), p = behind.pictures[n];
    if (at.x < 0 || !p?.rows[at.y]) return;
    if (e.button === 1) {                                         // the middle button takes the block
      const b = blockAt(p, at.x, at.y), a = across(p.sheet);
      if (!b || a === 0) return;
      setPicture(n);
      setStamp({ x: b.block % a, y: Math.floor(b.block / a), w: 1, h: 1 });
      setMirrored(b.mirrored);
      return;
    }
    if (e.button !== 0 && e.button !== 2) return;
    if (n !== pic) {                                              // another picture: its blocks first
      setPicture(n);
      if (p.sheet !== behind.pictures[pic].sheet) setStamp({ x: 0, y: 0, w: 1, h: 1 });
      setStatus(`Now painting the picture of ${p.sheet}: choose its blocks at the left, then paint.`);
      return;
    }
    const s = { behind: structuredClone(behind), from: at, at, erase: e.button === 2 };
    if (tool === 'fill') {
      fillBehind(s.behind, pic, at.x, at.y, (x, y) => behindBlock(s, x, y));
      commitBehind(s.behind);
      return;
    }
    e.currentTarget.setPointerCapture(e.pointerId);
    behindStroke.current = s;
    paintBehind(s, at.x, at.y);
    drawBehind(s.behind);
  };

  // --- the pointer, for the layer being edited

  const down = (e: React.PointerEvent) => {
    if (!doc || !rows) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).focus();
    if (hidden.has(editing)) {
      setStatus('This layer is hidden: its eye at the left shows it.');
      return;
    }
    if (editing === 'objects') objectsDown(e);
    else if (editing === 'behind') behindDown(e);
    else levelDown(e);
  };

  const move = (e: React.PointerEvent) => {
    if (!doc || !rows) return;
    const p = pixelAt(e);
    const d = drag.current;
    if (d) {
      const t = types[d.o.type], at = snapped(t, p.x - d.dx, p.y - d.dy, W, H);
      if (at.x !== d.o.x || (d.o.y !== undefined && at.y !== d.o.y)) {
        d.o.x = at.x;
        if (d.o.y !== undefined) d.o.y = at.y;
        d.changed = true;
        drawObjects(d.objects, d.o);
      }
      setStatus(`${d.o.type} at (${d.o.x}${d.o.y === undefined ? '' : `, ${d.o.y}`})`);
      return;
    }
    const b = behindStroke.current;
    if (b && behind) {
      const at = behindCellAt(e, behind);
      if (at.x !== b.at.x || at.y !== b.at.y) {
        b.at = at;
        paintBehind(b, at.x, at.y);
        drawBehind(b.behind);
      }
      return;
    }
    if (editing === 'objects') {
      const o = objectAt(doc, objects, p.x, p.y, H, selectedObject, chosenType);
      setStatus(o ? `${o.type} at (${o.x}${o.y === undefined ? '' : `, ${o.y}`})` : chosenType ? `a click places a ${chosenType}` : '');
      return;
    }
    if (editing === 'behind' && behind) {
      const at = behindCellAt(e, behind), q = behind.pictures[pictureAt(behind, Math.max(0, at.x))], blk = q && blockAt(q, at.x, at.y);
      setStatus(blk ? `${q.sheet}, x ${at.x % q.rows[0].split(' ').length}, y ${at.y}: block ${blk.block}${blk.mirrored ? ', mirrored' : ''}` : '');
      return;
    }
    const at = cellAt(e);
    if (at) {
      const k = doc.kinds[kindOf.get((stroke.current?.cells ?? rows)[at.y][at.x]) ?? 0];
      setStatus(`(${at.x}, ${at.y}): ${k?.name ?? '?'}`);
    }
    const s = stroke.current;
    if (!s || !at || tool === 'fill') return;
    for (const q of lineBetween(s.last, at)) apply(s, q.x, q.y);
    s.last = at;
  };

  const up = () => {
    const d = drag.current;
    drag.current = null;
    if (d) {
      if (d.changed) commitObjects(d.objects, d.o);
      else drawObjects(objects, selectedObject);
      return;
    }
    const b = behindStroke.current;
    behindStroke.current = null;
    if (b) {
      commitBehind(b.behind);
      return;
    }
    const s = stroke.current;
    stroke.current = null;
    if (!s || !s.edit.length) return;
    maps.edit((dd) => { dd.levels[level].rows = s.cells.map((r) => r.join('')); });
  };

  const choose = (l: Layer) => {
    if (!has(l)) return;
    setLayer(l);
    setStatus('');
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    const tag = (e.target as HTMLElement).tagName;
    if (tag === 'INPUT' || tag === 'SELECT') return;
    const key = e.key.toLowerCase();
    if (e.ctrlKey || e.metaKey) {
      if (key === 's') onSave();
      else if (key === 'z' && !e.shiftKey) maps.undo();
      else if (key === 'y' || (key === 'z' && e.shiftKey)) maps.redo();
      else return;
      e.preventDefault();
      return;
    }
    if (key === 'b') setTool('paint');
    else if (key === 'f') setTool('fill');
    else if (key === 'g') setGrid((g) => !g);
    else if (key === 'o') choose('objects');
    else if (key === 'l') choose('level');
    else if (key === 'k') choose('behind');
    else if (key === 'x' && editing === 'behind') setMirrored((m) => !m);
    else if ((key === 'delete' || key === 'backspace') && editing === 'objects' && selected !== null && selectedObject) removeObject(selected);
    else if (/^[1-9]$/.test(key) && editing === 'level' && doc && Number(key) <= doc.kinds.length) setKind(Number(key) - 1);
    else return;
    e.preventDefault();
  };

  if (!doc || !rows) {
    return (
      <div className="lab" onKeyDown={onKeyDown}>
        <div className="lab-panel">
          <p className="note">The text of {maps.path} is not a level file the Lab can work on. Correct it as text in the Project view, then come back.</p>
          {looks && <Messages looks={looks} onPlace={onPlace} />}
        </div>
      </div>
    );
  }

  const counts = countKinds(rows);
  const shift = behind ? behindShift(left, behind.speed) : 0;
  const sheetsWithBlocks = (looks?.sheets ?? []).filter((s) => s.blocks > 0).map((s) => s.name);
  const style = (l: Layer) => ({
    width: W * zoom, height: H * zoom,
    visibility: hidden.has(l) ? 'hidden' as const : undefined,
  });
  return (
    <div className="lab map-lab" onKeyDown={onKeyDown} tabIndex={-1}>
      <div className="lab-bar map-bar">
        <h2>{levelName(doc, level)}</h2>
        <span className="note">{maps.path} · {width} × {height} cells of {cell} pixels</span>
        <span className="grow" />
        <button className={tool === 'paint' ? 'on' : ''} onClick={() => setTool('paint')} title="Paint (B)" disabled={editing === 'objects'}>Paint</button>
        <button className={tool === 'fill' ? 'on' : ''} onClick={() => setTool('fill')} title="Fill (F)" disabled={editing === 'objects'}>Fill</button>
        <button className={grid ? 'on' : ''} onClick={() => setGrid((g) => !g)} title="Grid (G)">Grid</button>
        <select value={zoom} onChange={(e) => setZoom(Number(e.target.value))} aria-label="Zoom">
          {[1, 2, 3, 4].map((z) => <option key={z} value={z}>{z * 100} %</option>)}
        </select>
        <button onClick={maps.undo} disabled={!maps.canUndo} title="Undo (Ctrl+Z)">↶</button>
        <button onClick={maps.redo} disabled={!maps.canRedo} title="Redo (Ctrl+Y)">↷</button>
        <button className="primary" onClick={onSave} disabled={!dirty} title="Save the level file (Ctrl+S)">Save</button>
      </div>
      {looks && <Messages looks={looks} onPlace={onPlace} />}
      <div className="map-work">
        <div className="map-side">
          <div className="sidebar-title">Layers</div>
          <ul className="map-layers">
            {LAYERS.filter(([l]) => has(l)).map(([l, name, key]) => (
              <li key={l} className={l === editing ? 'selected' : ''} onClick={() => choose(l)} title={`Edit the layer ${name} (${key})`}>
                <button className="map-eye" title={hidden.has(l) ? 'Show it' : 'Hide it'} aria-label={`${hidden.has(l) ? 'Show' : 'Hide'} ${name}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    setHidden((h) => {
                      const n = new Set(h);
                      if (n.has(l)) n.delete(l); else n.add(l);
                      return n;
                    });
                  }}>{hidden.has(l) ? '–' : '◉'}</button>
                <span className="map-kind-name">{name}</span>
                <span className="map-key">{key}</span>
              </li>
            ))}
          </ul>
          {!behind && sheetsWithBlocks.length > 0 && (
            <button className="map-add" onClick={() => {
              maps.edit((d) => { d.behind = newBehind(d, level, sheetsWithBlocks[0]); });
              setLayer('behind');
            }} title="A layer behind the level, painted with the blocks of a picture">+ Layer behind</button>
          )}
          {editing === 'level' && <>
            <div className="sidebar-title">Kinds</div>
            <ul className="map-kinds">
              {doc.kinds.map((k, i) => {
                const n = counts.get(k.char) ?? 0;
                return (
                  <li key={i} className={i === chosen ? 'selected' : ''} onClick={() => setKind(i)}
                    title={`'${k.char}'${i === 0 ? ': what erasing leaves (right button)' : ''}${k.unique ? ': once in a level' : ''}`}>
                    <KindPreview look={looks?.kinds[i]} cell={cell} backdrop={backdrop} image={image} palette={paletteOf} />
                    <span className="map-kind-name">{k.name}</span>
                    <span className={`note${k.unique && n !== 1 ? ' map-wrong' : ''}`}>{n}</span>
                    {i < 9 && <span className="map-key">{i + 1}</span>}
                  </li>
                );
              })}
            </ul>
            <Values maps={maps} onStatus={setStatus} />
            <p className="note">Left button paints, right erases, the middle one takes the kind under the pointer.</p>
          </>}
          {editing === 'objects' && (
            <ObjectsPanel
              doc={doc} level={level} objects={objects} chosenType={chosenType} selected={selectedObject} spawns={spawns}
              cell={cell} backdrop={backdrop} drawPicture={drawPicture}
              onType={(t) => {
                setType(t);
                const one = onlyOne(doc, objects, t);
                setSelected(one ? objects.indexOf(one) : null);
              }}
              onField={(name, v) => {
                if (selected === null) return;
                const list = structuredClone(objects);
                list[selected][name] = v;
                commitObjects(list, list[selected]);
              }}
              onRemove={() => selected !== null && removeObject(selected)}
              onStatus={setStatus}
            />
          )}
          {editing === 'behind' && behind && (
            <BehindPanel
              maps={maps} behind={behind} picture={pic} sheets={sheetsWithBlocks} stamp={stamp} mirrored={mirrored} cell={cell}
              image={sheetImage}
              onPicture={(n) => {
                if (behind.pictures[n].sheet !== behind.pictures[pic].sheet) setStamp({ x: 0, y: 0, w: 1, h: 1 });
                setPicture(n);
                const v = view.current;
                if (v) v.scrollLeft = behind.pictures[n].from * cell * zoom;
              }}
              onStamp={setStamp}
              onMirror={() => setMirrored((m) => !m)}
              onStatus={setStatus}
            />
          )}
        </div>
        <div className="map-view" ref={view} onScroll={(e) => setLeft(e.currentTarget.scrollLeft / zoom)}>
          <div className="map-stage" style={{ width: W * zoom, height: H * zoom }}>
            <canvas ref={behindCanvas} className="map-layer" width={W} height={H} style={{ width: W * zoom, height: H * zoom }} />
            <canvas ref={canvas} className={`map-layer${editing === 'behind' ? ' dim' : ''}`} width={W} height={H} style={style('level')} />
            <canvas
              ref={objectsCanvas}
              className={`map-layer map-top${editing !== 'objects' ? ' dim' : ''}`}
              width={W}
              height={H}
              style={{ width: W * zoom, height: H * zoom }}
              onPointerDown={down}
              onPointerMove={move}
              onPointerUp={up}
              onPointerCancel={up}
              onPointerLeave={() => setStatus('')}
              onContextMenu={(e) => e.preventDefault()}
              tabIndex={0}
              aria-label="The level"
            />
            {grid && <div className="map-grid" style={{
              backgroundSize: `${cell * zoom}px ${cell * zoom}px`,
              backgroundPosition: editing === 'behind' ? `${shift * zoom}px 0` : undefined,
            }} />}
          </div>
        </div>
      </div>
      <div className="map-status note">{status || (maps.current ? ' ' : 'asking the converter…')}</div>
    </div>
  );
}

/** A small canvas with a picture drawn by `draw`, as the lists show kinds and types. */
function Preview({ size, draw }: { size: number; draw: (g: CanvasRenderingContext2D) => void }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const g = ref.current?.getContext('2d');
    if (!g) return;
    g.clearRect(0, 0, size, size);
    draw(g);
  }, [size, draw]);
  return <canvas ref={ref} className="map-kind-look" width={size} height={size} />;
}

/** The types of object of the level file, and the chosen object with its fields. */
function ObjectsPanel({ doc, level, objects, chosenType, selected, spawns, cell, backdrop, drawPicture, onType, onField, onRemove, onStatus }: {
  doc: MapDoc; level: number; objects: MapObject[]; chosenType: string | null; selected: MapObject | null;
  spawns: ReadonlyMap<string, string[]>; cell: number; backdrop: string;
  drawPicture: (g: CanvasRenderingContext2D, p: MapPictureRef, px: number, py: number) => void;
  onType: (type: string) => void; onField: (name: string, value: number | string) => void; onRemove: () => void;
  onStatus: (s: string) => void;
}) {
  const types = typesOf(doc);
  const t = selected ? types[selected.type] : undefined;
  return (
    <>
      <div className="sidebar-title">Types of object</div>
      <ul className="map-kinds">
        {Object.entries(types).map(([name, type]) => {
          const n = objects.filter((o) => o.type === name).length;
          const sample = newObject(type, name, 0, 0);
          const pic = pictureOfObject(doc, sample);
          const [w, h] = pic.size ?? [1, 1];
          const kinds = spawns.get(name);
          return (
            <li key={name} className={name === chosenType ? 'selected' : ''} onClick={() => onType(name)}
              title={`${type.count ? `${type.count[0]} to ${type.count[1]} in a level` : 'any number in a level'}${kinds ? `; in the game: ${kinds.join(', ')}` : ''}`}>
              <Preview size={Math.max(w, h) * cell} draw={(g) => {
                g.fillStyle = backdrop;
                g.fillRect(0, 0, Math.max(w, h) * cell, Math.max(w, h) * cell);
                if (pic.sheet) drawPicture(g, pic, 0, 0);
                else {
                  g.strokeStyle = g.fillStyle = OBJECT_COLOUR;
                  if (type.line) g.fillRect(cell / 2, 0, 1, cell);
                  else g.strokeRect(0.5, 0.5, cell - 1, cell - 1);
                }
              }} />
              <span className="map-kind-name">{name}{kinds && <span className="note"> → {kinds.join(', ')}</span>}</span>
              <span className={`note${countFits(type, n) ? '' : ' map-wrong'}`}>{n}</span>
            </li>
          );
        })}
      </ul>
      {selected && t ? (
        <div className="map-values">
          <div className="sidebar-title">{selected.type} at ({selected.x}{selected.y === undefined ? '' : `, ${selected.y}`})</div>
          {spawns.get(selected.type) ? (
            <p className="note">In the game it is an actor of the kind {spawns.get(selected.type)!.join(', ')}.</p>
          ) : spawns.size > 0 ? <p className="note">No kind of actor spawns from it.</p> : null}
          {Object.entries(t.fields ?? {}).map(([name, f]) => (
            <label key={`${level}/${objects.indexOf(selected)}/${name}/${String(selected[name])}`} className="map-value">
              <span>{name}</span>
              {Array.isArray(f) ? (
                <input type="number" min={f[0]} max={f[1]} defaultValue={Number(selected[name])}
                  onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }}
                  onBlur={(e) => {
                    const v = Number(e.currentTarget.value);
                    if (e.currentTarget.value.trim() === '' || !Number.isInteger(v) || v < f[0] || v > f[1]) {
                      onStatus(`${name} has to be a whole number from ${f[0]} to ${f[1]}`);
                      e.currentTarget.value = String(selected[name]);
                    } else if (v !== selected[name]) onField(name, v);
                  }} />
              ) : (
                <select value={String(selected[name])} onChange={(e) => onField(name, e.target.value)}>
                  {Object.keys(f).map((c) => <option key={c} value={c}>{c}</option>)}
                </select>
              )}
            </label>
          ))}
          <button onClick={onRemove} title="Del, or the right button">Remove this {selected.type}</button>
        </div>
      ) : null}
      <p className="note">
        {chosenType ? `A click on an empty place puts a ${chosenType} there${types[chosenType]?.count?.[1] === 1 ? ' (there is one: it moves)' : ''}. ` : ''}
        Drag an object to move it; the right button or Del removes it.
      </p>
    </>
  );
}

/** The layer behind: its speed, its pictures, and the blocks of the open one's sheet to paint with. */
function BehindPanel({ maps, behind, picture, sheets, stamp, mirrored, cell, image, onPicture, onStamp, onMirror, onStatus }: {
  maps: Maps; behind: Behind; picture: number; sheets: string[]; stamp: Stamp; mirrored: boolean; cell: number;
  image: (sheet: string, palette?: string) => HTMLCanvasElement | null;
  onPicture: (n: number) => void; onStamp: (s: Stamp) => void; onMirror: () => void; onStatus: (s: string) => void;
}) {
  const p = behind.pictures[picture];
  const blocks = p.rows[0].split(' ').length;
  const number = (label: string, value: number, key: string, take: (v: number) => string | null, props: { min?: number; max?: number; step?: string | number }) => (
    <label key={`${key}/${value}`} className="map-value">
      <span>{label}</span>
      <input type="number" defaultValue={value} {...props}
        onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }}
        onBlur={(e) => {
          const v = Number(e.currentTarget.value);
          if (v === value) return;
          const wrong = e.currentTarget.value.trim() === '' || Number.isNaN(v) ? 'a number' : take(v);
          if (wrong) {
            onStatus(`Not possible: it has to be ${wrong}.`);
            e.currentTarget.value = String(value);
          }
        }} />
    </label>
  );
  const whole = (lo: number, hi: number, f: (v: number) => void) => (v: number) => {
    if (!Number.isInteger(v) || v < lo || v > hi) return `a whole number from ${lo} to ${hi}`;
    f(v);
    return null;
  };
  return (
    <div className="map-values">
      <div className="sidebar-title">Layer behind</div>
      {number('Speed (1: the level’s)', behind.speed, 'speed', (v) => {
        if (!(v > 0 && v <= 1)) return 'above 0 and up to 1';
        maps.edit((d) => { (d.behind as Behind).speed = v; });
        return null;
      }, { min: 0, max: 1, step: 'any' })}
      {behind.pictures.length > 1 && (
        <label className="map-value">
          <span>Picture</span>
          <select value={picture} onChange={(e) => onPicture(Number(e.target.value))} aria-label="Picture">
            {behind.pictures.map((q, i) => <option key={i} value={i}>{q.sheet}, from cell {q.from}</option>)}
          </select>
        </label>
      )}
      <label className="map-value">
        <span>Sheet</span>
        <select value={p.sheet} onChange={(e) => {
          const sheet = e.target.value;
          maps.edit((d) => { (d.behind as Behind).pictures[picture].sheet = sheet; });
          onStamp({ x: 0, y: 0, w: 1, h: 1 });
        }} aria-label="Sheet">
          {(sheets.includes(p.sheet) ? sheets : [p.sheet, ...sheets]).map((s) => <option key={s} value={s}>{s}</option>)}
        </select>
      </label>
      {picture > 0 && number('From cell', p.from, `from${picture}`, whole(behind.pictures[picture - 1].from + 1,
        picture + 1 < behind.pictures.length ? behind.pictures[picture + 1].from - 1 : 65535,
        (v) => maps.edit((d) => { (d.behind as Behind).pictures[picture].from = v; })), { min: 1, step: 1 })}
      {number('Blocks across', blocks, `across${picture}`, whole(1, 1024,
        (v) => maps.edit((d) => { const q = (d.behind as Behind).pictures[picture]; q.rows = resized(q.rows, v, q.rows.length); })), { min: 1, step: 1 })}
      {number('Blocks down', p.rows.length, `down${picture}`, whole(1, 1024,
        (v) => maps.edit((d) => { const q = (d.behind as Behind).pictures[picture]; q.rows = resized(q.rows, blocks, v); })), { min: 1, step: 1 })}
      <div className="toolbar map-buttons">
        <button className={mirrored ? 'on' : ''} onClick={onMirror} title="Lay the blocks mirrored (X)" aria-pressed={mirrored}>Mirrored</button>
        <button onClick={() => {
          const last = behind.pictures[behind.pictures.length - 1];
          maps.edit((d) => {
            const b = d.behind as Behind;
            b.pictures.push({ from: last.from + 16, sheet: p.sheet, rows: resized([], blocks, p.rows.length) });
          });
          onPicture(behind.pictures.length);
        }} title="A picture that begins further right">+ Picture</button>
        <button onClick={() => {
          maps.edit((d) => {
            const b = d.behind as Behind;
            b.pictures.splice(picture, 1);
            if (!b.pictures.length) delete d.behind;
            else b.pictures[0].from = 0;
          });
          onPicture(Math.max(0, picture - 1));
        }} title={behind.pictures.length === 1 ? 'The layer goes with its last picture' : 'Remove this picture'}>Remove</button>
      </div>
      <SheetPicker sheet={image(p.sheet, p.palette)} cell={cell} stamp={stamp} onStamp={onStamp} />
      <p className="note">Click a block, or drag over several, then paint: dragging repeats them. The right button lays block 0, the middle one takes the block under the pointer. The layer moves at its speed as the view scrolls, as in the game.</p>
    </div>
  );
}

/** A sheet's blocks to choose from: a click chooses one, dragging several, which are painted as one stamp. */
function SheetPicker({ sheet, cell, stamp, onStamp }: { sheet: HTMLCanvasElement | null; cell: number; stamp: Stamp; onStamp: (s: Stamp) => void }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const [from, setFrom] = useState<{ x: number; y: number } | null>(null);
  const [area, setArea] = useState<Stamp | null>(null);
  const shown = area ?? stamp;
  const w = sheet?.width ?? cell, h = sheet?.height ?? cell;
  const scale = Math.max(1, Math.floor((196 * 2) / w) / 2);
  useEffect(() => {
    const g = ref.current?.getContext('2d');
    if (!g) return;
    g.clearRect(0, 0, w, h);
    if (sheet) g.drawImage(sheet, 0, 0);
    g.strokeStyle = '#fff';
    g.lineWidth = 1;
    g.strokeRect(shown.x * cell + 0.5, shown.y * cell + 0.5, shown.w * cell - 1, shown.h * cell - 1);
  }, [sheet, w, h, cell, shown]);
  const blockOf = (e: React.PointerEvent) => {
    const r = ref.current!.getBoundingClientRect();
    return {
      x: Math.max(0, Math.min(Math.floor(w / cell) - 1, Math.floor((e.clientX - r.left) / scale / cell))),
      y: Math.max(0, Math.min(Math.floor(h / cell) - 1, Math.floor((e.clientY - r.top) / scale / cell))),
    };
  };
  const areaOf = (a: { x: number; y: number }, b: { x: number; y: number }): Stamp =>
    ({ x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x) + 1, h: Math.abs(a.y - b.y) + 1 });
  return (
    <canvas ref={ref} className="map-sheet" width={w} height={h} style={{ width: w * scale, height: h * scale }} aria-label="The blocks"
      onPointerDown={(e) => {
        const b = blockOf(e);
        e.currentTarget.setPointerCapture(e.pointerId);
        setFrom(b);
        setArea(areaOf(b, b));
      }}
      onPointerMove={(e) => { if (from) setArea(areaOf(from, blockOf(e))); }}
      onPointerUp={() => {
        if (area) onStamp(area);
        setFrom(null);
        setArea(null);
      }} />
  );
}

/** A kind's look in the list. */
function KindPreview({ look, cell, backdrop, image, palette }: {
  look: MapLook | undefined; cell: number; backdrop: string;
  image: (sheet: string, palette: string) => HTMLCanvasElement | null; palette: (look: MapLook) => string;
}) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const g = ref.current?.getContext('2d');
    if (g) drawLook(g, look, 0, 0, cell, backdrop, (sheet) => image(sheet, look ? palette(look) : sheet));
  }, [look, cell, backdrop, image, palette]);
  return <canvas ref={ref} className="map-kind-look" width={cell} height={cell} />;
}

/** The numbers every level has (`values`), the open level's. */
function Values({ maps, onStatus }: { maps: Maps; onStatus: (s: string) => void }) {
  const { doc, level } = maps;
  const ranges = Object.entries(doc?.values ?? {});
  if (!doc || !ranges.length) return null;
  const take = (name: string, [min, max]: [number, number], input: HTMLInputElement) => {
    const v = Number(input.value), old = doc.levels[level].values?.[name];
    if (input.value.trim() === '' || !Number.isInteger(v) || v < min || v > max) {
      onStatus(`${name} has to be a whole number from ${min} to ${max}`);
      input.value = old === undefined ? '' : String(old);
      return;
    }
    if (v !== old) maps.edit((d) => { d.levels[level].values = { ...d.levels[level].values, [name]: v }; });
  };
  return (
    <div className="map-values">
      <div className="sidebar-title">Numbers of the level</div>
      {ranges.map(([name, range]) => (
        <label key={`${maps.path}/${level}/${name}/${doc.levels[level].values?.[name]}`} className="map-value">
          <span>{name}</span>
          <input
            type="number" min={range[0]} max={range[1]} defaultValue={doc.levels[level].values?.[name]}
            onKeyDown={(e) => { if (e.key === 'Enter') take(name, range, e.currentTarget); }}
            onBlur={(e) => take(name, range, e.currentTarget)}
          />
        </label>
      ))}
    </div>
  );
}

/** The build's verdict on the file, with a link to the place of a mistake. */
function Messages({ looks, onPlace }: { looks: MapLooks; onPlace: (path: string, line: number) => void }) {
  if (!looks.errors.length) return <p className="note ok map-ok">The build takes this file{looks.listed ? '' : ' (once superdevkit.toml lists it)'}: header {looks.name}.h.</p>;
  return (
    <ul className="lab-errors">
      {looks.errors.map((m, i) => {
        const p = placeOf(m);
        return <li key={i}>{p ? <><button className="link" onClick={() => onPlace(p.path, p.line)}>{p.path}:{p.line}</button>: {p.text}</> : m}</li>;
      })}
    </ul>
  );
}
