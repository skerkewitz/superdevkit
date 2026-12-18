/**
 * The Maps view's panel at the right, its fourth stage (ADR-6HBMHPER): the settings of the chosen kind of cell
 * (how it is drawn: a block, rules of auto-tiling, 16 edges), of the chosen type of object, of the picture
 * behind; the level file's pictures; its colours; the levels and the numbers every level has. Every change is one
 * step of undo (`Maps.edit`), and the server's verdict on the file stays the judge, as for painting. What the
 * format is: tools/map_lab.md.
 */
import { useEffect, useMemo, useRef, useState } from 'react';
import type { Api } from './api';
import type { Maps } from './MapLab';
import { drawBlock, Preview, SheetPicker } from './MapParts';
import {
  addChoice, addField, addSheet, addValue, aroundCells, asRules, blockCount, copyPalette, deleteChoice, deleteField, deleteKind, deleteLevel,
  deletePalette, deleteType, deleteValue, drawingOf, duplicateLevel, KIND_KEYS, moveKind, moveLevel, newLevel, renameChoice, renameField,
  renameKind, renamePalette, renameType, renameValue, replaceInLevel, resizeLevel, setChar, setDrawing, setLine, setLook, setRange, setSnap,
  setValueRange, shifted, slotsOf, snesColour, takesBlocks, toggleMirror, turnNeighbour, usesOfPalette, usesOfSheet, type Rule,
} from './mapEdit';
import { inLevel, levelName, snapOf, typesOf, type Behind, type MapDoc, type MapPictureRef, type ObjectType } from './maps';

export type Panel = 'settings' | 'pictures' | 'colours' | 'level';

/** What the panels share: the document's edits, the pictures, where to say what happened. */
interface Ctx {
  maps: Maps;
  doc: MapDoc;
  cell: number;
  backdrop: string;
  /** the names of the sheets with blocks of a cell (a strip of colours has none) */
  blockSheets: string[];
  /** a sheet in a palette's colours (its own when none), as the open level shows it */
  sheetImage: (sheet: string, palette?: string) => HTMLCanvasElement | null;
  drawPicture: (g: CanvasRenderingContext2D, p: MapPictureRef, px: number, py: number) => void;
  /** the colours of a palette name: the file's, or a sheet's own; null without */
  colours: (name: string) => string[] | null;
  /** runs `f` as one edit; a message it returns says why it is not possible, and nothing changes */
  run: (f: (d: MapDoc) => unknown, done?: string) => boolean;
  say: (s: string) => void;
}

/** A setting with its name before it; `take` gets the new value when Enter or leaving the field ends the typing. */
function Field({ label, value, take, type, min, max, step, options, aria }: {
  label: string; value: string | number | boolean; take: (v: string | number | boolean) => void;
  type?: 'text' | 'number' | 'color'; min?: number; max?: number; step?: number | 'any';
  options?: [string, string][]; aria?: string;
}) {
  if (typeof value === 'boolean') {
    return (
      <label className="map-value map-check">
        <input type="checkbox" checked={value} onChange={(e) => take(e.target.checked)} aria-label={aria ?? label} />
        <span>{label}</span>
      </label>
    );
  }
  if (options) {
    return (
      <label className="map-value">
        <span>{label}</span>
        <select value={String(value)} onChange={(e) => take(e.target.value)} aria-label={aria ?? label}>
          {options.map(([v, t]) => <option key={v} value={v}>{t}</option>)}
        </select>
      </label>
    );
  }
  const kind = type ?? (typeof value === 'number' ? 'number' : 'text');
  const commit = (input: HTMLInputElement) => {
    const raw = input.value.trim();
    const v = kind === 'number' ? Number(raw) : raw;
    if (kind === 'number' && (raw === '' || Number.isNaN(v))) {
      input.value = String(value);
      return;
    }
    if (v !== value) take(v);
  };
  return (
    <label className="map-value">
      <span>{label}</span>
      {kind === 'color' ? (
        <input type="color" value={String(value)} onChange={(e) => take(e.target.value)} aria-label={aria ?? label} />
      ) : (
        <input key={`${label}/${value}`} type={kind} defaultValue={value as string | number} min={min} max={max} step={step} aria-label={aria ?? label}
          autoComplete="off"
          onKeyDown={(e) => { if (e.key === 'Enter') commit(e.currentTarget); }}
          onBlur={(e) => commit(e.currentTarget)} />
      )}
    </label>
  );
}

/** A block of a sheet as a small picture. */
function BlockThumb({ ctx, sheet, palette, block }: { ctx: Ctx; sheet: string; palette?: string; block: number }) {
  const s = ctx.sheetImage(sheet, palette);
  return <Preview size={ctx.cell} draw={(g) => {
    g.fillStyle = ctx.backdrop;
    g.fillRect(0, 0, ctx.cell, ctx.cell);
    if (s) drawBlock(g, s, block, 0, 0, ctx.cell);
  }} />;
}

interface SettingsProps {
  maps: Maps;
  api: Api;
  panel: Panel;
  layer: 'objects' | 'level' | 'behind';
  kind: number;
  onKind: (i: number) => void;
  type: string | null;
  onType: (t: string | null) => void;
  picture: number;
  cell: number;
  backdrop: string;
  blockSheets: string[];
  sheetImage: (sheet: string, palette?: string) => HTMLCanvasElement | null;
  drawPicture: (g: CanvasRenderingContext2D, p: MapPictureRef, px: number, py: number) => void;
  onStatus: (s: string) => void;
}

