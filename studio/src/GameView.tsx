/**
 * The Game view (ADR-6HDNJ4W5's files, step 4 of docs/studio-catchme-slice.md): the game's asset files as
 * pages instead of text. The explorer in the sidebar lists the game file, the scenes and the kinds of actor;
 * the page beside it shows the chosen one: a kind's fields, walk, look and spawn points, a scene's map, texts
 * and variables, the game's variables, pools and scenes; and the states and events of a kind or a scene, with a
 * drawing of the states and the rows as sentences (Rows.tsx). It works on the studio's copies of the files, the
 * ones a tab of the Project view shows as text, so the two see each other's changes and one Save writes them.
 *
 * The page decides nothing the build decides: after each change the server checks the files, the unsaved
 * texts in place of theirs, with the kit's asset compiler (server/src/game.rs), and the page shows its first
 * mistake on the row or the part it is in.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { Api, GameCheck } from './api';
import {
  assetOf, at, fieldsOf, isObject, keys, kindEvents, list, move, placeOf, readJson, renameKey, str, variableOf, variableParts, writeAsset,
  formulaNames, type Json, type JsonObject, type Model, type Place, type Read,
} from './assets';
import { Choice, Events, Formula, type RowsContext } from './Rows';
import { StateGraph } from './StateGraph';

/** A file the view works on: its text in the studio, and what is saved. */
export interface GameText {
  text: string;
  saved: string;
}

/** What the explorer and the page share. */
export interface Game {
  /** the asset files of [assets], as the server found them */
  files: string[];
  /** the server's last answer, and whether it is for the texts as they are */
  check: GameCheck | null;
  current: boolean;
  /** each file read, or why it cannot be */
  reads: Map<string, Read | string>;
  model: Model;
  path: string | null;
  open: (path: string) => void;
  /** a new text of a file, which can be undone */
  change: (path: string, text: string) => void;
  undo: () => void;
  redo: () => void;
  canUndo: boolean;
  canRedo: boolean;
}

/** The view's state: the files' copies come from App (`texts`), changes go back through `onChange`. */
export function useGame({ api, active, texts, onChange, refresh, onError }: {
  api: Api;
  /** whether the view is shown: only then does it ask the server */
  active: boolean;
  texts: Map<string, GameText>;
  onChange: (path: string, text: string) => void;
  /** rises when files changed on disk */
  refresh: number;
  onError: (message: string) => void;
}): Game {
  const [check, setCheck] = useState<GameCheck | null>(null);
  const [checkedFor, setCheckedFor] = useState<string | null>(null);
  const [path, setPath] = useState<string | null>(null);
  const history = useRef(new Map<string, { undo: string[]; redo: string[] }>());
  const [, setTick] = useState(0);

  // the unsaved texts, as the server takes them
  const dirty = useMemo(() => {
    const out: Record<string, string> = {};
    for (const [p, t] of texts) if (t.text !== t.saved) out[p] = t.text;
    return out;
  }, [texts]);
  const key = JSON.stringify(dirty);
  useEffect(() => {
    if (!active) return;
    let live = true;
    const timer = setTimeout(() => {
      api.gameCheck(JSON.parse(key) as Record<string, string>).then((c) => {
        if (!live) return;
        setCheck(c);
        setCheckedFor(key);
      }).catch((e) => live && onError(e instanceof Error ? e.message : String(e)));
    }, 300);
    return () => { live = false; clearTimeout(timer); };
  }, [api, active, key, refresh, onError]);

  const files = useMemo(() => check?.files ?? [], [check]);
  useEffect(() => {
    if (path === null && files.length) setPath(files.find((f) => f.endsWith('.game.json')) ?? files[0]);
  }, [files, path]);

  const reads = useMemo(() => {
    const out = new Map<string, Read | string>();
    for (const [p, t] of texts) {
      try {
        out.set(p, readJson(t.text));
      } catch (e) {
        out.set(p, (e as Error).message);
      }
    }
    return out;
  }, [texts]);

  const model = useMemo((): Model => {
    const m: Model = { game: null, kinds: new Map(), scenes: new Map(), anims: [], menus: check?.menus ?? null };
    const kinds: [string, JsonObject][] = [];
    for (const f of files) {
      const r = reads.get(f), a = assetOf(f);
      if (!a || !r || typeof r === 'string' || !isObject(r.value)) continue;
      if (a.kind === 'game') m.game = r.value;
      if (a.kind === 'actor') kinds.push([a.name, r.value]);
      if (a.kind === 'scene') m.scenes.set(a.name, r.value);
      if (a.kind === 'anim' || a.kind === 'sprite') m.anims.push(...keys(r.value.animations));
    }
    // the kinds in the order of the pools, as the build has them
    const order = Object.values(isObject(m.game?.pools) ? m.game.pools : {}).flatMap((p) => (isObject(p) ? list(p.kinds).map(str) : []));
    kinds.sort(([a], [b]) => rank(order, a) - rank(order, b));
    for (const [n, d] of kinds) m.kinds.set(n, d);
    return m;
  }, [files, reads, check]);

  const change = useCallback((p: string, text: string) => {
    const old = texts.get(p)?.text;
    if (old === undefined || old === text) return;
    const h = history.current.get(p) ?? { undo: [], redo: [] };
    h.undo.push(old);
    if (h.undo.length > 200) h.undo.shift();
    h.redo = [];
    history.current.set(p, h);
    onChange(p, text);
  }, [texts, onChange]);
  const step = (back: boolean) => {
    if (path === null) return;
    const h = history.current.get(path);
    const now = texts.get(path)?.text;
    const to = back ? h?.undo.pop() : h?.redo.pop();
    if (!h || to === undefined || now === undefined) return;
    (back ? h.redo : h.undo).push(now);
    onChange(path, to);
    setTick((n) => n + 1);
  };
  const h = path === null ? undefined : history.current.get(path);
  return {
    files, check, current: checkedFor === key, reads, model, path, open: setPath, change,
    undo: () => step(true), redo: () => step(false), canUndo: (h?.undo.length ?? 0) > 0, canRedo: (h?.redo.length ?? 0) > 0,
  };
}

