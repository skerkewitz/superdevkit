/**
 * The rows of the asset files' pages (ADR-6HDA87MF): an event's list of rows and actions, each shown as a sentence,
 * "if [formula] then", "set [dir] to [formula]", "go to [state]", which the person changes in place. A formula
 * is text with completion: the names the place may use (assets.ts, formulaNames), each with what it is. The
 * view writes what the file holds and decides nothing the build decides; the build's mistake is shown on the
 * row it is in (`mark`).
 */
import { useEffect, useMemo, useRef, useState } from 'react';
import {
  ACTIONS, actionNames, complete, formulaNames, goTargets, isObject, itemKind, keys, list, move, newAction, ownEvents, str,
  targetNames, wordAt, type ActionWord, type Json, type JsonObject, type Model, type Name, type Place,
} from './assets';

/** What the rows of one place share. */
export interface RowsContext {
  model: Model;
  place: Place;
  /** changes the file: the function changes its objects, then the file is written */
  edit: (change: () => void) => void;
  /** the object the build's mistake is in, and the mistake */
  mark: object | null;
  message: string | null;
}

/** A formula: text, with the names of `names` offered as it is typed. */
export function Formula({ value, onChange, names, placeholder, title, className }: {
  value: string;
  onChange: (text: string) => void;
  names: Name[];
  placeholder?: string;
  title?: string;
  className?: string;
}) {
  const input = useRef<HTMLInputElement>(null);
  const [caret, setCaret] = useState<number | null>(null);
  const [choice, setChoice] = useState(0);
  const [closed, setClosed] = useState(false);
  const word = caret === null ? null : wordAt(value, caret);
  const offered = useMemo(() => (word && !closed ? complete(names, word.word) : []), [names, word?.word, closed]);   // eslint-disable-line react-hooks/exhaustive-deps
  const moveTo = useRef<number | null>(null);
  useEffect(() => {
    if (moveTo.current !== null && input.current) {
      input.current.setSelectionRange(moveTo.current, moveTo.current);
      setCaret(moveTo.current);
      moveTo.current = null;
    }
  });
  const take = (n: Name) => {
    if (!word || caret === null) return;
    const add = n.call ? `${n.name}(` : n.name;
    moveTo.current = word.from + add.length;
    onChange(value.slice(0, word.from) + add + value.slice(caret));
    setClosed(true);
  };
  return (
    <span className={`formula ${className ?? ''}`}>
      <input
        ref={input}
        value={value}
        placeholder={placeholder}
        title={title ?? value}
        spellCheck={false}
        size={Math.max(6, Math.min(70, Math.max(value.length, placeholder?.length ?? 0) + 2))}
        onChange={(e) => {
          onChange(e.target.value);
          setCaret(e.target.selectionStart);
          setChoice(0);
          setClosed(false);
        }}
        onSelect={(e) => setCaret(e.currentTarget.selectionStart)}
        onBlur={() => setTimeout(() => setCaret(null), 150)}
        onKeyDown={(e) => {
          if (offered.length === 0) return;
          if (e.key === 'ArrowDown') setChoice((c) => (c + 1) % offered.length);
          else if (e.key === 'ArrowUp') setChoice((c) => (c + offered.length - 1) % offered.length);
          else if (e.key === 'Enter' || e.key === 'Tab') take(offered[Math.min(choice, offered.length - 1)]);
          else if (e.key === 'Escape') setClosed(true);
          else return;
          e.preventDefault();
        }}
      />
      {offered.length > 0 && (
        <ul className="completion" role="listbox">
          {offered.map((n, i) => (
            <li
              key={n.name}
              role="option"
              aria-selected={i === choice}
              className={i === choice ? 'on' : ''}
              onMouseDown={(e) => { e.preventDefault(); take(n); }}
            >
              <span className="completion-name">{n.name}{n.call ? '(…)' : ''}</span>
              <span className="note">{n.text ?? n.what}</span>
            </li>
          ))}
        </ul>
      )}
    </span>
  );
}

