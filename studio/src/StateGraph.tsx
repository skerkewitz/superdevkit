/**
 * The drawing of a kind's or a scene's states: a box for each, in the file's order, and an arrow for each
 * `go` of their rows (assets.ts, arrows), above the line when it goes right, below when it goes left, with the
 * condition of its row; arcs that overlap are stacked, so that their labels do not meet. Rows of the kind or scene itself go "from any state", dashed and without a label (their
 * reasons are in the tooltip); a `go` to another scene's state ends in a box of its own. The
 * drawing is laid out anew each time and keeps nothing in the files; a click on a box chooses the state.
 */
import { arrows, type JsonObject } from './assets';

const BOX_H = 24;
const GAP = 28;
const CHAR = 7;

interface Box {
  id: string;
  label: string;
  x: number;
  w: number;
  /** another scene's state, or the "any state" of the rows outside the states */
  other: boolean;
}

export function StateGraph({ doc, states, selected, onSelect }: {
  doc: JsonObject;
  states: string[];
  selected: string | null;
  onSelect: (state: string | null) => void;
}) {
  const all = arrows(doc);
  const ids: { id: string; label: string; other: boolean }[] = [];
  if (all.some((a) => a.from === null)) ids.push({ id: ':any', label: 'any state', other: true });
  for (const s of states) ids.push({ id: s, label: s, other: false });
  for (const a of all) if (!states.includes(a.to) && !ids.some((b) => b.id === a.to)) ids.push({ id: a.to, label: a.to, other: true });
  let x = 8;
  const boxes: Box[] = ids.map((b) => {
    const w = b.label.length * CHAR + 20;
    const box = { ...b, x, w };
    x += w + GAP;
    return box;
  });
  const width = Math.max(x, 200);
  // one arrow a pair, with the reasons of all of them
  const pairs = new Map<string, { from: Box; to: Box; why: string[] }>();
  for (const a of all) {
    const from = boxes.find((b) => b.id === (a.from ?? ':any'));
    const to = boxes.find((b) => b.id === a.to);
    if (!from || !to || from === to) continue;
    const key = `${from.id}>${to.id}`;
    const why = `when ${a.event}${a.when.length ? `: ${a.when.join(' and ')}` : ''}`;
    const p = pairs.get(key);
    if (p) p.why.push(why);
    else pairs.set(key, { from, to, why: [why] });
  }
  const arcs = [...pairs.values()];
  // the arcs of one side in layers: a shorter one first, an arc above every arc it overlaps, so labels do not meet
  const level = new Map<object, number>();
  for (const right of [true, false]) {
    const side = arcs.filter((a) => (a.to.x > a.from.x) === right);
    const span = (a: (typeof arcs)[number]) => [Math.min(a.from.x, a.to.x), Math.max(a.from.x, a.to.x)];
    side.sort((a, b) => (span(a)[1] - span(a)[0]) - (span(b)[1] - span(b)[0]));
    side.forEach((a, i) => {
      const [l, r] = span(a);
      const below = side.slice(0, i).filter((b) => span(b)[0] < r && l < span(b)[1]).map((b) => level.get(b) ?? 0);
      level.set(a, below.length ? Math.max(...below) + 1 : 0);
    });
  }
  const rise = (a: (typeof arcs)[number]) => 16 + (level.get(a) ?? 0) * 13;
  const up = Math.max(0, ...arcs.filter((a) => a.to.x > a.from.x).map(rise));
  const down = Math.max(0, ...arcs.filter((a) => a.to.x < a.from.x).map(rise));
  const top = up + 14;
  const height = top + BOX_H + down + 14;
  return (
    <svg className="state-graph" width={width} height={height} role="img" aria-label="The states and how one leads to another">
      <defs>
        <marker id="state-arrow" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
          <path d="M0,0 L8,4 L0,8 z" className="state-arrow-head" />
        </marker>
      </defs>
      {arcs.map((arc) => {
        const { from, to, why } = arc;
        const right = to.x > from.x;
        const x1 = from.x + from.w / 2 + (right ? 6 : -6);
        const x2 = to.x + to.w / 2 + (right ? -6 : 6);
        const y = right ? top : top + BOX_H;
        const h = rise(arc) * (right ? -1 : 1);
        const mid = (x1 + x2) / 2;
        const short = why[0].replace(/^when [^:]*: /, '');
        return (
          <g key={`${from.id}>${to.id}`} className={`state-edge${from.id === ':any' ? ' any' : ''}`}>
            <title>{`${from.label} → ${to.label}\n${why.join('\n')}`}</title>
            <path d={`M${x1},${y} C${x1},${y + h * 1.33} ${x2},${y + h * 1.33} ${x2},${y}`} markerEnd="url(#state-arrow)" />
            {from.id !== ':any' && short && !short.startsWith('when ') && (
              <text x={mid} y={y + h + (right ? -3 : 10)} textAnchor="middle">{short.length > 22 ? `${short.slice(0, 21)}…` : short}</text>
            )}
          </g>
        );
      })}
      {boxes.map((b) => (
        <g
          key={b.id}
          className={`state-box${b.other ? ' other' : ''}${b.id === selected || (b.id === ':any' && selected === null) ? ' on' : ''}`}
          onClick={() => (b.id === ':any' ? onSelect(null) : !b.other && onSelect(b.id))}
        >
          <rect x={b.x} y={top} width={b.w} height={BOX_H} rx={5} />
          <text x={b.x + b.w / 2} y={top + 16} textAnchor="middle">{b.label}</text>
        </g>
      ))}
    </svg>
  );
}