export function MapSettings(p: SettingsProps) {
  const { maps } = p;
  const doc = maps.doc!;
  const ctx: Ctx = {
    maps, doc, cell: p.cell, backdrop: p.backdrop, blockSheets: p.blockSheets, sheetImage: p.sheetImage, drawPicture: p.drawPicture,
    colours: (name) => doc.palettes?.[name] ?? maps.pictures.get(name)?.colours?.slice(0, 16) ?? null,
    say: p.onStatus,
    run: (f, done) => {
      const wrong = f(structuredClone(doc));
      if (typeof wrong === 'string') {
        p.onStatus(`Not possible: ${wrong}.`);
        return false;
      }
      maps.edit((d) => { f(d); });
      if (done) p.onStatus(done);
      return true;
    },
  };
  return (
    <div className="map-settings" aria-label="Settings">
      {p.panel === 'settings' && p.layer === 'level' && <KindSettings ctx={ctx} i={Math.min(p.kind, doc.kinds.length - 1)} onKind={p.onKind} />}
      {p.panel === 'settings' && p.layer === 'objects' && p.type !== null && typesOf(doc)[p.type] && <TypeSettings ctx={ctx} type={p.type} onType={p.onType} />}
      {p.panel === 'settings' && p.layer === 'objects' && (p.type === null || !typesOf(doc)[p.type]) && <p className="note">Add a type of object at the left.</p>}
      {p.panel === 'settings' && p.layer === 'behind' && <BehindSettings ctx={ctx} picture={p.picture} />}
      {p.panel === 'pictures' && <Pictures ctx={ctx} api={p.api} />}
      {p.panel === 'colours' && <Colours ctx={ctx} />}
      {p.panel === 'level' && <Levels ctx={ctx} />}
    </div>
  );
}

// --- the kind of cell -----------------------------------------------------------------------------------------

const DRAWINGS: [string, string][] = [
  ['nothing', 'nothing (the backdrop)'], ['block', 'one block'], ['rules', 'rules of auto-tiling'], ['edges', '16 edges, a tile each'],
];

function KindSettings({ ctx, i, onKind }: { ctx: Ctx; i: number; onKind: (i: number) => void }) {
  const { doc } = ctx;
  const k = doc.kinds[i];
  const how = drawingOf(k);
  const sheet = typeof k.sheet === 'string' ? k.sheet : undefined;
  const firstSheet = sheet ?? ctx.blockSheets[0];
  const tilesAcross = (s: string | undefined) => (s ? Math.floor((ctx.maps.pictures.get(s)?.width ?? 0) / 8) : 0);
  const own = [...new Set(doc.kinds.flatMap((o) => Object.keys(o).filter((n) => !KIND_KEYS.includes(n) && typeof o[n] === 'boolean')))];
  const paletteNames = [...ctx.blockSheets.filter((n) => ctx.colours(n)), ...Object.keys(doc.palettes ?? {})];
  const options = (how === 'three' ? [['three', 'a top, a middle and a bottom block'] as [string, string]] : how === 'tiles' ? [['tiles', 'tiles of its own'] as [string, string]] : [])
    .concat(DRAWINGS);
  const draw = (to: string) => {
    if (!firstSheet && to !== 'nothing') {
      ctx.say('There is no picture with blocks yet: Pictures adds one.');
      return;
    }
    ctx.run((d) => {
      const kk = d.kinds[i];
      const rules = asRules(kk, d.cell, tilesAcross(firstSheet));
      if (to === 'rules') setDrawing(kk, 'rules', firstSheet, rules ?? [{ around: '??? ?+? ???', blocks: [0] }]);
      else if (to === 'block') setDrawing(kk, 'block', firstSheet, rules?.[0]?.blocks[0] ?? 0);
      else if (to === 'edges') setDrawing(kk, 'edges', firstSheet, 0);
      else setDrawing(kk, 'nothing', undefined, 0);
    });
  };
  return (
    <>
      <div className="sidebar-title">Kind of cell</div>
      <Field label="Name" value={k.name} take={(v) => ctx.run((d) => renameKind(d, i, String(v)))} />
      <Field label="Character" value={k.char} take={(v) => ctx.run((d) => setChar(d, i, String(v) || ' '))} />
      <Field label="Only once in a level" value={!!k.unique} take={(v) => ctx.run((d) => { if (v) d.kinds[i].unique = true; else delete d.kinds[i].unique; })} />
      {own.map((n) => <Field key={n} label={n} value={!!k[n]} take={(v) => ctx.run((d) => { d.kinds[i][n] = v; })} />)}
      {sheet && (
        <Field label="Colours" value={typeof k.palette === 'string' ? k.palette : ''} options={[['', 'as in its picture'], ...paletteNames.filter((n) => n !== sheet).map((n): [string, string] => [n, n])]}
          take={(v) => ctx.run((d) => { if (v) d.kinds[i].palette = v; else delete d.kinds[i].palette; })} />
      )}
      <div className="toolbar map-buttons">
        <button onClick={() => { ctx.run((d) => moveKind(d, i, i - 1)); onKind(i - 1); }} disabled={i === 0} title="Earlier in the list: the first kind is what erasing leaves">↑</button>
        <button onClick={() => { ctx.run((d) => moveKind(d, i, i + 1)); onKind(i + 1); }} disabled={i === doc.kinds.length - 1} title="Later in the list">↓</button>
        <span className="grow" />
        <button disabled={i === 0} title={i === 0 ? 'The first kind is what erasing leaves' : 'Its cells become the first kind'} onClick={() => {
          let n = 0;
          if (ctx.run((d) => { n = deleteKind(d, i); })) {
            ctx.say(`${k.name} is deleted${n ? `; ${n} cells are ${doc.kinds[0].name} now. Undo brings them back.` : '.'}`);
            onKind(Math.max(0, i - 1));
          }
        }}>Delete</button>
      </div>
      <p className="note">The order of the kinds is their numbers in the game’s header: a game that counts on a number needs its code changed with it.</p>
      <div className="sidebar-title">Drawn with</div>
      <Field label="How" value={how} options={options} take={(v) => draw(String(v))} aria="How it is drawn" />
      {(how === 'block' || how === 'edges' || how === 'rules') && sheet && (
        <Field label="Sheet" value={sheet} options={ctx.blockSheets.map((n): [string, string] => [n, n])} take={(v) => ctx.run((d) => {
          const kk = d.kinds[i], s = String(v), pic = ctx.maps.pictures.get(s);
          const room = pic ? blockCount(pic.width, pic.height, d.cell) : 1;
          kk.sheet = s;
          if (Array.isArray(kk.blocks)) kk.blocks = (kk.blocks as number[]).map((b) => (b < room ? b : 0));
          if (Array.isArray(kk.auto)) for (const r of kk.auto as Rule[]) r.blocks = r.blocks.map((b) => (b < room ? b : 0));
          if (typeof kk.edges === 'number' && pic && kk.edges + 16 > (pic.width / 8) * (pic.height / 8)) kk.edges = 0;
        })} />
      )}
      {how === 'block' && sheet && (() => {
        const across = Math.floor((ctx.maps.pictures.get(sheet)?.width ?? 0) / ctx.cell) || 1, b = (k.blocks as number[])[0];
        return <SheetPicker sheet={ctx.sheetImage(sheet, k.palette as string | undefined)} cell={ctx.cell} single
          stamp={{ x: b % across, y: Math.floor(b / across), w: 1, h: 1 }}
          onStamp={(s) => ctx.run((d) => { d.kinds[i].blocks = [s.y * across + s.x]; })} />;
      })()}
      {how === 'edges' && sheet && (() => {
        const across = tilesAcross(sheet) || 1, t = k.edges as number;
        const marks = Array.from({ length: 16 }, (_, n) => ({ x: (t + n) % across, y: Math.floor((t + n) / across), w: 1, h: 1 }));
        return <>
          <SheetPicker sheet={ctx.sheetImage(sheet, k.palette as string | undefined)} cell={8} single stamp={null} marks={marks}
            onStamp={(s) => ctx.run((d) => { d.kinds[i].edges = s.y * across + s.x; })} />
          <p className="note">Click the first of 16 tiles of 8 x 8 pixels, in reading order: each tile of a cell takes this one plus 1 when the tile above is of the same kind, 2 right, 4 below, 8 left (CatchMe’s walls). The game draws them itself: the header has no looks for such a kind.</p>
        </>;
      })()}
      {how === 'three' && <p className="note">A top block where the kind begins, a bottom one where it ends, the middle one between. “Rules of auto-tiling” turns them into rules that draw the same, to change.</p>}
      {how === 'tiles' && <p className="note">Its own 8 x 8 tiles; {asRules(k, ctx.cell, tilesAcross(sheet)) ? '“rules” or “one block” keeps how it looks.' : 'they are not one block of the sheet, so a change draws it anew.'}</p>}
      {how === 'rules' && sheet && <RulesEditor ctx={ctx} i={i} sheet={sheet} />}
    </>
  );
}

