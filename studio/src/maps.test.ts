import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  behindShift, blockAt, boxesOf, countFits, countKinds, fill, fillBehind, gridOf, inLevel, lineBetween, newBehind, newObject, objectAt,
  objectsOf, onlyOne, paint, pictureAt, pictureOfObject, placeOf, readLevelFile, resized, setBehind, snapped, sortObjects, spawnsOf,
  stamped, typesOf, writeLevelFile, type Behind, type CellChange, type MapObject,
} from './maps';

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

describe('objects', () => {
  const text = (name: string) => levelFiles().find(([n]) => n === name)![1];

  it('land on their type’s grid, within the level', () => {
    const doc = readLevelFile(text('catchme/maze.map.json'))!;
    const mouse = typesOf(doc).mouse;
    expect(snapped(mouse, 13, 30, 256, 208)).toEqual({ x: 16, y: 32 });
    expect(snapped(mouse, -40, 999, 256, 208)).toEqual({ x: 0, y: 192 });
    expect(snapped({ snap: 16 }, 250, 0, 256, 208)).toEqual({ x: 240, y: 0 });
  });

  it('are made like the last one of their type, kept in order and found where they are', () => {
    const doc = readLevelFile(text('ertuep/stage1.map.json'))!;
    const wave = typesOf(doc).wave;
    const fresh = newObject(wave, 'wave', 32, 48);
    expect(fresh).toEqual({ type: 'wave', x: 32, y: 48, enemy: 'beermat', count: 1, param: 0, drop: 'none' });
    expect(newObject(wave, 'wave', 0, 0, { type: 'wave', x: 0, enemy: 'fly', count: 99, drop: 'sekt' }))
      .toMatchObject({ enemy: 'fly', count: 1, drop: 'sekt' });
    const line = newObject(typesOf(doc).checkpoint, 'checkpoint', 64, 99);
    expect(line).toEqual({ type: 'checkpoint', x: 64 });
    const list: MapObject[] = [line, { ...fresh, x: 90 }, fresh];
    expect(sortObjects(doc, list).map((o) => [o.type, o.x])).toEqual([['wave', 32], ['wave', 90], ['checkpoint', 64]]);
    // a wave of five flies 12 pixels apart covers its repetitions too
    const flies: MapObject = { ...fresh, enemy: 'fly', count: 5 };
    expect(pictureOfObject(doc, flies)).toMatchObject({ sheet: 'sprites_b', block: 12 });
    expect(boxesOf(doc, flies, 224).map((b) => b.x)).toEqual([32, 44, 56, 68, 80]);
    expect(boxesOf(doc, line, 224)).toEqual([{ x: 62, y: 0, w: 4, h: 224 }]);
    expect(objectAt(doc, [flies, line], 70, 50, 224, null, null)).toBe(flies);
    expect(objectAt(doc, [flies, line], 63, 10, 224, null, null)).toBe(line);
    expect(objectAt(doc, [flies, line], 200, 200, 224, null, null)).toBeNull();
  });

  it('of a type a level has once are found, and counts are checked', () => {
    const doc = readLevelFile(text('catchme/maze.map.json'))!;
    const objects = objectsOf(doc, 0);
    expect(onlyOne(doc, objects, 'mouse')).toBe(objects.find((o) => o.type === 'mouse'));
    expect(countFits(typesOf(doc).mouse, 1)).toBe(true);
    expect(countFits(typesOf(doc).mouse, 2)).toBe(false);
  });

  it('name the kinds of actor they spawn', () => {
    const kinds = new Map<string, unknown>([
      ['cat', { spawn: { maze: { ginger: {}, black: {} } } }],
      ['ghost', { spawn: { maze: { ginger: {} }, other: { bat: {} } } }],
      ['mouse', { one: true }],
    ]);
    const spawns = spawnsOf(kinds, 'maze');
    expect(spawns.get('ginger')).toEqual(['cat', 'ghost']);
    expect(spawns.get('black')).toEqual(['cat']);
    expect(spawns.has('bat')).toBe(false);
  });
});

describe('the layer behind', () => {
  const behind = (): Behind => ({ speed: 0.5, pictures: [{ from: 0, sheet: 'a', rows: ['0 1 2', '3 4 5'] }, { from: 8, sheet: 'b', rows: ['0 0', '0 0'] }] });

  it('moves at its own speed and changes picture where the level reaches a picture’s cell', () => {
    expect(behindShift(100, 0.5)).toBe(50);
    expect(behindShift(0, 0.5)).toBe(0);
    const b = behind();
    expect([0, 3, 4, 5].map((c) => pictureAt(b, c))).toEqual([0, 0, 1, 1]);
    expect(blockAt(b.pictures[0], 4, 1)).toEqual({ block: 4, mirrored: false });
  });

  it('is painted with stamps that repeat while dragging, and filled', () => {
    expect(stamped({ x: 1, y: 2, w: 2, h: 1 }, false, 8, { x: 5, y: 0 }, 6, 3)).toBe('18');
    expect(stamped({ x: 1, y: 2, w: 2, h: 1 }, true, 8, { x: 5, y: 0 }, 6, 3)).toBe('17m');
    const b = behind();
    setBehind(b, 0, 3, 0, '9m');            // column 3 is the picture's column 0 again
    expect(b.pictures[0].rows[0]).toBe('9m 1 2');
    setBehind(b, 0, 4, 0, '7');             // where the layer shows picture 1: nothing
    expect(b.pictures[0].rows[0]).toBe('9m 1 2');
    fillBehind(b, 1, 2, 0, () => '6');
    expect(b.pictures[1].rows).toEqual(['6 6', '6 6']);
  });

  it('is made a screen wide and as high as the level, and resized keeping its blocks', () => {
    const doc = readLevelFile('{ "cell": 16, "kinds": [ { "char": "a", "name": "a" } ], "levels": [ { "rows": ["a", "a", "a"] } ] }')!;
    const b = newBehind(doc, 0, 'wall');
    expect(b.pictures[0].rows.length).toBe(3);
    expect(b.pictures[0].rows[0].split(' ').length).toBe(16);
    expect(resized(['1 2', '3 4'], 3, 1)).toEqual(['1 2 0']);
  });
});