function rank(order: string[], name: string): number {
  const i = order.indexOf(name);
  return i < 0 ? order.length : i;
}

// --- the explorer ----------------------------------------------------------------------------------------

/** The sidebar: the game file, the scenes in the game's order, the kinds of actor in the pools' order. */
export function GameExplorer({ game, dirty, api, onError }: { game: Game; dirty: ReadonlySet<string>; api: Api; onError: (m: string) => void }) {
  const { files, model, path } = game;
  const byName = (kind: string) => files.filter((f) => assetOf(f)?.kind === kind);
  const gameFile = byName('game')[0] ?? null;
  const listed = list(model.game?.scenes).map(str);
  const scenes = byName('scene').sort((a, b) => rank(listed, assetOf(a)!.name) - rank(listed, assetOf(b)!.name));
  const kindOrder = [...model.kinds.keys()];
  const actors = byName('actor').sort((a, b) => rank(kindOrder, assetOf(a)!.name) - rank(kindOrder, assetOf(b)!.name));
  const sprites = [...byName('sprite'), ...byName('anim')];
  const folder = gameFile ? gameFile.slice(0, gameFile.lastIndexOf('/') + 1) : `${(files[0] ?? 'assets/x').replace(/[^/]*$/, '')}`;

  const create = async (kind: 'scene' | 'actor') => {
    const name = window.prompt(kind === 'scene' ? 'The new scene’s name (a C name: menu, round_two):' : 'The new kind of actor’s name (a C name: bat, coin):')?.trim();
    if (!name) return;
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) return onError(`${name} is no C name: letters, digits and _, not first a digit`);
    const file = `${folder}${name}.${kind}.json`;
    if (files.includes(file)) return onError(`${file} is there already`);
    try {
      await api.write(file, writeAsset(kind === 'scene' ? { scene: 1, on: { tick: [] } } : { actor: 1 }));
      if (gameFile && model.game) {
        const t = game.reads.get(gameFile);
        if (t && typeof t !== 'string' && isObject(t.value)) {
          const doc = t.value;
          if (kind === 'scene') doc.scenes = [...list(doc.scenes), name];
          else {
            const pool = Object.values(isObject(doc.pools) ? doc.pools : {}).find(isObject);
            if (pool) pool.kinds = [...list(pool.kinds), name];
          }
          game.change(gameFile, writeAsset(doc));
        }
      }
      game.open(file);
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    }
  };

  const entry = (f: string, sub?: string) => (
    <li key={f}>
      <div className={`map-file${f === path ? ' selected' : ''}`} onClick={() => game.open(f)} title={f}>
        <span className="map-file-name">{assetOf(f)?.name}{dirty.has(f) ? ' •' : ''}</span>
        {sub && <span className="note">{sub}</span>}
      </div>
    </li>
  );
  const error = game.check?.error ? placeOf(game.check.error) : null;
  return (
    <div className="map-explorer game-explorer">
      <div className="toolbar"><span className="sidebar-title">Game</span></div>
      <div className={`game-verdict ${game.check?.error ? 'bad' : 'good'}`}>
        {!game.check ? <span className="note">checking…</span>
          : game.check.error
            ? <button className="link" onClick={() => error && files.includes(error.path) && game.open(error.path)} title={game.check.error}>✗ {error ? `${assetOf(error.path)?.name ?? error.path}: ${error.text}` : game.check.error}</button>
            : <span className="ok">✓ the build takes the files</span>}
        {!game.current && game.check && <span className="note"> (checking again…)</span>}
      </div>
      {gameFile && <ul className="map-files">{entry(gameFile, 'variables, pools, scenes')}</ul>}
      <div className="toolbar"><span className="sidebar-title">Scenes</span><button onClick={() => void create('scene')} title="A new scene">+ Scene</button></div>
      <ul className="map-files">{scenes.map((f) => entry(f, listed.includes(assetOf(f)!.name) ? undefined : 'not in the game’s scenes'))}</ul>
      <div className="toolbar"><span className="sidebar-title">Actors</span><button onClick={() => void create('actor')} title="A new kind of actor">+ Actor</button></div>
      <ul className="map-files">{actors.map((f) => entry(f, model.kinds.get(assetOf(f)!.name)?.one === true ? 'one' : undefined))}</ul>
      {sprites.length > 0 && <>
        <div className="toolbar"><span className="sidebar-title">Sprites</span></div>
        <ul className="map-files">{sprites.map((f) => entry(f, assetOf(f)?.kind === 'anim' ? 'animations of a sheet' : undefined))}</ul>
      </>}
      {files.length === 0 && game.check && <p className="note sidebar-note">No asset files: name their folders in superdevkit.toml, <code>[assets] folders = ["assets"]</code>.</p>}
    </div>
  );
}

// --- the page ----------------------------------------------------------------------------------------------