/** A choice among names; the value stays shown when it is none of them. */
export function Choice({ value, options, onChange, empty, title }: {
  value: string;
  options: (string | { value: string; label: string })[];
  onChange: (v: string) => void;
  empty?: string;
  title?: string;
}) {
  const opts = options.map((o) => (typeof o === 'string' ? { value: o, label: o } : o));
  const known = value === '' || opts.some((o) => o.value === value);
  return (
    <select value={value} onChange={(e) => onChange(e.target.value)} title={title} className={known ? '' : 'unknown'}>
      {value === '' && <option value="">{empty ?? 'choose…'}</option>}
      {!known && <option value={value}>{value} (unknown)</option>}
      {opts.map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}
    </select>
  );
}

/** The buttons of an item: up, down, remove. */
function ItemTools({ items, i, ctx }: { items: Json[]; i: number; ctx: RowsContext }) {
  return (
    <span className="row-tools">
      <button onClick={() => ctx.edit(() => move(items, i, -1))} disabled={i === 0} title="Move up">↑</button>
      <button onClick={() => ctx.edit(() => move(items, i, 1))} disabled={i === items.length - 1} title="Move down">↓</button>
      <button onClick={() => ctx.edit(() => { items.splice(i, 1); })} title="Remove">×</button>
    </span>
  );
}

/** The menu at the end of a list: a new row or action. */
function AddItem({ items, ctx, label }: { items: Json[]; ctx: RowsContext; label?: string }) {
  return (
    <select
      className="add-item"
      value=""
      onChange={(e) => {
        const what = e.target.value;
        ctx.edit(() => { items.push(what === 'row' ? { if: '', then: [] } : what === 'otherwise' ? { otherwise: true, then: [] } : newAction(what as ActionWord)); });
      }}
    >
      <option value="">{label ?? '+ add…'}</option>
      <option value="row">if … then …</option>
      {items.length > 0 && itemKind(items[items.length - 1]) === 'row' && <option value="otherwise">otherwise …</option>}
      {ACTIONS.map((a) => <option key={a} value={a}>{ACTION_LABELS[a]}</option>)}
    </select>
  );
}

const ACTION_LABELS: Record<ActionWord, string> = {
  set: 'set … to …',
  go: 'go to a state',
  do: 'do an action',
  each: 'for each actor of a kind',
  tick: 'tick a kind',
  send: 'send an event',
  scene: 'go to a scene',
};

/** A list of rows and actions. */
export function Items({ items, ctx }: { items: Json[]; ctx: RowsContext }) {
  return (
    <div className={`items${ctx.mark === items ? ' marked' : ''}`}>
      {items.map((_, i) => <Item key={i} items={items} i={i} ctx={ctx} />)}
      {ctx.mark === items && ctx.message && <div className="row-error">{ctx.message}</div>}
      <AddItem items={items} ctx={ctx} />
    </div>
  );
}

/** A row or an action of a list. */
function Item({ items, i, ctx }: { items: Json[]; i: number; ctx: RowsContext }) {
  const it = items[i];
  const kind = itemKind(it);
  const marked = ctx.mark === it;
  const error = marked && ctx.message ? <div className="row-error">{ctx.message}</div> : null;
  if (!isObject(it) || kind === 'unknown') {
    return (
      <div className={`item unknown${marked ? ' marked' : ''}`}>
        <code>{JSON.stringify(it)}</code> <span className="note">not a row or an action the view knows; edit it as text</span>
        <ItemTools items={items} i={i} ctx={ctx} />
        {error}
      </div>
    );
  }
  if (kind === 'row') return <Row row={it} items={items} i={i} ctx={ctx} marked={marked} error={error} />;
  return (
    <div className={`item action${marked ? ' marked' : ''}`}>
      <Action a={it} word={kind} ctx={ctx} />
      <ItemTools items={items} i={i} ctx={ctx} />
      {error}
      {kind === 'each' && (
        <div className="nested">
          <Items items={nestedList(it, 'then')} ctx={{ ...ctx, place: { ...ctx.place, kind: str(it.each) || ctx.place.kind, state: null } }} />
        </div>
      )}
    </div>
  );
}