const NEIGHBOURS = ['above left', 'above', 'above right', 'left', 'itself', 'right', 'below left', 'below', 'below right'];
const MEANS: Record<string, string> = { '?': 'anything', '+': 'joins', '-': 'does not join' };

function RulesEditor({ ctx, i, sheet }: { ctx: Ctx; i: number; sheet: string }) {
  const k = ctx.doc.kinds[i];
  const rules = k.auto as Rule[];
  const [chosen, setChosen] = useState(0);
  const r = Math.min(chosen, rules.length - 1);
  const across = Math.floor((ctx.maps.pictures.get(sheet)?.width ?? 0) / ctx.cell) || 1;
  const edit = (f: (rs: Rule[]) => void) => ctx.run((d) => f(d.kinds[i].auto as Rule[]));
  const palette = k.palette as string | undefined;
  return (
    <>
      <SheetPicker sheet={ctx.sheetImage(sheet, palette)} cell={ctx.cell} single stamp={null}
        marks={rules[r].blocks.map((b) => ({ x: b % across, y: Math.floor(b / across), w: 1, h: 1 }))}
        onStamp={(s, add) => edit((rs) => {
          const b = s.y * across + s.x;
          if (add) rs[r].blocks.push(b); else rs[r].blocks = [b];
        })} />
      <p className="note">Click a block: the chosen rule draws it. Shift+click: one more, and the cells get them at random. The first rule that fits a cell draws it.</p>
      {rules.map((rule, n) => {
        const cells = aroundCells(rule.around);
        return (
          <div key={n} className={`map-rule${n === r ? ' chosen' : ''}`} onClick={() => setChosen(n)} data-rule={n}>
            <div className="map-around">
              {cells.map((c, j) => (
                <button key={j} data-is={c} disabled={j === 4} title={`${NEIGHBOURS[j]}: ${MEANS[c] ?? c}`} aria-label={`${NEIGHBOURS[j]}: ${MEANS[c] ?? c}`}
                  onClick={(e) => { e.stopPropagation(); setChosen(n); edit((rs) => turnNeighbour(rs[n], j)); }}
                  onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); setChosen(n); edit((rs) => turnNeighbour(rs[n], j, 2)); }}>
                  {j === 4 ? '●' : c === '?' ? '' : c === '+' ? '+' : '−'}
                </button>
              ))}
            </div>
            <div className="map-variants">
              {rule.blocks.map((b, j) => (
                <button key={j} title={rule.blocks.length > 1 ? `Block ${b}: click to take it out` : `Block ${b}`}
                  onClick={(e) => { e.stopPropagation(); setChosen(n); if (rule.blocks.length > 1) edit((rs) => { rs[n].blocks.splice(j, 1); }); }}>
                  <BlockThumb ctx={ctx} sheet={sheet} palette={palette} block={b} />
                </button>
              ))}
            </div>
            <div className="map-moves">
              <button className={(rule.mirror ?? '').includes('x') ? 'on' : ''} aria-pressed={(rule.mirror ?? '').includes('x')} title="Also mirrored, left to right"
                onClick={(e) => { e.stopPropagation(); edit((rs) => toggleMirror(rs[n], 'x')); }}>↔</button>
              <button className={(rule.mirror ?? '').includes('y') ? 'on' : ''} aria-pressed={(rule.mirror ?? '').includes('y')} title="Also mirrored, top to bottom"
                onClick={(e) => { e.stopPropagation(); edit((rs) => toggleMirror(rs[n], 'y')); }}>↕</button>
              <span className="grow" />
              <button disabled={n === 0} title="Earlier" onClick={(e) => { e.stopPropagation(); edit((rs) => rs.splice(n - 1, 0, ...rs.splice(n, 1))); setChosen(n - 1); }}>↑</button>
              <button disabled={n === rules.length - 1} title="Later" onClick={(e) => { e.stopPropagation(); edit((rs) => rs.splice(n + 1, 0, ...rs.splice(n, 1))); setChosen(n + 1); }}>↓</button>
              <button disabled={rules.length === 1} title="Delete the rule" onClick={(e) => { e.stopPropagation(); edit((rs) => { rs.splice(n, 1); }); }}>×</button>
            </div>
          </div>
        );
      })}
      <div className="toolbar map-buttons">
        <button onClick={() => edit((rs) => { rs.splice(r, 0, { around: '?-? -+? ???', blocks: [rs[r].blocks[0]] }); })}
          title="A corner, before the chosen rule so that it counts first">+ Rule</button>
      </div>
      <details className="map-joins">
        <summary>Joins also{Array.isArray(k.joins) && k.joins.length ? ` (${k.joins.length})` : ''}</summary>
        {ctx.doc.kinds.filter((o) => o !== k).map((o) => (
          <label key={o.name} className="map-value map-check">
            <input type="checkbox" checked={Array.isArray(k.joins) && (k.joins as string[]).includes(o.name)} onChange={(e) => ctx.run((d) => {
              const kk = d.kinds[i], on = e.target.checked;
              const names = d.kinds.map((x) => x.name).filter((n) => (n === o.name ? on : Array.isArray(kk.joins) && (kk.joins as string[]).includes(n)));
              if (names.length) kk.joins = names; else delete kk.joins;
            })} />
            <span>{o.name}</span>
          </label>
        ))}
      </details>
    </>
  );
}