/** The page of the chosen file. */
export function GameLab({ game, dirty, onSave, onPlace, onDraw }: {
  game: Game;
  dirty: boolean;
  onSave: () => void;
  /** opens a file at a line in the Project view */
  onPlace: (path: string, line?: number) => void;
  /** opens a sprite file in a tab of the pixel art editor */
  onDraw: (path: string) => void;
}) {
  const { path, model } = game;
  const read = path ? game.reads.get(path) : undefined;
  const asset = path ? assetOf(path) : null;
  const [state, setState] = useState<string | null>(null);
  useEffect(() => setState(null), [path]);
  if (!path || !asset) return <div className="empty">Choose a file on the left.</div>;
  if (read === undefined) return <div className="empty">reading…</div>;
  const error = game.check?.error ? placeOf(game.check.error) : null;
  const mine = error && error.path === path ? error : null;
  const bar = (
    <div className="lab-bar">
      <h2>{asset.name} <span className="note">{asset.kind === 'actor' ? 'kind of actor' : asset.kind === 'scene' ? 'scene' : asset.kind === 'game' ? 'the game' : asset.kind === 'sprite' ? 'sprites' : 'animations'}</span></h2>
      <button className="primary" onClick={onSave} disabled={!dirty} title="Save (Ctrl+S)">Save</button>
      <button onClick={game.undo} disabled={!game.canUndo} title="Undo (Ctrl+Z)">↶</button>
      <button onClick={game.redo} disabled={!game.canRedo} title="Redo (Ctrl+Y)">↷</button>
      <button className="link" onClick={() => onPlace(path)}>the file as text</button>
      <span className="grow" />
      <span className="note">{path}</span>
    </div>
  );
  if (typeof read === 'string' || !isObject(read.value)) {
    return (
      <div className="lab game-lab">
        {bar}
        <div className="lab-panel"><p className="lab-errors">The file is not JSON the view can read: {typeof read === 'string' ? read : 'not an object'}.</p>
          <button className="link" onClick={() => onPlace(path, typeof read === 'string' ? Number(/line (\d+)/.exec(read)?.[1] ?? 1) : 1)}>Fix it as text</button></div>
      </div>
    );
  }
  const doc = read.value;
  const mark = mine?.line ? at(read, mine.line) : null;
  const ctx = (place: Place): RowsContext => ({
    model, place,
    edit: (f) => { f(); game.change(path, writeAsset(doc)); },
    mark: mark === doc ? null : mark,
    message: mine?.text ?? null,
  });
  // a change of another asset file (the game file's pools)
  const editOther = (other: string, f: (d: JsonObject) => void) => {
    const r = game.reads.get(other);
    if (!r || typeof r === 'string' || !isObject(r.value)) return;
    f(r.value);
    game.change(other, writeAsset(r.value));
  };
  const gameFile = game.files.find((f) => f.endsWith('.game.json')) ?? null;
  return (
    <div
      className="lab game-lab"
      tabIndex={-1}
      onKeyDown={(e) => {
        if (!(e.ctrlKey || e.metaKey)) return;
        const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
        if (e.key === 's') { e.preventDefault(); onSave(); } else if (!typing && e.key === 'z') { e.preventDefault(); game.undo(); } else if (!typing && e.key === 'y') { e.preventDefault(); game.redo(); }
      }}
    >
      {bar}
      {mine && (
        <div className="lab-panel game-error">
          <span className="lab-errors">{mine.line ? `line ${mine.line}: ` : ''}{mine.text}</span>{' '}
          <button className="link" onClick={() => onPlace(path, mine.line ?? undefined)}>show in the text</button>
        </div>
      )}
      {game.check?.error && !mine && (() => {
        const e = placeOf(game.check.error);
        return <div className="lab-panel game-error note">The build stops at another file first: {e && game.files.includes(e.path)
          ? <button className="link" onClick={() => game.open(e.path)}>{e.path}{e.line ? `:${e.line}` : ''}</button> : null} {e?.text ?? game.check.error}</div>;
      })()}
      {asset.kind === 'actor' && <ActorPage name={asset.name} doc={doc} ctx={ctx} state={state} setState={setState} gameFile={gameFile} editOther={editOther} />}
      {asset.kind === 'scene' && <ScenePage name={asset.name} doc={doc} ctx={ctx} state={state} setState={setState} />}
      {asset.kind === 'game' && <GamePage doc={doc} ctx={ctx} />}
      {(asset.kind === 'anim' || asset.kind === 'sprite') && (
        <div className="lab-panel">
          {asset.kind === 'sprite'
            ? <p className="note">{str(doc.size)} x {str(doc.size)} pixels a sprite, drawn in {list(doc.layers).length === 1 ? 'one layer' : `${list(doc.layers).length} layers`}. <button onClick={() => onDraw(path)}>Draw them</button> in the pixel art editor, with their animations.</p>
            : <p className="note">The animations of {str(doc.sheet)}, {str(doc.size)} pixels a sprite, edited as text. A sprite file (<code>*.sprite.json</code>) has its pictures and animations in the pixel art editor.</p>}
          <table className="game-table"><thead><tr><th>name</th><th>frames</th><th>ticks a frame</th></tr></thead><tbody>
            {Object.entries(isObject(doc.animations) ? doc.animations : {}).map(([n, a]) => (
              <tr key={n}><td>{n}</td><td>{isObject(a) ? list(a.frames).join(', ') : ''}</td><td>{isObject(a) ? str(a.time) || '—' : ''}</td></tr>
            ))}
          </tbody></table>
        </div>
      )}
    </div>
  );
}

