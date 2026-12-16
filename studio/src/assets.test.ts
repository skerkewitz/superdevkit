import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  arrows, assetOf, at, complete, formulaNames, goTargets, itemKind, kindEvents, ownEvents, placeOf, readJson, renameKey, targetNames,
  variableOf, variableParts, wordAt, writeAsset, type Json, type JsonObject, type Model,
} from './assets';

const catchme = new URL('../../examples/studio/catchme/assets/', import.meta.url);

/** The studio CatchMe's asset files, with their texts. */
function assetFiles(): [string, string][] {
  return readdirSync(catchme).filter((n) => assetOf(n)).map((n) => [n, readFileSync(new URL(n, catchme), 'utf8')]);
}

function model(): Model {
  const m: Model = { game: null, kinds: new Map(), scenes: new Map(), anims: [], menus: null };
  for (const [n, text] of assetFiles()) {
    const a = assetOf(n)!;
    const v = readJson(text).value as JsonObject;
    if (a.kind === 'game') m.game = v;
    if (a.kind === 'actor') m.kinds.set(a.name, v);
    if (a.kind === 'scene') m.scenes.set(a.name, v);
    if (a.kind === 'anim' || a.kind === 'sprite') m.anims.push(...Object.keys(v.animations as JsonObject));
  }
  m.menus = {
    entries: [
      { name: 'towards', kind: 'value', asks: ['tx', 'ty'], text: 'the way to a cell', from: 'sdevkit/game/grid.h' },
      { name: 'play_song', kind: 'action', asks: ['song'], text: 'plays a song', from: 'sdevkit/game/sound.h' },
    ],
    maps: [{ name: 'maze', file: 'assets/maze.map.json', cells: ['empty', 'wall', 'crumb'], objects: ['mouse'] }],
    graphics: [], songs: ['chase'], buttons: ['start'],
  };
  return m;
}

describe('reading and writing asset files', () => {
  it('reads what JSON.parse reads, and knows the lines of objects and lists', () => {
    const text = '{\n  "a": [1, 2],\n  "b": {\n    "c": "x"\n  }\n}\n';
    const r = readJson(text);
    expect(r.value).toEqual(JSON.parse(text));
    const v = r.value as JsonObject;
    expect(r.spans.get(v)).toEqual({ start: 1, end: 6 });
    expect(r.spans.get(v.a as object)).toEqual({ start: 2, end: 2 });
    expect(r.spans.get(v.b as object)).toEqual({ start: 3, end: 5 });
    expect(at(r, 4)).toBe(v.b);
    expect(at(r, 2)).toBe(v.a);
    // on a row written on one line, the row and not the action in it
    const row = readJson('[\n  { "if": "a", "then": [{ "go": "b" }] }\n]');
    expect(at(row, 2)).toBe((row.value as Json[])[0]);
  });

  it('says where a file is not JSON', () => {
    expect(() => readJson('{\n  "a": 1,\n  "a": 2\n}')).toThrow('line 3: "a" twice in one object');
    expect(() => readJson('{\n  "a": [1,\n')).toThrow('line 3: the file ends too early');
    expect(() => readJson('{ "a": "x\ny" }')).toThrow('line 1: a line break in a text');
  });

  it('writes every one of CatchMe’s files as it is, and keeps its values', () => {
    for (const [name, text] of assetFiles()) {
      const v = readJson(text).value;
      expect(writeAsset(v), name).toBe(text);
    }
  });

  it('gives each row of an event a line, and puts what is short on one', () => {
    const doc: Json = {
      actor: 1,
      hitbox: [4, 4, 8, 8],
      fields: { a: [0, 3], b: ['x', 'y'] },
      on: { tick: [{ if: 'a > 0', then: [{ set: 'a', to: 'a - 1' }] }] },
    };
    expect(writeAsset(doc)).toBe([
      '{',
      '  "actor": 1,',
      '  "hitbox": [4, 4, 8, 8],',
      '  "fields": {',
      '    "a": [0, 3],',
      '    "b": ["x", "y"]',
      '  },',
      '  "on": {',
      '    "tick": [',
      '      { "if": "a > 0", "then": [{ "set": "a", "to": "a - 1" }] }',
      '    ]',
      '  }',
      '}',
      '',
    ].join('\n'));
  });

  it('renames a key in its place', () => {
    const o: JsonObject = { a: 1, b: 2, c: 3 };
    renameKey(o, 'b', 'z');
    expect(Object.keys(o)).toEqual(['a', 'z', 'c']);
    renameKey(o, 'a', 'c');
    expect(Object.keys(o)).toEqual(['a', 'z', 'c']);
  });
});