// --- the type of object ---------------------------------------------------------------------------------------

function LookFields({ ctx, pic, take, palette }: {
  ctx: Ctx; pic: MapPictureRef; take: (f: (p: MapPictureRef) => void) => void; palette: boolean;
}) {
  const sheet = pic.sheet;
  const across = sheet ? Math.floor((ctx.maps.pictures.get(sheet)?.width ?? 0) / ctx.cell) || 1 : 1;
  const [w, h] = pic.size ?? [1, 1];
  const others = [...ctx.blockSheets, ...Object.keys(ctx.doc.sheets ?? {})].filter((n, i, all) => n !== sheet && all.indexOf(n) === i && ctx.colours(n));
  return (
    <>
      <Field label="Picture" value={sheet ?? ''} options={[['', 'none'], ...ctx.blockSheets.map((n): [string, string] => [n, n])]}
        take={(v) => take((p) => setLook(p, v ? String(v) : null))} aria="Sheet" />
      {sheet && <>
        <SheetPicker sheet={ctx.sheetImage(sheet, pic.palette)} cell={ctx.cell}
          stamp={{ x: (pic.block ?? 0) % across, y: Math.floor((pic.block ?? 0) / across), w, h }}
          onStamp={(s) => take((p) => setLook(p, sheet, s.y * across + s.x, [s.w, s.h]))} />
        <p className="note">Click its block, or drag over several for a larger picture.</p>
        {palette && <Field label="Colours" value={pic.palette ?? ''} options={[['', 'as in its picture'], ...others.map((n): [string, string] => [n, `as in ${n}`])]}
          take={(v) => take((p) => { if (v) p.palette = String(v); else delete p.palette; })} />}
      </>}
    </>
  );
}