/** The states of a kind or a scene: the drawing, the list, and the chosen one's settings and events. */
function States({ doc, ctx, place, state, setState, own, settings, offerOwn, offerState, what }: {
  doc: JsonObject;
  ctx: (p: Place) => RowsContext;
  place: Place;
  state: string | null;
  setState: (s: string | null) => void;
  /** the settings of the kind or scene itself, above its events */
  own?: React.ReactNode;
  settings: (st: JsonObject) => React.ReactNode;
  offerOwn: { name: string; what: string }[];
  offerState: { name: string; what: string }[];
  what: string;
}) {
  const states = keys(doc.states);
  const chosen = state !== null && isObject(doc.states) && isObject(doc.states[state]) ? doc.states[state] as JsonObject : null;
  const c = ctx({ ...place, state: chosen ? state : null });
  const add = () => {
    const name = window.prompt('The new state’s name (a C name):')?.trim();
    if (!name || !/^[A-Za-z_][A-Za-z0-9_]*$/.test(name) || states.includes(name)) return;
    c.edit(() => {
      if (!isObject(doc.states)) doc.states = {};
      (doc.states as JsonObject)[name] = {};
    });
    setState(name);
  };
  const rename = (from: string) => {
    const to = window.prompt(`A new name for the state ${from}. The rows' "go to" change with it; formulas that name it do not.`, from)?.trim();
    if (!to || to === from || !/^[A-Za-z_][A-Za-z0-9_]*$/.test(to) || states.includes(to)) return;
    c.edit(() => {
      renameKey(doc.states as JsonObject, from, to);
      const walk = (v: Json) => {
        if (Array.isArray(v)) v.forEach(walk);
        else if (isObject(v)) {
          if (v.go === from) v.go = to;
          Object.values(v).forEach(walk);
        }
      };
      walk(doc);
    });
    setState(to);
  };
  const remove = (s: string) => {
    if (!window.confirm(`Remove the state ${s} with its rows?`)) return;
    c.edit(() => {
      delete (doc.states as JsonObject)[s];
      if (keys(doc.states).length === 0) delete doc.states;
    });
    setState(null);
  };
  return (
    <div className="lab-panel">
      <div className="lab-bar"><h3>States and events</h3><span className="note">{what}</span></div>
      {states.length > 0 && <div className="state-drawing"><StateGraph doc={doc} states={states} selected={chosen ? state : null} onSelect={setState} /></div>}
      <div className="states">
        <ul className="state-list">
          <li className={chosen ? '' : 'selected'} onClick={() => setState(null)}>{states.length ? 'every state' : 'events'}</li>
          {states.map((s, i) => (
            <li key={s} className={s === state ? 'selected' : ''} onClick={() => setState(s)}>
              <span>{s}</span>{i === 0 && <span className="note"> first</span>}
            </li>
          ))}
          <li className="state-add"><button onClick={add}>+ state</button></li>
        </ul>
        <div className="state-page">
          {chosen && state ? (
            <>
              <div className="lab-bar">
                <h3>{state}</h3>
                <button onClick={() => rename(state)}>Rename</button>
                <button onClick={() => remove(state)}>Remove</button>
                <button disabled={states.indexOf(state) === 0} title="Make it the first state, the one it starts in" onClick={() => c.edit(() => {
                  const st = doc.states as JsonObject;
                  const e = Object.entries(st);
                  for (const k of Object.keys(st)) delete st[k];
                  st[state] = chosen;
                  for (const [k, v] of e) if (k !== state) st[k] = v;
                })}>Make first</button>
              </div>
              {settings(chosen)}
              <Events owner={chosen} offer={offerState} ctx={c} />
            </>
          ) : (
            <>
              {own}
              <Events owner={doc} offer={offerOwn} ctx={c} title={states.length ? 'Events in every state' : undefined} />
            </>
          )}
        </div>
      </div>
    </div>
  );
}

/** A number of a file, or nothing when the input is empty. */
function numberOf(text: string): number | null {
  return text.trim() === '' || Number.isNaN(Number(text)) ? null : Number(text);
}