/** The list under a key of an object, made when it is missing. */
function nestedList(o: JsonObject, key: string): Json[] {
  if (!Array.isArray(o[key])) o[key] = [];
  return o[key] as Json[];
}

/** A row: its test ("if", "otherwise if", "otherwise", "always"), whether it stops the event, its list. */
function Row({ row, items, i, ctx, marked, error }: { row: JsonObject; items: Json[]; i: number; ctx: RowsContext; marked: boolean; error: React.ReactNode }) {
  const names = useMemo(() => formulaNames(ctx.model, ctx.place), [ctx.model, ctx.place]);
  const otherwise = row.otherwise === true;
  const hasIf = 'if' in row;
  const test = otherwise ? (hasIf ? 'otherwise if' : 'otherwise') : hasIf ? 'if' : 'always';
  const setTest = (t: string) => ctx.edit(() => {
    const then = row.then, stop = row.stop;
    const cond = str(row.if);
    for (const k of Object.keys(row)) delete row[k];
    if (t === 'otherwise if' || t === 'otherwise') row.otherwise = true;
    if (t === 'if' || t === 'otherwise if') row.if = cond;
    row.then = then ?? [];
    if (stop !== undefined) row.stop = stop;
  });
  return (
    <div className={`item row${marked ? ' marked' : ''}`}>
      <div className="row-head">
        <select value={test} onChange={(e) => setTest(e.target.value)} className="row-test">
          <option value="if">if</option>
          {i > 0 && itemKind(items[i - 1]) === 'row' && <option value="otherwise if">otherwise if</option>}
          {i > 0 && itemKind(items[i - 1]) === 'row' && <option value="otherwise">otherwise</option>}
          {(test === 'otherwise if' || test === 'otherwise') && !(i > 0 && itemKind(items[i - 1]) === 'row') && <option value={test}>{test}</option>}
          <option value="always">always</option>
        </select>
        {hasIf && <Formula value={str(row.if)} names={names} placeholder="a condition" onChange={(v) => ctx.edit(() => { row.if = v; })} />}
        <span className="row-word">then</span>
        <label className="row-stop" title="When this row ran, the rest of the event is skipped">
          <input type="checkbox" checked={row.stop === true} onChange={(e) => ctx.edit(() => { if (e.target.checked) row.stop = true; else delete row.stop; })} /> stop after
        </label>
        <ItemTools items={items} i={i} ctx={ctx} />
      </div>
      {error}
      <div className="nested">
        <Items items={nestedList(row, 'then')} ctx={ctx} />
      </div>
    </div>
  );
}