function TypeSettings({ ctx, type, onType }: { ctx: Ctx; type: string; onType: (t: string | null) => void }) {
  const t = typesOf(ctx.doc)[type];
  const [choice, setChoice] = useState<[string, string] | null>(null);
  const [sx, sy] = snapOf(t);
  const editType = (f: (t: ObjectType, d: MapDoc) => unknown) => ctx.run((d) => f(typesOf(d)[type], d));
  return (
    <>
      <div className="sidebar-title">Type of object</div>
      <Field label="Name" value={type} take={(v) => { if (ctx.run((d) => renameType(d, type, String(v)))) onType(String(v)); }} />
      {t.line ? (
        <Field label="Grid, pixels" value={sx} min={1} step={1} take={(v) => editType((tt) => setSnap(tt, Number(v), Number(v)))} />
      ) : <>
        <Field label="Grid across" value={sx} min={1} step={1} take={(v) => editType((tt) => setSnap(tt, Number(v), sy))} />
        <Field label="Grid down" value={sy} min={1} step={1} take={(v) => editType((tt) => setSnap(tt, sx, Number(v)))} />
      </>}
      <Field label="At least" value={t.count?.[0] ?? 0} min={0} step={1} take={(v) => editType((tt) => {
        const n = Number(v);
        if (!Number.isInteger(n) || n < 0) return 'a whole number, 0 or more';
        tt.count = [n, Math.max(n, tt.count?.[1] ?? 9999)];
      })} />
      <Field label="At most" value={t.count?.[1] ?? 9999} min={0} step={1} take={(v) => editType((tt) => {
        const n = Number(v);
        if (!Number.isInteger(n) || n < 0) return 'a whole number, 0 or more';
        tt.count = [Math.min(n, tt.count?.[0] ?? 0), n];
      })} />
      <Field label="A line across the level" value={!!t.line} take={(v) => ctx.run((d) => setLine(d, type, !!v))} />
      {!t.line && !t.picture && <LookFields ctx={ctx} pic={t} palette take={(f) => editType((tt) => f(tt))} />}
      {Object.entries(t.fields ?? {}).map(([name, f]) => (
        <div key={name} className="map-field">
          <div className="map-field-head">
            <Field label="Field" value={name} take={(v) => ctx.run((d) => renameField(d, type, name, String(v)))} aria={`Field ${name}`} />
            <button title={`Delete the field ${name}`} onClick={() => ctx.run((d) => deleteField(d, type, name))}>×</button>
          </div>
          {Array.isArray(f) ? <>
            <Field label="Smallest" value={f[0]} step={1} take={(v) => ctx.run((d) => setRange(d, type, name, 0, Number(v)))} aria={`Smallest ${name}`} />
            <Field label="Largest" value={f[1]} step={1} take={(v) => ctx.run((d) => setRange(d, type, name, 1, Number(v)))} aria={`Largest ${name}`} />
          </> : <>
            {Object.entries(f).map(([c, pic]) => {
              const on = choice?.[0] === name && choice[1] === c;
              const [w, h] = pic.size ?? [1, 1];
              return (
                <div key={c} className={`map-choice${on ? ' chosen' : ''}`}>
                  <div className="map-choice-head" onClick={() => setChoice(on ? null : [name, c])} data-choice={c}>
                    <Preview size={Math.max(w, h) * ctx.cell} draw={(g) => {
                      g.fillStyle = ctx.backdrop;
                      g.fillRect(0, 0, Math.max(w, h) * ctx.cell, Math.max(w, h) * ctx.cell);
                      ctx.drawPicture(g, pic, 0, 0);
                    }} />
                    <span className="map-kind-name">{c}</span>
                    <button title={`Delete the choice ${c}`} disabled={Object.keys(f).length === 1} onClick={(e) => {
                      e.stopPropagation();
                      let n: number | string = 0;
                      if (ctx.run((d) => (n = deleteChoice(d, type, name, c)))) ctx.say(`${c} is deleted${n ? `; ${n} objects have another choice now.` : '.'}`);
                    }}>×</button>
                  </div>
                  {on && <>
                    <Field label="Name" value={c} take={(v) => { if (ctx.run((d) => renameChoice(d, type, name, c, String(v)))) setChoice([name, String(v)]); }} aria={`Choice ${c}`} />
                    <LookFields ctx={ctx} pic={pic} palette take={(g) => ctx.run((d) => {
                      const ff = typesOf(d)[type].fields?.[name];
                      if (ff && !Array.isArray(ff)) g(ff[c]);
                    })} />
                  </>}
                </div>
              );
            })}
            <div className="toolbar map-buttons">
              <button onClick={() => {
                let made = '';
                if (ctx.run((d) => { made = addChoice(d, type, name); })) setChoice([name, made]);
              }}>+ Choice</button>
            </div>
            <Field label="Is the object’s picture" value={t.picture === name} take={(v) => editType((tt) => { if (v) tt.picture = name; else delete tt.picture; })} aria={`Picture ${name}`} />
          </>}
        </div>
      ))}
      <div className="toolbar map-buttons">
        <button onClick={() => ctx.run((d) => { addField(d, type, 'number'); })}>+ Number</button>
        <button onClick={() => ctx.run((d) => { addField(d, type, 'choice'); })}>+ Choices</button>
        <span className="grow" />
        <button title="With its objects" onClick={() => {
          let n = 0;
          if (ctx.run((d) => { n = deleteType(d, type); })) {
            ctx.say(`${type} is deleted${n ? ` with ${n} objects. Undo brings them back.` : '.'}`);
            onType(null);
          }
        }}>Delete {type}</button>
      </div>
      <p className="note">A new type or choice does nothing in the game until the game knows it: a kind of actor that spawns from it, or the game’s own code.</p>
    </>
  );
}

// --- the picture behind ---------------------------------------------------------------------------------------