/** A kind of actor. */
function ActorPage({ name, doc, ctx, state, setState, gameFile, editOther }: {
  name: string;
  doc: JsonObject;
  ctx: (p: Place) => RowsContext;
  state: string | null;
  setState: (s: string | null) => void;
  gameFile: string | null;
  editOther: (path: string, f: (d: JsonObject) => void) => void;
}) {
  const c = ctx({ kind: name });
  const { model } = c;
  const names = useMemo(() => formulaNames(model, { kind: name }), [model, name]);
  const pools = isObject(model.game?.pools) ? model.game.pools : {};
  const pool = Object.entries(pools).find(([, p]) => isObject(p) && list(p.kinds).includes(name))?.[0] ?? '';
  const walk = isObject(doc.walk) ? doc.walk : null;
  const map = model.menus?.maps.find((m) => m.name === str(walk?.map));
  const look = (owner: JsonObject, p: Place) => {
    const l = isObject(owner.look) ? owner.look : {};
    const set = (k: string, v: string) => ctx(p).edit(() => {
      if (!isObject(owner.look)) owner.look = {};
      const o = owner.look as JsonObject;
      if (v === '') delete o[k]; else o[k] = /^-?\d+$/.test(v) ? Number(v) : v;
      if (keys(o).length === 0) delete owner.look;
    });
    const n = formulaNames(model, p);
    return (
      <div className="lab-bar">
        <span className="row-word">look:</span>
        {['anim', 'frame', 'palette'].map((k) => (
          <label key={k}>{k} <Formula value={str(l[k])} names={n} placeholder={k === 'anim' ? 'an animation' : 'a number'} onChange={(v) => set(k, v)} /></label>
        ))}
      </div>
    );
  };
  const fields = isObject(doc.fields) ? doc.fields : null;
  return (
    <>
      <div className="lab-panel">
        <div className="lab-bar">
          <label title="The pool of the game file this kind's actors live in">pool <Choice value={pool} options={keys(pools)} empty="none" onChange={(v) => gameFile && editOther(gameFile, (g) => {
            for (const p of Object.values(isObject(g.pools) ? g.pools : {})) if (isObject(p)) p.kinds = list(p.kinds).filter((k) => k !== name);
            const to = isObject(g.pools) ? g.pools[v] : null;
            if (isObject(to)) to.kinds = [...list(to.kinds), name];
          })} /></label>
          <label title="The game has one actor of this kind, which formulas name by the kind's name"><input type="checkbox" checked={doc.one === true} onChange={(e) => c.edit(() => { if (e.target.checked) doc.one = true; else delete doc.one; })} /> one actor ({name}.x)</label>
          <label title="The box that touches others, from the sprite's top left corner">hitbox {Array.isArray(doc.hitbox) ? [0, 1, 2, 3].map((i) => (
            <input key={i} type="number" value={str((doc.hitbox as Json[])[i])} title={['x', 'y', 'width', 'height'][i]} onChange={(e) => c.edit(() => { (doc.hitbox as Json[])[i] = numberOf(e.target.value) ?? 0; })} />
          )) : <span className="note">the whole sprite</span>}
            <button onClick={() => c.edit(() => { if (Array.isArray(doc.hitbox)) delete doc.hitbox; else doc.hitbox = [0, 0, 16, 16]; })}>{Array.isArray(doc.hitbox) ? 'whole sprite' : 'a box'}</button>
          </label>
        </div>
      </div>
      <div className="lab-panel">
        <div className="lab-bar"><h3>Fields</h3><span className="note">what each actor of the kind keeps besides {fieldsOf(model, name).filter((f) => !fields || !(f.name in fields)).map((f) => f.name).join(', ')}</span></div>
        <table className="game-table">
          <tbody>
            {fields && Object.entries(fields).map(([f, t]) => {
              const isChoice = Array.isArray(t) && t.every((x) => typeof x === 'string');
              return (
                <tr key={f}>
                  <td><input value={f} onChange={(e) => c.edit(() => renameKey(fields, f, e.target.value.trim()))} /></td>
                  <td>
                    <select value={isChoice ? 'choice' : 'number'} onChange={(e) => c.edit(() => { fields[f] = e.target.value === 'choice' ? ['a', 'b'] : [0, 255]; })}>
                      <option value="number">a number from</option><option value="choice">one of</option>
                    </select>
                  </td>
                  <td>{isChoice
                    ? <input className="wide" value={list(t).join(', ')} onChange={(e) => c.edit(() => { fields[f] = e.target.value.split(',').map((x) => x.trim()).filter((x) => x !== ''); })} />
                    : <><input type="number" value={str(list(t)[0])} onChange={(e) => c.edit(() => { fields[f] = [numberOf(e.target.value) ?? 0, list(t)[1] ?? 0]; })} /> to <input type="number" value={str(list(t)[1])} onChange={(e) => c.edit(() => { fields[f] = [list(t)[0] ?? 0, numberOf(e.target.value) ?? 0]; })} /></>}
                  </td>
                  <td><button title="Remove the field" onClick={() => c.edit(() => { delete fields[f]; if (keys(fields).length === 0) delete doc.fields; })}>×</button></td>
                </tr>
              );
            })}
          </tbody>
        </table>
        <button onClick={() => {
          const f = window.prompt('The new field’s name (a C name):')?.trim();
          if (!f || !/^[A-Za-z_][A-Za-z0-9_]*$/.test(f)) return;
          c.edit(() => { if (!isObject(doc.fields)) doc.fields = {}; (doc.fields as JsonObject)[f] = [0, 255]; });
        }}>+ field</button>
      </div>
      <div className="lab-panel">
        <div className="lab-bar">
          <h3>Walking</h3>
          <label><input type="checkbox" checked={walk !== null} onChange={(e) => c.edit(() => { if (e.target.checked) doc.walk = { map: model.menus?.maps[0]?.name ?? '', walls: [], speed: 16 }; else delete doc.walk; })} /> walks from cell to cell of a map</label>
        </div>
        {walk && <>
          <div className="lab-bar">
            <label>map <Choice value={str(walk.map)} options={(model.menus?.maps ?? []).map((m) => m.name)} onChange={(v) => c.edit(() => { walk.map = v; })} /></label>
            <label>speed <Formula value={str(walk.speed)} names={names} placeholder="sixteenths of a pixel a tick" onChange={(v) => c.edit(() => { walk.speed = /^\d+$/.test(v) ? Number(v) : v; })} /></label>
            <label><input type="checkbox" checked={walk.wrap === true} onChange={(e) => c.edit(() => { if (e.target.checked) walk.wrap = true; else delete walk.wrap; })} /> wraps round</label>
            <label><input type="checkbox" checked={walk.stop_at_walls === true} onChange={(e) => c.edit(() => { if (e.target.checked) walk.stop_at_walls = true; else delete walk.stop_at_walls; })} /> stops at walls</label>
          </div>
          <div className="lab-bar">
            <span className="row-word">walls:</span>
            {(map?.cells ?? list(walk.walls).map(str)).map((cell) => (
              <label key={cell}><input type="checkbox" checked={list(walk.walls).includes(cell)} onChange={(e) => c.edit(() => {
                walk.walls = e.target.checked ? [...list(walk.walls), cell] : list(walk.walls).filter((w) => w !== cell);
              })} /> {cell}</label>
            ))}
          </div>
        </>}
      </div>
      <div className="lab-panel">{look(doc, { kind: name })}</div>
      <SpawnPanel name={name} doc={doc} c={c} />
      <States
        doc={doc}
        ctx={ctx}
        place={{ kind: name }}
        state={state}
        setState={setState}
        what="an actor is in one state at a time, the first when it is spawned; the events of every state run first"
        offerOwn={kindEvents(model, name)}
        offerState={kindEvents(model, name)}
        settings={(st) => (
          <>
            {walk && (
              <div className="lab-bar">
                <label>speed in this state <Formula value={str(st.speed)} names={names} placeholder="the kind's" onChange={(v) => c.edit(() => { if (v === '') delete st.speed; else st.speed = /^\d+$/.test(v) ? Number(v) : v; })} /></label>
                <span className="row-word">passes:</span>
                {list(walk.walls).map(str).map((w) => (
                  <label key={w}><input type="checkbox" checked={list(st.passes).includes(w)} onChange={(e) => c.edit(() => {
                    st.passes = e.target.checked ? [...list(st.passes), w] : list(st.passes).filter((p) => p !== w);
                    if (list(st.passes).length === 0) delete st.passes;
                  })} /> {w}</label>
                ))}
              </div>
            )}
            {look(st, { kind: name, state })}
          </>
        )}
      />
    </>
  );
}

