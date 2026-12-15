import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { countKinds, fill, gridOf, inLevel, lineBetween, paint, placeOf, readLevelFile, writeLevelFile, type CellChange } from './maps';

const examples = new URL('../../examples/', import.meta.url);

/** Every level file of the examples, with its text. */
function levelFiles(): [string, string][] {
  const found: [string, string][] = [];
  for (const game of readdirSync(examples)) {
    const assets = new URL(`${game}/assets/`, examples);
    let names: string[] = [];
    try {
      names = readdirSync(assets);
    } catch {
      continue;
    }
    for (const n of names.filter((n) => n.endsWith('.map.json'))) found.push([`${game}/${n}`, readFileSync(new URL(n, assets), 'utf8')]);
  }
  return found;
}

describe('level files', () => {
  it('are written back as the Map Lab writes them, so a save changes only what changed', () => {
    const files = levelFiles();
    expect(files.length).toBeGreaterThanOrEqual(5);
    for (const [name, text] of files) {
      const doc = readLevelFile(text);
      expect(doc, name).not.toBeNull();
      expect(writeLevelFile(doc), name).toBe(text);
    }
  });

  it('a changed row is the only line that differs', () => {
    const [, text] = levelFiles().find(([n]) => n === 'catchme/maze.map.json')!;
    const doc = readLevelFile(text)!;
    const row = doc.levels[0].rows[1];
    const other = doc.kinds.map((k) => k.char).find((c) => c !== row[1])!;
    doc.levels[0].rows[1] = `${row[0]}${other}${row.slice(2)}`;
    const before = text.split('\n'), after = writeLevelFile(doc).split('\n');
    expect(after.length).toBe(before.length);
    expect(after.filter((l, i) => l !== before[i]).length).toBe(1);
  });

  it('what the editor cannot work on is refused', () => {
    expect(readLevelFile('{')).toBeNull();
    expect(readLevelFile('[1]')).toBeNull();
    expect(readLevelFile('{ "cell": 16, "kinds": [], "levels": [ { "rows": ["a"] } ] }')).toBeNull();
    expect(readLevelFile('{ "cell": 16, "kinds": [ { "char": "a", "name": "a" } ], "levels": [ { "rows": [] } ] }')).toBeNull();
    expect(readLevelFile('{ "cell": 16, "kinds": [ { "char": "a", "name": "a" } ], "levels": [ { "rows": ["a"] } ] }')).not.toBeNull();
  });

  it('a level puts its own palette in the place of one', () => {
    const doc = readLevelFile('{ "cell": 16, "kinds": [ { "char": "a", "name": "a" } ], "levels": [ { "rows": ["a"] }, { "rows": ["a"], "palettes": { "cave": "moss" } } ] }')!;
    expect(inLevel(doc, 0, 'cave')).toBe('cave');
    expect(inLevel(doc, 1, 'cave')).toBe('moss');
  });
});

describe('the build’s messages', () => {
  it('name their place', () => {
    expect(placeOf('assets/stage1.map.json, line 12: no type of object "bee"')).toEqual({ path: 'assets/stage1.map.json', line: 12, text: 'no type of object "bee"' });
    expect(placeOf('assets/stage1.map.json: line 3: \',\' expected')).toEqual({ path: 'assets/stage1.map.json', line: 3, text: '\',\' expected' });
    expect(placeOf('assets/x.png: not a PNG file')).toBeNull();
  });
});

describe('editing cells', () => {
  const grid = () => gridOf(['#####', '#   #', '# o #', '#####']);
  const rows = (cells: string[][]) => cells.map((r) => r.join(''));

  it('painting records what each cell was', () => {
    const cells = grid(), edit: CellChange[] = [];
    paint(cells, edit, 1, 1, '#', false, ' ');
    paint(cells, edit, 1, 1, '#', false, ' ');
    paint(cells, edit, 9, 9, '#', false, ' ');
    expect(edit).toEqual([{ x: 1, y: 1, from: ' ', to: '#' }]);
  });

  it('a unique kind moves, and dragging it leaves no trail', () => {
    const cells = grid(), edit: CellChange[] = [];
    paint(cells, edit, 1, 1, 'o', true, ' ');
    paint(cells, edit, 2, 1, 'o', true, ' ');
    paint(cells, edit, 3, 1, 'o', true, ' ');
    expect(rows(cells)).toEqual(['#####', '#  o#', '#   #', '#####']);
    expect(edit).toEqual([{ x: 2, y: 2, from: 'o', to: ' ' }, { x: 3, y: 1, from: ' ', to: 'o' }]);
  });

  it('fill stays within its area', () => {
    const cells = grid(), edit: CellChange[] = [];
    fill(cells, edit, 1, 1, '.');
    expect(rows(cells)).toEqual(['#####', '#...#', '#.o.#', '#####']);
    expect(edit.length).toBe(5);
    fill(cells, edit, 0, 0, '#');
    expect(edit.length).toBe(5);
  });

  it('a quick stroke has no holes', () => {
    expect(lineBetween({ x: 0, y: 0 }, { x: 3, y: 1 }).map((p) => `${p.x},${p.y}`)).toEqual(['0,0', '1,0', '2,1', '3,1']);
    expect(lineBetween({ x: 2, y: 2 }, { x: 2, y: 2 })).toEqual([{ x: 2, y: 2 }]);
  });

  it('counts the cells of each kind', () => {
    const counts = countKinds(['#o#', 'o  ']);
    expect([counts.get('#'), counts.get('o'), counts.get(' '), counts.get('x')]).toEqual([2, 2, 2, undefined]);
  });
});