function BehindSettings({ ctx, picture }: { ctx: Ctx; picture: number }) {
  const b = ctx.doc.behind as Behind | undefined;
  if (!b) return <p className="note">This level file has no layer behind: “+ Layer behind” at the left adds one.</p>;
  const n = Math.min(picture, b.pictures.length - 1), p = b.pictures[n];
  const names = [...ctx.blockSheets.filter((s) => ctx.colours(s)), ...Object.keys(ctx.doc.palettes ?? {})].filter((s) => s !== p.sheet);
  return (
    <>
      <div className="sidebar-title">Picture behind: {p.sheet}{n ? `, from cell ${p.from}` : ''}</div>
      <Field label="Colours" value={p.palette ?? ''} options={[['', 'as in its picture'], ...names.map((s): [string, string] => [s, s])]}
        take={(v) => ctx.run((d) => { const q = (d.behind as Behind).pictures[n]; if (v) q.palette = String(v); else delete q.palette; })} />
      <p className="note">Its speed, its size and its blocks are at the left; its colours in a level, in Colours.</p>
    </>
  );
}

// --- pictures -------------------------------------------------------------------------------------------------

function Pictures({ ctx, api }: { ctx: Ctx; api: Api }) {
  const { doc } = ctx;
  const [files, setFiles] = useState<{ folders: string[]; sprites: string[]; pictures: { path: string; width: number; height: number; indexed: boolean }[] } | null>(null);
  const [add, setAdd] = useState('');
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    let live = true;
    api.pixelFiles().then((f) => { if (live) setFiles(f); }).catch((e) => ctx.say((e as Error).message));
    return () => { live = false; };
    // (read again when a sheet is added: a picture from elsewhere is new in the project)
  }, [api, doc.sheets]);
  const used = Object.values(doc.sheets ?? {});
  const free = (files?.pictures ?? []).filter((p) => !used.includes(p.path) && p.height > 1);
  // a sprite file is a sheet too: its shown layers flattened (ADR-6HFKQTGA)
  const freeSprites = (files?.sprites ?? []).filter((p) => !used.includes(p));
  const take = (file: string) => {
    let name = '';
    if (ctx.run((d) => { name = addSheet(d, file); })) ctx.say(`${name} is added. Now choose its blocks: for a kind of cell, a type of object or the layer behind.`);
  };
  const upload = async (list: FileList) => {
    const folder = files?.folders[0] ?? 'assets';
    for (const f of [...list]) {
      if (!/\.png$/i.test(f.name)) {
        ctx.say(`${f.name} is no PNG.`);
        continue;
      }
      const path = `${folder.replace(/\/$/, '')}/${f.name}`;
      if (files?.pictures.some((p) => p.path === path) && !window.confirm(`${path} is there already. Overwrite it?`)) continue;
      try {
        await api.write(path, new Uint8Array(await f.arrayBuffer()));
      } catch (e) {
        ctx.say(`${path} was not written: ${(e as Error).message}`);
        return;
      }
      if (!used.includes(path)) take(path);
    }
  };
  return (
    <>
      <div className="sidebar-title">Pictures</div>
      <p className="note">The sheets the kinds, the objects and the layer behind take their blocks from. Colour 0 of the first is the backdrop.</p>
      {(ctx.maps.looks?.sheets ?? []).filter((s) => Object.hasOwn(doc.sheets ?? {}, s.name)).map((s) => {
        const uses = usesOfSheet(doc, s.name), img = ctx.sheetImage(s.name);
        const notes = [
          ...(s.palette ? [] : ['It has no palette: the build needs an indexed PNG.']),
          ...((s.width % 8 || s.height % 8) && takesBlocks(doc, s.name) ? [`${s.width} x ${s.height} is no multiple of 8, and its blocks become tiles.`] : []),
        ];
        return (
          <div key={s.name} className="map-picture" data-name={s.name}>
            <div className="map-field-head">
              <strong>{s.name}</strong>
              <span className="grow" />
              <button disabled={uses.length > 0} title={uses.length ? `Used by ${uses.join(', ')}` : 'Take it out of this level file; the picture stays in the project'}
                onClick={() => ctx.run((d) => { delete d.sheets![s.name]; })}>×</button>
            </div>
            {img && <Preview size={Math.max(s.width, s.height)} draw={(g) => {
              g.fillStyle = ctx.backdrop;
              g.fillRect(0, 0, s.width, s.height);
              g.drawImage(img, 0, 0);
            }} />}
            <p className="note">{s.file}, {s.width} x {s.height}{uses.length ? `; used by ${uses.join(', ')}` : ''}</p>
            {notes.map((n) => <p key={n} className="bad note">{n}</p>)}
          </div>
        );
      })}
      <div className="sidebar-title">Add a picture</div>
      <label className="map-value">
        <span>From the project</span>
        <select value={add} onChange={(e) => setAdd(e.target.value)} aria-label="A picture of the project">
          <option value="">{free.length + freeSprites.length ? 'choose one' : 'every picture is here already'}</option>
          {free.map((p) => <option key={p.path} value={p.path}>{p.path}{p.indexed ? '' : ' (no palette)'}</option>)}
          {freeSprites.map((p) => <option key={p} value={p}>{p} (sprite file)</option>)}
        </select>
      </label>
      <div className="toolbar map-buttons">
        <button disabled={!add} onClick={() => { take(add); setAdd(''); }}>Add it</button>
        <button onClick={() => input.current?.click()} title={`Copies a PNG into ${files?.folders[0] ?? 'assets'}/`}>From elsewhere…</button>
        <input ref={input} type="file" accept=".png,image/png" multiple hidden onChange={(e) => {
          const list = e.target.files;
          if (list) void upload(list).finally(() => { e.target.value = ''; });
        }} />
      </div>
      <p className="note">Keep a picture indexed, with its palette of 16 colours: the build reads that. A picture changed in a paint program shows up here at once.</p>
    </>
  );
}

// --- colours --------------------------------------------------------------------------------------------------