/** Where the actors of a kind come from: types of object of level files, and what each sets. */
function SpawnPanel({ name, doc, c }: { name: string; doc: JsonObject; c: RowsContext }) {
  const { model } = c;
  const spawn = isObject(doc.spawn) ? doc.spawn : null;
  const settable = [...(isObject(doc.fields) ? Object.keys(doc.fields) : []), 'anim', 'frame', 'palette', 'shown'];
  const valueOf = (text: string): Json => (text === 'true' ? true : text === 'false' ? false : numberOf(text) ?? text);
  return (
    <div className="lab-panel">
      <div className="lab-bar"><h3>Spawn points</h3><span className="note">the objects of level files that become actors of the kind, and what each sets</span></div>
      {spawn && Object.entries(spawn).map(([map, types]) => isObject(types) && (
        <div key={map} className="spawn-map">
          <div className="lab-bar"><b>{map}</b>
            <select value="" onChange={(e) => c.edit(() => { types[e.target.value] = {}; })}>
              <option value="">+ type of object…</option>
              {(model.menus?.maps.find((m) => m.name === map)?.objects ?? []).filter((o) => !(o in types)).map((o) => <option key={o} value={o}>{o}</option>)}
            </select>
            <button onClick={() => c.edit(() => { delete spawn[map]; if (keys(spawn).length === 0) delete doc.spawn; })}>×</button>
          </div>
          {Object.entries(types).map(([t, sets]) => isObject(sets) && (
            <div key={t} className="lab-bar spawn-type">
              <span>{t}:</span>
              {Object.entries(sets).map(([k, v]) => (
                <label key={k}>{k} <input value={typeof v === 'object' ? JSON.stringify(v) : String(v)} onChange={(e) => c.edit(() => { sets[k] = valueOf(e.target.value); })} />
                  <button onClick={() => c.edit(() => { delete sets[k]; })}>×</button></label>
              ))}
              <select value="" onChange={(e) => c.edit(() => { sets[e.target.value] = e.target.value === 'shown' ? true : e.target.value === 'anim' ? model.anims[0] ?? '' : 0; })}>
                <option value="">+ sets…</option>
                {settable.filter((k) => !(k in sets)).map((k) => <option key={k} value={k}>{k}</option>)}
              </select>
              <button onClick={() => c.edit(() => { delete types[t]; })} title={`No actor of ${name} from ${t}`}>×</button>
            </div>
          ))}
        </div>
      ))}
      <select value="" onChange={(e) => c.edit(() => { if (!isObject(doc.spawn)) doc.spawn = {}; (doc.spawn as JsonObject)[e.target.value] = {}; })}>
        <option value="">+ level file…</option>
        {(model.menus?.maps ?? []).filter((m) => !spawn || !(m.name in spawn)).map((m) => <option key={m.name} value={m.name}>{m.name}</option>)}
      </select>
    </div>
  );
}