/** An action as a sentence: its word, then its parts. */
function Action({ a, word, ctx }: { a: JsonObject; word: ActionWord; ctx: RowsContext }) {
  const { model, place } = ctx;
  const formulas = useMemo(() => formulaNames(model, place), [model, place]);
  const setWord = (w: ActionWord) => ctx.edit(() => {
    const fresh = newAction(w);
    for (const k of Object.keys(a)) delete a[k];
    Object.assign(a, fresh);
  });
  const head = (
    <select className="action-word" value={word} onChange={(e) => setWord(e.target.value as ActionWord)} title="What the action does">
      {ACTIONS.map((w) => <option key={w} value={w}>{w === 'go' ? 'go to' : w === 'each' ? 'for each' : w === 'scene' ? 'go to scene' : w}</option>)}
    </select>
  );
  const kinds = [...model.kinds.keys()];
  switch (word) {
    case 'set':
      return (
        <span className="sentence">
          {head}
          <Formula value={str(a.set)} names={targetNames(model, place)} placeholder="what" className="target" onChange={(v) => ctx.edit(() => { a.set = v; })} />
          <span className="row-word">to</span>
          <Formula value={str(a.to)} names={formulas} placeholder="a value" onChange={(v) => ctx.edit(() => { a.to = /^-?\d+$/.test(v) ? Number(v) : v; })} />
        </span>
      );
    case 'go':
      return <span className="sentence">{head}<Choice value={str(a.go)} options={goTargets(model, place)} onChange={(v) => ctx.edit(() => { a.go = v; })} empty="a state…" /></span>;
    case 'do':
      return <span className="sentence">{head}<Formula value={str(a.do)} names={[...actionNames(model), ...formulas]} placeholder="an action, play_song(chase)" onChange={(v) => ctx.edit(() => { a.do = v; })} /></span>;
    case 'each':
      return <span className="sentence">{head}<Choice value={str(a.each)} options={kinds} onChange={(v) => ctx.edit(() => { a.each = v; })} empty="a kind…" /><span className="row-word">:</span></span>;
    case 'tick':
      return <span className="sentence">{head}<Choice value={str(a.tick)} options={kinds} onChange={(v) => ctx.edit(() => { a.tick = v; })} empty="a kind…" /></span>;
    case 'send': {
      const doc = place.kind ? model.kinds.get(place.kind) : undefined;
      return <span className="sentence">{head}<Choice value={str(a.send)} options={doc ? ownEvents(doc) : []} onChange={(v) => ctx.edit(() => { a.send = v; })} empty="an event…" /></span>;
    }
    case 'scene':
      return <span className="sentence">{head}<Choice value={str(a.scene)} options={[...model.scenes.keys()]} onChange={(v) => ctx.edit(() => { a.scene = v; })} empty="a scene…" /></span>;
  }
}

/** An `on`: its events, each with what it is and its rows, and a menu for a new one. */
export function Events({ owner, offer, ctx, title }: {
  owner: JsonObject;
  /** the events the place may have, with what each is */
  offer: { name: string; what: string }[];
  ctx: RowsContext;
  title?: string;
}) {
  const on = isObject(owner.on) ? owner.on : null;
  const names = keys(on);
  const what = (e: string) => offer.find((o) => o.name === e)?.what ?? 'an event of the game’s own, which a row sends';
  return (
    <div className="events">
      {title && <h3>{title}</h3>}
      {names.length === 0 && <p className="note">No events yet.</p>}
      {on && names.map((e) => (
        <div key={e} className={`event${ctx.mark === on[e] ? ' marked' : ''}`}>
          <div className="event-head">
            <span className="event-when">when</span> <b>{e}</b> <span className="note">{what(e)}</span>
            <span className="row-tools">
              <button title="Remove the event and its rows" onClick={() => {
                if (list(on[e]).length === 0 || window.confirm(`Remove the event ${e} with its rows?`)) ctx.edit(() => { delete on[e]; if (keys(on).length === 0) delete owner.on; });
              }}>×</button>
            </span>
          </div>
          <Items items={nestedList(on, e)} ctx={ctx} />
        </div>
      ))}
      <select
        className="add-item"
        value=""
        onChange={(e) => {
          let name = e.target.value;
          if (name === ':other') name = window.prompt('The event’s name (a word of the game’s own, which a row sends):')?.trim() ?? '';
          if (!name || names.includes(name)) return;
          ctx.edit(() => {
            if (!isObject(owner.on)) owner.on = {};
            (owner.on as JsonObject)[name] = [];
          });
        }}
      >
        <option value="">+ event…</option>
        {offer.filter((o) => !names.includes(o.name)).map((o) => <option key={o.name} value={o.name}>{o.name}: {o.what}</option>)}
        {ctx.place.kind && <option value=":other">another, of the game’s own…</option>}
      </select>
    </div>
  );
}