describe('variables', () => {
  it('reads both forms and writes the short one when it can', () => {
    expect(variableParts([0, 9])).toEqual({ lo: 0, hi: 9, start: null, saved: false, debug: '' });
    const best = { range: [0, 99999999], start: 5000, saved: true };
    expect(variableParts(best)).toEqual({ lo: 0, hi: 99999999, start: 5000, saved: true, debug: '' });
    expect(variableOf(variableParts(best))).toEqual(best);
    expect(variableOf({ ...variableParts(best), start: null, saved: false })).toEqual([0, 99999999]);
    expect(variableOf({ ...variableParts([0, 1]), debug: 'toggle' })).toEqual({ range: [0, 1], debug: 'toggle' });
  });
});

describe('the parts of rows', () => {
  it('tells rows from actions', () => {
    expect(itemKind({ if: 'x', then: [] })).toBe('row');
    expect(itemKind({ otherwise: true, then: [] })).toBe('row');
    expect(itemKind({ set: 'a', to: '1' })).toBe('set');
    expect(itemKind({ each: 'cat', then: [] })).toBe('each');
    expect(itemKind({ go: 'play' })).toBe('go');
    expect(itemKind({ what: 1 })).toBe('unknown');
  });

  it('draws the cat’s arrows from its go actions', () => {
    const cat = model().kinds.get('cat')!;
    const a = arrows(cat);
    expect(a).toContainEqual({ from: 'home', to: 'leaving', when: [], event: 'tick' });
    expect(a).toContainEqual(expect.objectContaining({ from: null, to: 'scared', when: ['state = chase'], event: 'scare' }));
    expect(a).toContainEqual(expect.objectContaining({ from: null, to: 'play.dying', event: 'touch mouse' }));
    const play = arrows(model().scenes.get('play')!);
    expect(play).toContainEqual(expect.objectContaining({ from: 'ready', to: 'play', when: ['time = 120'] }));
  });

  it('splits the build’s messages into place and text', () => {
    expect(placeOf('assets/cat.actor.json:12: dir is one of right')).toEqual({ path: 'assets/cat.actor.json', line: 12, text: 'dir is one of right' });
    expect(placeOf('assets/cat.actor.json: line 6: "on" twice')).toEqual({ path: 'assets/cat.actor.json', line: 6, text: '"on" twice' });
    expect(placeOf('assets/a.game.json: there is another')).toEqual({ path: 'assets/a.game.json', line: null, text: 'there is another' });
    expect(placeOf('superdevkit.toml: no [assets]')).toBeNull();
  });
});

describe('the names a formula may use', () => {
  it('offers the actor’s fields, the variables, the library and the cells', () => {
    const m = model();
    const names = formulaNames(m, { kind: 'cat', state: 'chase' }).map((n) => n.name);
    for (const n of ['fur', 'x', 'dir', 'cell_x', 'state', 'scared', 'score', 'mouse.cell_x', 'towards', 'crumb', 'cat_right', 'direct', 'eaten']) {
      expect(names, n).toContain(n);
    }
    expect(names).not.toContain('play_song');
    const scene = formulaNames(m, { scene: 'play' }).map((n) => n.name);
    expect(scene).toContain('time');
    expect(scene).toContain('dying');
    expect(scene).not.toContain('fur');
  });

  it('completes a word, those that start with it first', () => {
    const m = model();
    const names = formulaNames(m, { kind: 'cat' });
    expect(wordAt('towards(mo', 10)).toEqual({ word: 'mo', from: 8 });
    const found = complete(names, 'mouse.ce').map((n) => n.name);
    expect(found).toEqual(['mouse.cell_x', 'mouse.cell_y']);
    expect(complete(names, 'ward').map((n) => n.name)).toContain('towards');
    expect(complete(names, '')).toEqual([]);
    expect(complete(names, '12')).toEqual([]);
  });

  it('offers what a row may set and where it may go', () => {
    const m = model();
    const set = targetNames(m, { kind: 'cat' }).map((n) => n.name);
    expect(set).toContain('dir');
    expect(set).toContain('score');
    expect(set).toContain('cell(cell_x, cell_y)');
    expect(set).not.toContain('state');
    expect(goTargets(m, { kind: 'cat' })).toEqual(expect.arrayContaining(['home', 'scared', 'play.dying']));
    expect(goTargets(m, { scene: 'play' })).toContain('dying');
    expect(goTargets(m, { scene: 'play' })).not.toContain('play.dying');
  });

  it('knows a kind’s events', () => {
    const m = model();
    expect(kindEvents(m, 'cat').map((e) => e.name).sort()).toEqual(['cell', 'spawn', 'tick', 'touch cheese', 'touch mouse']);
    expect(ownEvents(m.kinds.get('cat')!)).toEqual(['scare']);
  });
});