/** A scene. */
function ScenePage({ name, doc, ctx, state, setState }: {
  name: string;
  doc: JsonObject;
  ctx: (p: Place) => RowsContext;
  state: string | null;
  setState: (s: string | null) => void;
}) {
  const c = ctx({ scene: name });
  const { model } = c;
  const names = useMemo(() => formulaNames(model, { scene: name }), [model, name]);
  const map = isObject(doc.map) ? doc.map : null;
  const offerOwn = [
    { name: 'enter', what: 'when the scene is entered, after its map and texts' },
    { name: 'tick', what: 'each tick, before the state’s' },
    ...keys(model.game?.variables).concat(keys(doc.variables)).map((v) => ({ name: `change ${v}`, what: `right after a row gives ${v} a new value` })),
  ];
  const offerState = [
    { name: 'enter', what: 'when the scene goes into the state' },
    { name: 'tick', what: 'each tick in the state, after the scene’s' },
  ];
  const still = (o: JsonObject, p: Place) => (
    <label title="The animations stand on their first frame"><input type="checkbox" checked={o.still === true} onChange={(e) => ctx(p).edit(() => { if (e.target.checked) o.still = true; else delete o.still; })} /> still</label>
  );
  return (
    <>
      <div className="lab-panel">
        <div className="lab-bar">
          <h3>Map</h3>
          <label><input type="checkbox" checked={map !== null} onChange={(e) => c.edit(() => { if (e.target.checked) doc.map = { file: model.menus?.maps[0]?.name ?? '', level: 0, at: [0, 0] }; else delete doc.map; })} /> plays a level</label>
          {map && <>
            <label>of <Choice value={str(map.file)} options={(model.menus?.maps ?? []).map((m) => m.name)} onChange={(v) => c.edit(() => { map.file = v; })} /></label>
            <label>level <Formula value={str(map.level)} names={names} placeholder="0" onChange={(v) => c.edit(() => { map.level = /^\d+$/.test(v) ? Number(v) : v; })} /></label>
            <label>at <input type="number" value={str(list(map.at)[0])} onChange={(e) => c.edit(() => { map.at = [numberOf(e.target.value) ?? 0, list(map.at)[1] ?? 0]; })} />
              <input type="number" value={str(list(map.at)[1])} onChange={(e) => c.edit(() => { map.at = [list(map.at)[0] ?? 0, numberOf(e.target.value) ?? 0]; })} /> pixels</label>
            <label><input type="checkbox" checked={map.drawn !== false} onChange={(e) => c.edit(() => { if (e.target.checked) delete map.drawn; else map.drawn = false; })} /> drawn</label>
          </>}
          {still(doc, { scene: name })}
        </div>
      </div>
      <Variables owner={doc} c={c} title="The scene's variables" note="set to their start each time the scene is entered" />
      <Texts owner={doc} c={c} names={names} />
      <States
        doc={doc}
        ctx={ctx}
        place={{ scene: name }}
        state={state}
        setState={setState}
        what="the scene is in one state at a time, the first when it is entered"
        offerOwn={offerOwn}
        offerState={offerState}
        settings={(st) => (
          <>
            <div className="lab-bar">{still(st, { scene: name, state })}</div>
            <Texts owner={st} c={ctx({ scene: name, state })} names={names} />
          </>
        )}
      />
    </>
  );
}

