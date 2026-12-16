/**
 * The Map Lab in the studio: the editor of a game's levels (`*.map.json`, tools/map_lab.md), as
 * tools/map_lab.html is outside it, in stages (ADR-6HBMHPER); this is the second: the level explorer and the
 * editor's core. The explorer in the sidebar lists the project's level files and the levels of the open one;
 * the Lab beside it paints, fills and erases cells, with undo, and sets the numbers of a level. It works on
 * the studio's copy of the file, the one a tab of the Project view shows as text, so the two see each other's
 * changes and one Save writes them.
 *
 * The page chooses no look: after every change the server checks the text with the kit's converter and
 * answers with the look of every cell (server/src/maps.rs). A painted cell shows its kind's own look at once
 * and its real one when the answer comes, a moment later; its neighbours change with it then.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { Api, MapFile, MapLook, MapLooks, MapPicture } from './api';
import { baseName, parent } from './paths';
import {
  countKinds, fill, gridOf, inLevel, levelName, lineBetween, paint, placeOf, readLevelFile, writeLevelFile,
  type CellChange, type MapDoc,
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
    if (refresh.dirs.has('') || sheets.some((s) => refresh.dirs.has(s.file))) {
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

/** Draws a look at (px, py): the backdrop, then its block or tiles. */
function drawLook(g: CanvasRenderingContext2D, look: MapLook | undefined, px: number, py: number, cell: number, backdrop: string,
  image: (sheet: string) => HTMLCanvasElement | null) {
  g.fillStyle = backdrop;
  g.fillRect(px, py, cell, cell);
  if (!look || look.sheet === null) return;
  const s = image(look.sheet);
  if (!s) return;
  if (look.block !== null) {
    const across = Math.floor(s.width / cell);
    if (across === 0) return;
    const sx = (look.block % across) * cell, sy = Math.floor(look.block / across) * cell;
    g.save();
    g.translate(px + (look.x ? cell : 0), py + (look.y ? cell : 0));
    g.scale(look.x ? -1 : 1, look.y ? -1 : 1);
    g.drawImage(s, sx, sy, cell, cell, 0, 0, cell, cell);
    g.restore();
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
}

type Tool = 'paint' | 'fill';

/** The Lab, beside the level explorer: the kinds and numbers of the level at the left, the level itself. */
export function MapLab({ maps, dirty, onSave, onPlace }: LabProps) {
  const { doc, looks, level } = maps;
  const [kind, setKind] = useState(1);
  const [tool, setTool] = useState<Tool>('paint');
  const [zoom, setZoom] = useState(2);
  const [grid, setGrid] = useState(false);
  const [status, setStatus] = useState('');
  const canvas = useRef<HTMLCanvasElement>(null);
  const image = useImages(maps);
  // a stroke of the mouse: its cells as they are painted, its changes, the last cell
  const stroke = useRef<{ cells: string[][]; edit: CellChange[]; last: { x: number; y: number }; char: string } | null>(null);

  const rows = doc?.levels[level]?.rows ?? null;
  const cell = doc?.cell ?? 16;
  const width = rows?.[0]?.length ?? 0, height = rows?.length ?? 0;
  const kindOf = useMemo(() => new Map(doc?.kinds.map((k, i) => [k.char, i]) ?? []), [doc]);
  const chosen = doc && kind < doc.kinds.length ? kind : 0;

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

  const drawCell = useCallback((g: CanvasRenderingContext2D, cells: string[][] | string[], x: number, y: number) => {
    const look = lookAt(cells, x, y);
    drawLook(g, look, x * cell, y * cell, cell, backdrop, (sheet) => image(sheet, look ? paletteOf(look) : sheet));
  }, [lookAt, cell, backdrop, image, paletteOf]);

  // the whole level, whenever the text, the answer or the pictures change
  useEffect(() => {
    const g = canvas.current?.getContext('2d');
    if (!g || !rows || stroke.current) return;
    for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) drawCell(g, rows, x, y);
  }, [rows, width, height, drawCell]);

  const cellAt = (e: React.PointerEvent): { x: number; y: number } | null => {
    const r = canvas.current?.getBoundingClientRect();
    if (!r) return null;
    const x = Math.floor((e.clientX - r.left) / (cell * zoom)), y = Math.floor((e.clientY - r.top) / (cell * zoom));
    return x >= 0 && y >= 0 && x < width && y < height ? { x, y } : null;
  };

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

  const down = (e: React.PointerEvent) => {
    if (!doc || !rows) return;
    const at = cellAt(e);
    if (!at) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).focus();
    if (e.button === 1) {                                         // the middle button takes the kind
      setKind(kindOf.get(rows[at.y][at.x]) ?? 0);
      return;
    }
    const char = e.button === 2 ? doc.kinds[0].char : doc.kinds[chosen].char;
    e.currentTarget.setPointerCapture(e.pointerId);
    stroke.current = { cells: gridOf(rows), edit: [], last: at, char };
    apply(stroke.current, at.x, at.y);
  };

  const move = (e: React.PointerEvent) => {
    const at = cellAt(e);
    if (at && rows && doc) {
      const k = doc.kinds[kindOf.get((stroke.current?.cells ?? rows)[at.y][at.x]) ?? 0];
      setStatus(`(${at.x}, ${at.y}): ${k?.name ?? '?'}`);
    }
    const s = stroke.current;
    if (!s || !at || tool === 'fill') return;
    for (const p of lineBetween(s.last, at)) apply(s, p.x, p.y);
    s.last = at;
  };

  const up = () => {
    const s = stroke.current;
    stroke.current = null;
    if (!s || !s.edit.length) return;
    maps.edit((d) => { d.levels[level].rows = s.cells.map((r) => r.join('')); });
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if ((e.target as HTMLElement).tagName === 'INPUT') return;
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
    else if (/^[1-9]$/.test(key) && doc && Number(key) <= doc.kinds.length) setKind(Number(key) - 1);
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
  return (
    <div className="lab map-lab" onKeyDown={onKeyDown} tabIndex={-1}>
      <div className="lab-bar map-bar">
        <h2>{levelName(doc, level)}</h2>
        <span className="note">{maps.path} · {width} × {height} cells of {cell} pixels</span>
        <span className="grow" />
        <button className={tool === 'paint' ? 'on' : ''} onClick={() => setTool('paint')} title="Paint (B)">Paint</button>
        <button className={tool === 'fill' ? 'on' : ''} onClick={() => setTool('fill')} title="Fill (F)">Fill</button>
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
        </div>
        <div className="map-view">
          <div className="map-stage" style={{ width: width * cell * zoom, height: height * cell * zoom }}>
            <canvas
              ref={canvas}
              width={width * cell}
              height={height * cell}
              style={{ width: width * cell * zoom, height: height * cell * zoom }}
              onPointerDown={down}
              onPointerMove={move}
              onPointerUp={up}
              onPointerCancel={up}
              onPointerLeave={() => setStatus('')}
              onContextMenu={(e) => e.preventDefault()}
              tabIndex={0}
            />
            {grid && <div className="map-grid" style={{ backgroundSize: `${cell * zoom}px ${cell * zoom}px` }} />}
          </div>
        </div>
      </div>
      <div className="map-status note">{status || (maps.current ? ' ' : 'asking the converter…')}</div>
    </div>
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