function Strip({ colours }: { colours: string[] }) {
  return <div className="map-strip">{colours.slice(1).map((c, i) => <i key={i} style={{ background: c }} />)}</div>;
}

function Colours({ ctx }: { ctx: Ctx }) {
  const { doc, maps } = ctx;
  const level = maps.level;
  const sheetNames = Object.keys(doc.sheets ?? {}).filter((n) => maps.pictures.get(n)?.colours);
  const names = [...sheetNames, ...Object.keys(doc.palettes ?? {})];
  const slots = slotsOf(doc, (n) => ctx.colours(n) !== null);
  const [open, setOpen] = useState<string | null>(null);
  const [marked, setMarked] = useState<ReadonlySet<number>>(new Set());
  const [shift, setShift] = useState<[number, number, number]>([0, 0, 0]);
  const swatch = open !== null && names.includes(open) ? open : slots[0] ? inLevel(doc, level, slots[0]) : names[0];
  const own = swatch !== undefined ? doc.palettes?.[swatch] : undefined;
  const shown = useMemo(() => (own && shift.some((v) => v)
    ? own.map((c, i) => ((marked.size ? marked.has(i) : i > 0) ? shifted(c, ...shift) : c)) : own), [own, shift, marked]);
  if (!names.length) return <><div className="sidebar-title">Colours</div><p className="note">There is no picture with a palette yet: Pictures adds one.</p></>;
  const choose = (n: string) => {
    setOpen(n);
    setMarked(new Set());
    setShift([0, 0, 0]);
  };
  const commitShift = () => {
    if (!own || !shown || !shift.some((v) => v)) return;
    const list = shown;
    setShift([0, 0, 0]);
    ctx.run((d) => { d.palettes![swatch!] = list; });
  };
  const one = marked.size === 1 ? [...marked][0] : null;
  return (
    <>
      <div className="sidebar-title">Colours of {levelName(doc, level)}</div>
      <p className="note">On the SNES a tile holds numbers and a palette of 16 says what they mean: the same tiles in other colours are another place, for 32 bytes. Another level can have other palettes for the same pictures.</p>
      {slots.map((slot) => {
        const now = inLevel(doc, level, slot);
        return (
          <div key={slot} className="map-slot" data-slot={slot}>
            <Field label={slot} value={now} options={names.map((n): [string, string] => [n, n === slot ? 'its own' : n])} aria={`Colours of ${slot}`}
              take={(v) => { choose(String(v)); ctx.run((d) => replaceInLevel(d, level, slot, String(v))); }} />
            <Strip colours={ctx.colours(now) ?? []} />
            <button onClick={() => {
              if (doc.palettes?.[now]) {
                choose(now);
                return;
              }
              let name = '';
              if (ctx.run((d) => { name = copyPalette(d, now, ctx.colours(now) ?? []); replaceInLevel(d, level, slot, name); })) {
                choose(name);
                ctx.say(`This level has its own colours for ${slot} now: ${name}.`);
              }
            }}>Change these</button>
          </div>
        );
      })}
      <div className="sidebar-title">Palette</div>
      <Field label="Palette" value={swatch ?? ''} options={names.map((n): [string, string] => [n, doc.palettes?.[n] ? n : `${n} (picture)`])} take={(v) => choose(String(v))} />
      {own && shown ? <>
        <Field label="Name" value={swatch!} take={(v) => { if (ctx.run((d) => renamePalette(d, swatch!, String(v)))) choose(String(v)); }} aria="Name of the palette" />
        <p className="note">{usesOfPalette(doc, swatch!).length ? `Used by ${usesOfPalette(doc, swatch!).join('; ')}.` : 'Not used yet: choose it above, or for a kind of cell or a picture behind.'}</p>
        <div className="map-swatches">
          {shown.map((c, i) => (
            <button key={i} style={{ background: c }} aria-pressed={marked.has(i)} aria-label={`Colour ${i}`}
              title={i ? `Colour ${i}: ${c}` : 'Colour 0: transparent; the first picture’s is the backdrop'}
              onClick={() => setMarked((m) => { const n = new Set(m); if (!n.delete(i)) n.add(i); return n; })} />
          ))}
        </div>
        {one !== null && <Field label={`Colour ${one}`} type="color" value={own[one]}
          take={(v) => ctx.run((d) => { d.palettes![swatch!] = own.map((c, i) => (i === one ? snesColour(String(v)) : c)); })} />}
        <p className="note">{marked.size ? 'The sliders change the marked colours.' : 'The sliders change all colours but 0. Click colours to change only those.'} Every colour becomes one the SNES has.</p>
        {(['Hue', 'Saturation', 'Brightness'] as const).map((name, j) => (
          <label key={name} className="map-value">
            <span>{name}</span>
            <input type="range" min={j ? -100 : -180} max={j ? 100 : 180} step={1} value={shift[j]} aria-label={name}
              onChange={(e) => setShift((s) => s.map((v, n) => (n === j ? Number(e.target.value) : v)) as [number, number, number])}
              onPointerUp={commitShift} onKeyUp={commitShift} />
          </label>
        ))}
      </> : swatch !== undefined && <>
        <Strip colours={ctx.colours(swatch) ?? []} />
        <p className="note">The colours of the picture itself: changed in a paint program or the studio's pixel art editor, or in a copy here.</p>
      </>}
      <div className="toolbar map-buttons">
        {swatch !== undefined && <button onClick={() => {
          let name = '';
          if (ctx.run((d) => { name = copyPalette(d, swatch, ctx.colours(swatch) ?? []); })) choose(name);
        }} title="A copy with a name of its own">New from this</button>}
        {own && <button onClick={() => { ctx.run((d) => deletePalette(d, swatch!)); setOpen(null); }} title="What uses it gets its picture’s colours back">Delete</button>}
      </div>
    </>
  );
}