/** The texts of a scene or a state. */
function Texts({ owner, c, names }: { owner: JsonObject; c: RowsContext; names: ReturnType<typeof formulaNames> }) {
  const texts = list(owner.text);
  const fonts = keys(c.model.game?.fonts);
  const vars = keys(c.model.game?.variables).concat([...c.model.scenes.values()].flatMap((s) => keys(s.variables)));
  return (
    <div className="lab-panel">
      <div className="lab-bar"><h3>Texts</h3><span className="note">on the screen at a tile (x, y); a number shows a variable</span></div>
      {texts.length > 0 && (
        <table className="game-table">
          <thead><tr><th>x</th><th>y</th><th>shows</th><th></th><th>font</th><th>shown while</th><th></th></tr></thead>
          <tbody>
            {texts.map((t, i) => isObject(t) && (
              <tr key={i} className={c.mark === t ? 'marked' : ''}>
                {[0, 1].map((k) => (
                  <td key={k}><input type="number" value={str(list(t.at)[k])} onChange={(e) => c.edit(() => { const a = [...list(t.at)]; a[k] = numberOf(e.target.value) ?? 0; t.at = a; })} /></td>
                ))}
                <td>
                  <select value={'number' in t ? 'number' : 'text'} onChange={(e) => c.edit(() => {
                    if (e.target.value === 'number') { delete t.text; t.number = vars[0] ?? ''; t.digits = 1; } else { delete t.number; delete t.digits; t.text = ''; }
                  })}><option value="text">the text</option><option value="number">the number</option></select>
                </td>
                <td>{'number' in t
                  ? <><Choice value={str(t.number)} options={vars} onChange={(v) => c.edit(() => { t.number = v; })} /> in <input type="number" value={str(t.digits)} onChange={(e) => c.edit(() => { t.digits = numberOf(e.target.value) ?? 1; })} /> digits</>
                  : <input className="wide" value={str(t.text)} onChange={(e) => c.edit(() => { t.text = e.target.value; })} />}</td>
                <td><Choice value={str(t.font)} options={fonts} empty={fonts[0] ? `${fonts[0]} (the first)` : 'the first'} onChange={(v) => c.edit(() => { if (v === '' || v === fonts[0]) delete t.font; else t.font = v; })} /></td>
                <td><Formula value={str(t.shown)} names={names} placeholder="always" onChange={(v) => c.edit(() => { if (v === '') delete t.shown; else t.shown = v; })} /></td>
                <td>
                  <button onClick={() => c.edit(() => move(texts, i, -1))} disabled={i === 0}>↑</button>
                  <button onClick={() => c.edit(() => { texts.splice(i, 1); if (texts.length === 0) delete owner.text; })}>×</button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {c.mark && texts.includes(c.mark as Json) && <div className="row-error">{c.message}</div>}
      <button onClick={() => c.edit(() => { owner.text = [...texts, { at: [0, 0], text: 'TEXT' }]; })}>+ text</button>
    </div>
  );
}

/** The variables of the game file or a scene. */
function Variables({ owner, c, title, note, game }: { owner: JsonObject; c: RowsContext; title: string; note: string; game?: boolean }) {
  const vars = isObject(owner.variables) ? owner.variables : null;
  return (
    <div className="lab-panel">
      <div className="lab-bar"><h3>{title}</h3><span className="note">{note}</span></div>
      {vars && keys(vars).length > 0 && (
        <table className="game-table">
          <thead><tr><th>name</th><th>from</th><th>to</th><th>start</th>{game && <><th>saved</th><th>debug menu</th></>}<th></th></tr></thead>
          <tbody>
            {Object.entries(vars).map(([n, v]) => {
              const p = variableParts(v);
              const set = (q: Partial<typeof p>) => c.edit(() => { vars[n] = variableOf({ ...p, ...q }); });
              return (
                <tr key={n} className={c.mark === v ? 'marked' : ''}>
                  <td><input value={n} onChange={(e) => c.edit(() => renameKey(vars, n, e.target.value.trim()))} /></td>
                  <td><input type="number" value={p.lo} onChange={(e) => set({ lo: numberOf(e.target.value) ?? 0 })} /></td>
                  <td><input type="number" value={p.hi} onChange={(e) => set({ hi: numberOf(e.target.value) ?? 0 })} /></td>
                  <td><input type="number" value={p.start ?? ''} placeholder={String(p.lo <= 0 && p.hi >= 0 ? 0 : p.lo > 0 ? p.lo : p.hi)} onChange={(e) => set({ start: numberOf(e.target.value) })} /></td>
                  {game && <>
                    <td><input type="checkbox" checked={p.saved} onChange={(e) => set({ saved: e.target.checked })} /></td>
                    <td><Choice value={p.debug} options={[{ value: 'toggle', label: 'a switch' }, { value: 'action', label: 'an action' }, { value: 'range', label: 'a number' }]} empty="not on it" onChange={(d) => set({ debug: d })} />
                      {p.debug !== '' && <button onClick={() => set({ debug: '' })}>×</button>}</td>
                  </>}
                  <td><button title="Remove the variable" onClick={() => c.edit(() => { delete vars[n]; if (keys(vars).length === 0) delete owner.variables; })}>×</button></td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      <button onClick={() => {
        const n = window.prompt('The new variable’s name (a C name):')?.trim();
        if (!n || !/^[A-Za-z_][A-Za-z0-9_]*$/.test(n)) return;
        c.edit(() => { if (!isObject(owner.variables)) owner.variables = {}; (owner.variables as JsonObject)[n] = [0, 255]; });
      }}>+ variable</button>
    </div>
  );
}

/** The game file. */
function GamePage({ doc, ctx }: { doc: JsonObject; ctx: (p: Place) => RowsContext }) {
  const c = ctx({});
  const { model } = c;
  const scenes = list(doc.scenes).map(str);
  const pools = isObject(doc.pools) ? doc.pools : {};
  const offer = keys(doc.variables).map((v) => ({ name: `change ${v}`, what: `right after a row gives ${v} a new value, in any scene` }));
  return (
    <>
      <div className="lab-panel">
        <div className="lab-bar"><h3>Scenes</h3><span className="note">the game starts with the first</span></div>
        <ol className="game-scenes">
          {scenes.map((s, i) => (
            <li key={s}>
              {s}{!model.scenes.has(s) && <span className="warn"> (no file {s}.scene.json)</span>}
              <button onClick={() => c.edit(() => { const a = list(doc.scenes); move(a, i, -1); })} disabled={i === 0}>↑</button>
              <button onClick={() => c.edit(() => { doc.scenes = list(doc.scenes).filter((x) => x !== s); })}>×</button>
            </li>
          ))}
        </ol>
        {[...model.scenes.keys()].some((s) => !scenes.includes(s)) && (
          <select value="" onChange={(e) => c.edit(() => { doc.scenes = [...list(doc.scenes), e.target.value]; })}>
            <option value="">+ scene…</option>
            {[...model.scenes.keys()].filter((s) => !scenes.includes(s)).map((s) => <option key={s} value={s}>{s}</option>)}
          </select>
        )}
      </div>
      <div className="lab-panel">
        <div className="lab-bar"><h3>Pools</h3><span className="note">the arrays the actors live in; the first pool's actors are drawn in front</span></div>
        <table className="game-table">
          <thead><tr><th>pool</th><th>actors at most</th><th>kinds</th></tr></thead>
          <tbody>
            {Object.entries(pools).map(([p, v]) => isObject(v) && (
              <tr key={p}>
                <td>{p}</td>
                <td><input type="number" value={str(v.size)} onChange={(e) => c.edit(() => { v.size = numberOf(e.target.value) ?? 1; })} /></td>
                <td>{list(v.kinds).map(str).join(', ')}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <Variables owner={doc} c={c} title="Variables" note="the game's numbers, kept from scene to scene" game />
      <div className="lab-panel">
        <Events owner={doc} offer={offer} ctx={c} title="Events" />
      </div>
      <div className="lab-panel">
        <div className="lab-bar"><h3>Screen and fonts</h3><span className="note">edited as text until the build places the SNES's resources itself</span></div>
        <p className="note">mode {str(isObject(doc.screen) ? doc.screen.mode : '') || '1'}; fonts {keys(doc.fonts).join(', ') || 'none'}; save RAM's mark {str(doc.save) || 'none'}</p>
      </div>
    </>
  );
}
