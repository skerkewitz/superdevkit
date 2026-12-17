/**
 * The compiler explorer's logic (ExplorerView.tsx, ADR-6HGBK23G): which files a build depends on, the order of the
 * list, the function at a place in a file, the cost of a C line, and what changed between two builds of a function.
 */
import type { ExplorerBlock, ExplorerDetail, ExplorerFunction } from './api';

/** Whether a change of this file can change the code: the C and assembly sources, the asset files, the project file. */
export function isSource(path: string): boolean {
  if (path === 'build' || path.startsWith('build/')) return false;
  return /\.(c|h|s|inc|json)$/i.test(path) || path === 'superdevkit.toml';
}

/** A bound of the timing report as a number: unbounded the highest, never and none the lowest. */
export function bound(text: string | null): number {
  if (text === null || text === 'never') return -1;
  if (text === 'unbounded') return Infinity;
  const n = Number(text.replaceAll(',', ''));
  return Number.isFinite(n) ? n : -1;
}

/** The functions by their worst case, the most expensive first; equal ones by name. */
export function byWorst(functions: ExplorerFunction[]): ExplorerFunction[] {
  return [...functions].sort((a, b) => bound(b.worst) - bound(a.worst) || (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
}

/** The function a line of a file belongs to: the narrowest whose lines hold it. */
export function functionAt(functions: ExplorerFunction[], path: string, line: number): ExplorerFunction | null {
  let best: ExplorerFunction | null = null;
  for (const f of functions) {
    if (f.file !== path || f.first === null || f.last === null || line < f.first || line > f.last) continue;
    if (!best || f.last - f.first < best.last! - best.first!) best = f;
  }
  return best;
}

/** `1,234 mc`, `unbounded`. */
export function cycles(text: string | null): string {
  if (text === null) return '–';
  const n = bound(text);
  return Number.isFinite(n) && n >= 0 ? `${n.toLocaleString('en-US')} mc` : text;
}

/** The cycles of a block's header as a number (`262 mc + calls` is 262), or null. */
export function blockCost(b: ExplorerBlock): number | null {
  const m = b.cost ? /^([\d,]+) mc/.exec(b.cost) : null;
  return m ? Number(m[1].replaceAll(',', '')) : null;
}

/**
 * The function's own blocks (not those of what it inlined) of a copy, by C line: the sum of their cycles, and whether
 * calls come on top. The sum is null when a block of the line has none (a label inside it: the listing sums no such line).
 */
export function lineCosts(detail: ExplorerDetail, copy: number): Map<number, { cycles: number | null; calls: boolean }> {
  const out = new Map<number, { cycles: number | null; calls: boolean }>();
  for (const b of detail.copies[copy]?.blocks ?? []) {
    if (b.line === null || b.file !== detail.function.file) continue;
    const was = out.get(b.line) ?? { cycles: 0, calls: false };
    const cost = blockCost(b);
    out.set(b.line, { cycles: was.cycles === null || cost === null ? null : was.cycles + cost, calls: was.calls || (b.cost?.includes('calls') ?? false) });
  }
  return out;
}

/** The cycles of a copy on one pass through all its lines, or null when a line has no sum. */
export function copyCost(blocks: ExplorerBlock[]): number | null {
  let sum = 0;
  for (const b of blocks) {
    if (b.line === null) continue;
    const c = blockCost(b);
    if (c === null) return null;
    sum += c;
  }
  return sum;
}

/** The place of an instruction: its copy, block and line in the block. */
export const place = (copy: number, block: number, code: number): string => `${copy}.${block}.${code}`;

/** What a build changed in a function: the bounds before, and its instructions added and removed. */
export interface Change {
  best: string | null;
  worst: string | null;
  /** the places of the instructions that are new (place()) */
  added: Set<string>;
  removed: number;
}

/** The instructions of a function, in order, with their places. */
function instructions(d: ExplorerDetail): { text: string; at: string }[] {
  const out: { text: string; at: string }[] = [];
  d.copies.forEach((c, ci) => c.blocks.forEach((b, bi) => b.code.forEach((k, ki) => {
    // (a block's labels carry numbers that change with every build: only the instructions count)
    if (k.kind === 'op') out.push({ text: k.text.replace(/\bb\d+_\w+/g, 'b_'), at: place(ci, bi, ki) });
  })));
  return out;
}

/** The longest sequences the two lists of instructions have in common decide what is added and what removed. */
const LIMIT = 4000;

export function compare(before: ExplorerDetail, after: ExplorerDetail): Change {
  const a = instructions(before);
  const b = instructions(after);
  const change: Change = { best: before.function.best, worst: before.function.worst, added: new Set(), removed: 0 };
  if (a.length > LIMIT || b.length > LIMIT) {
    // too long to compare line by line: only the counts
    change.removed = Math.max(0, a.length - b.length);
    return change;
  }
  // the table of the longest common sequences, from the end
  const w = b.length + 1;
  const table = new Uint16Array((a.length + 1) * w);
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      table[i * w + j] = a[i].text === b[j].text ? table[(i + 1) * w + j + 1] + 1 : Math.max(table[(i + 1) * w + j], table[i * w + j + 1]);
    }
  }
  let i = 0;
  let j = 0;
  while (i < a.length && j < b.length) {
    if (a[i].text === b[j].text) {
      i++;
      j++;
    } else if (table[(i + 1) * w + j] >= table[i * w + j + 1]) {
      change.removed++;
      i++;
    } else {
      change.added.add(b[j].at);
      j++;
    }
  }
  change.removed += a.length - i;
  for (; j < b.length; j++) change.added.add(b[j].at);
  return change;
}

/** `+20`, `−8`, or nothing when the bound is the same or one of them is not a number. */
export function delta(before: string | null, after: string | null): string | null {
  const x = bound(before);
  const y = bound(after);
  if (!Number.isFinite(x) || !Number.isFinite(y) || x < 0 || y < 0 || x === y) return null;
  return y > x ? `+${(y - x).toLocaleString('en-US')}` : `−${(x - y).toLocaleString('en-US')}`;
}