// --- levels and the numbers every level has -------------------------------------------------------------------

function Levels({ ctx }: { ctx: Ctx }) {
  const { doc, maps } = ctx;
  const level = maps.level, l = doc.levels[level];
  const w = l.rows[0]?.length ?? 0, h = l.rows.length;
  const [size, setSize] = useState<{ w: number; h: number; end: boolean }>({ w, h, end: false });
  useEffect(() => setSize({ w, h, end: false }), [w, h, level]);
  const [value, setValue] = useState({ name: '', min: 0, max: 255 });
  const whole = (v: number) => Number.isInteger(v) && v >= 1 && v <= 1024;
  return (
    <>
      <div className="sidebar-title">Level {levelName(doc, level)}</div>
      <Field label="Name" value={l.name ?? ''} take={(v) => ctx.run((d) => {
        const name = String(v);
        if (!name) return 'the level needs a name';
        if (d.levels.some((o, i) => i !== level && o.name === name)) return `the name ${name} is taken`;
        d.levels[level].name = name;
      })} />
      <label className="map-value"><span>Cells across</span>
        <input type="number" min={1} max={1024} value={size.w} onChange={(e) => setSize({ ...size, w: Number(e.target.value) })} aria-label="Cells across" /></label>
      <label className="map-value"><span>Cells down</span>
        <input type="number" min={1} max={1024} value={size.h} onChange={(e) => setSize({ ...size, h: Number(e.target.value) })} aria-label="Cells down" /></label>
      <Field label="Grow or cut at" value={size.end ? 'start' : 'end'} options={[['end', 'the right and the bottom'], ['start', 'the left and the top']]}
        take={(v) => setSize({ ...size, end: v === 'start' })} />
      <div className="toolbar map-buttons">
        <button disabled={size.w === w && size.h === h} onClick={() => {
          if (!whole(size.w) || !whole(size.h)) {
            ctx.say('Not possible: a level is 1 to 1024 cells across and down.');
            return;
          }
          let gone = 0;
          if (ctx.run((d) => { gone = resizeLevel(d, level, size.w, size.h, size.end ? size.w - w : 0, size.end ? size.h - h : 0); })) {
            ctx.say(gone ? `${gone} objects were outside and are gone. Undo brings them back.` : `The level is ${size.w} x ${size.h} cells now.`);
          }
        }}>Change the size</button>
      </div>
      <div className="toolbar map-buttons">
        <button onClick={() => { if (ctx.run((d) => newLevel(d, level + 1, 'level', w, h, level))) maps.setLevel(level + 1); }}
          title="An empty level of this size, after this one">+ Level</button>
        <button onClick={() => { if (ctx.run((d) => duplicateLevel(d, level))) maps.setLevel(level + 1); }}>Duplicate</button>
        <button disabled={level === 0} onClick={() => { ctx.run((d) => moveLevel(d, level, level - 1)); maps.setLevel(level - 1); }} title="Earlier">↑</button>
        <button disabled={level === doc.levels.length - 1} onClick={() => { ctx.run((d) => moveLevel(d, level, level + 1)); maps.setLevel(level + 1); }} title="Later">↓</button>
        <button disabled={doc.levels.length === 1} onClick={() => {
          if (ctx.run((d) => deleteLevel(d, level), `${levelName(doc, level)} is deleted. Undo brings it back.`)) maps.setLevel(Math.max(0, level - 1));
        }}>Delete</button>
      </div>
      <div className="sidebar-title">Numbers every level has</div>
      <p className="note">Such as the seconds a level lasts: each level gives its own at the left, within the smallest and the largest. The game reads them from the header’s list of levels.</p>
      {Object.entries(doc.values ?? {}).map(([name, [min, max]]) => (
        <div key={name} className="map-field">
          <div className="map-field-head">
            <Field label="Name" value={name} take={(v) => ctx.run((d) => renameValue(d, name, String(v)))} aria={`Number ${name}`} />
            <button title={`Delete ${name} in every level`} onClick={() => ctx.run((d) => deleteValue(d, name))}>×</button>
          </div>
          <Field label="Smallest" value={min} step={1} take={(v) => ctx.run((d) => setValueRange(d, name, 0, Number(v)))} aria={`Smallest ${name}`} />
          <Field label="Largest" value={max} step={1} take={(v) => ctx.run((d) => setValueRange(d, name, 1, Number(v)))} aria={`Largest ${name}`} />
        </div>
      ))}
      <div className="map-field">
        <label className="map-value"><span>New number</span>
          <input value={value.name} onChange={(e) => setValue({ ...value, name: e.target.value.trim() })} placeholder="seconds" aria-label="New number" /></label>
        <label className="map-value"><span>Smallest</span>
          <input type="number" value={value.min} onChange={(e) => setValue({ ...value, min: Number(e.target.value) })} aria-label="Smallest of the new number" /></label>
        <label className="map-value"><span>Largest</span>
          <input type="number" value={value.max} onChange={(e) => setValue({ ...value, max: Number(e.target.value) })} aria-label="Largest of the new number" /></label>
        <div className="toolbar map-buttons">
          <button disabled={!value.name} onClick={() => {
            if (ctx.run((d) => addValue(d, value.name, value.min, value.max), `Every level has ${value.name} now, ${value.min} to start with.`)) setValue({ name: '', min: 0, max: 255 });
          }}>+ Number</button>
        </div>
      </div>
    </>
  );
}
