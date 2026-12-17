/**
 * Lines of a build's output: where they name a place in the project (`src/game.c:12:5`), and whether
 * they report an error or a warning. The server has taken the project folder's path out of them, so a
 * place in the project is a relative path.
 */

/** A piece of a line: text, or a place in the project that opens the file at that line. */
export type Piece = { text: string } | { text: string; path: string; line: number; column?: number };

/** The extensions of files a compiler or the kit names in its messages. */
const PLACE = /((?:[\w.-]+\/)*[\w.-]+\.(?:c|h|s|inc|json|toml|png|wav)):(\d+)(?::(\d+))?/g;

/** A line, cut into text and places in the project. */
export function pieces(line: string): Piece[] {
  const out: Piece[] = [];
  let at = 0;
  for (const m of line.matchAll(PLACE)) {
    const start = m.index ?? 0;
    // (an absolute path is not in the project: the server leaves only those)
    if (start > 0 && line[start - 1] === '/') continue;
    if (start > at) out.push({ text: line.slice(at, start) });
    out.push({ text: m[0], path: m[1], line: Number(m[2]), ...(m[3] ? { column: Number(m[3]) } : {}) });
    at = start + m[0].length;
  }
  if (at < line.length || out.length === 0) out.push({ text: line.slice(at) });
  return out;
}

/** How a line reads: an error, a warning, the command that was run, or plain. */
export function lineKind(line: string): 'error' | 'warning' | 'command' | 'plain' {
  if (line.startsWith('$ ')) return 'command';
  if (/\b(error|fatal|failed)\b/i.test(line)) return 'error';
  if (/\bwarning\b/i.test(line)) return 'warning';
  return 'plain';
}
