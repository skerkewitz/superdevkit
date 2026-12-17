import { describe, expect, it } from 'vitest';
import {
  addChoice, addField, addSheet, addValue, asRules, changePaletteNames, copyPalette, deleteChoice, deleteField, deleteKind, deleteLevel,
  deletePalette, deleteType, deleteValue, drawingOf, duplicateLevel, freeName, moveKind, moveLevel, newKind, newLevel, newLevelFile, newType,
  renameChoice, renameField, renameKind, renamePalette, renameType, renameValue, replaceInLevel, resizeLevel, setChar, setDrawing, setLine,
  setLook, setRange, setSnap, setValueRange, shifted, slotsOf, snesColour, takesBlocks, toggleMirror, turnNeighbour, usesOfPalette, usesOfSheet,
  type Rule,
} from './mapEdit';
import type { MapDoc, MapObject, ObjectType } from './maps';

const doc = (): MapDoc => ({
  map_lab: 1, cell: 16, sheets: { maze: 'assets/maze.png', sprites: 'assets/sprites.png' },
  kinds: [
    { char: ' ', name: 'empty' },
    { char: '#', name: 'wall', sheet: 'maze', edges: 0, solid: true },
    { char: '=', name: 'floor', sheet: 'maze', blocks: [4], joins: ['wall'] },
  ],
  objects: { cat: { snap: 16, fields: { colour: { ginger: { sheet: 'sprites', block: 1 }, white: {} }, wait: [0, 99] }, picture: 'colour' } },
  levels: [
    { name: 'one', rows: ['###', '#=#', '###'], objects: [{ type: 'cat', x: 16, y: 16, colour: 'white', wait: 5 }], values: { seconds: 60 } },
    { name: 'two', rows: ['   ', ' = ', '   '], palettes: { maze: 'moss' } },
  ],
  palettes: { moss: ['#000000', '#102030'] },
  values: { seconds: [1, 255] },
});
const cats = (d: MapDoc) => (d.levels[0].objects as MapObject[]);
const catType = (d: MapDoc) => (d.objects as Record<string, ObjectType>).cat;

describe('kinds', () => {
  it('renames a kind and the kinds that join it, refusing a taken name', () => {
    const d = doc();
    expect(renameKind(d, 1, 'stone')).toBeNull();
    expect(d.kinds[2].joins).toEqual(['stone']);
    expect(renameKind(d, 1, 'floor')).toBe('the name floor is taken');
  });

  it('gives a kind another character in every level, refusing a taken one', () => {
    const d = doc();
    expect(setChar(d, 2, '_')).toBeNull();
    expect(d.levels.map((l) => l.rows[1])).toEqual(['#_#', ' _ ']);
    expect(setChar(d, 2, '#')).toBe("the character '#' is taken");
    expect(setChar(d, 2, '"')).toMatch(/one character/);
  });

  it('deletes a kind: its cells become the first kind, and no kind joins it', () => {
    const d = doc();
    expect(deleteKind(d, 1)).toBe(8);
    expect(d.levels[0].rows).toEqual(['   ', ' = ', '   ']);
    expect(d.kinds[1].joins).toBeUndefined();
    expect(deleteKind(d, 0)).toBe(0);
  });

  it('moves a kind', () => {
    const d = doc();
    moveKind(d, 2, 0);
    expect(d.kinds.map((k) => k.name)).toEqual(['floor', 'empty', 'wall']);
  });

  it('makes a new kind with a free character and the game’s keys of the one before', () => {
    const d = doc();
    const k = newKind(d, 'water', d.kinds[1], 'maze');
    expect(k).toEqual({ char: 'w', name: 'water', sheet: 'maze', blocks: [0], solid: true });
  });

  it('turns a kind into rules that draw the same, and draws it another way', () => {
    const d = doc();
    expect(asRules(d.kinds[2], 16, 16)).toEqual([{ around: '??? ?+? ???', blocks: [4] }]);
    expect(asRules({ char: 'x', name: 'x', blocks: [1, 2, 3] }, 16, 16)?.map((r) => r.blocks[0])).toEqual([1, 3, 2]);
    expect(asRules(d.kinds[1], 16, 16)).toBeNull();
    // tiles that are block 9 of a sheet 16 tiles (8 blocks) wide: tiles 34, 35, 50, 51
    expect(asRules({ char: 'x', name: 'x', tiles: [34, 35, 50, 51] }, 16, 16)).toEqual([{ around: '??? ?+? ???', blocks: [9] }]);
    expect(asRules({ char: 'x', name: 'x', tiles: [34, 36, 50, 51] }, 16, 16)).toBeNull();
    const k = d.kinds[2];
    setDrawing(k, 'edges', 'maze', 32);
    expect([drawingOf(k), k.edges, k.blocks]).toEqual(['edges', 32, undefined]);
    setDrawing(k, 'nothing', undefined, 0);
    expect([drawingOf(k), k.sheet]).toEqual(['nothing', undefined]);
  });

  it('edits a rule’s pattern and mirroring', () => {
    const r: Rule = { around: '??? ?+? ???', blocks: [1] };
    turnNeighbour(r, 1);
    turnNeighbour(r, 3, 2);
    turnNeighbour(r, 4);
    expect(r.around).toBe('?+? -+? ???');
    toggleMirror(r, 'x');
    toggleMirror(r, 'y');
    expect(r.mirror).toBe('xy');
    toggleMirror(r, 'x');
    expect(r.mirror).toBe('y');
    toggleMirror(r, 'y');
    expect(r.mirror).toBeUndefined();
  });
});

describe('types of object', () => {
  it('makes, renames and deletes a type with its objects', () => {
    const d = doc();
    expect(newType(d, 'cheese', 'sprites')).toBeNull();
    expect((d.objects as Record<string, ObjectType>).cheese).toEqual({ snap: 16, sheet: 'sprites', block: 0 });
    expect(newType(d, 'cheese', undefined)).toMatch(/there already/);
    expect(renameType(d, 'cat', 'tom')).toBeNull();
    expect(Object.keys(d.objects as object)).toEqual(['tom', 'cheese']);
    expect(cats(d)[0].type).toBe('tom');
    expect(deleteType(d, 'tom')).toBe(1);
    expect(d.levels[0].objects).toBeUndefined();
  });

  it('sets the grid and makes a type a line', () => {
    const d = doc();
    setSnap(catType(d), 8, 16);
    expect(catType(d).snap).toEqual([8, 16]);
    setLine(d, 'cat', true);
    expect([catType(d).snap, catType(d).line, cats(d)[0].y]).toEqual([8, true, undefined]);
    setLine(d, 'cat', false);
    expect([catType(d).line, cats(d)[0].y]).toEqual([undefined, 0]);
  });

  it('adds, renames and deletes fields, keeping the objects in step', () => {
    const d = doc();
    expect(addField(d, 'cat', 'number')).toBe('number');
    expect(cats(d)[0].number).toBe(0);
    expect(renameField(d, 'cat', 'colour', 'coat')).toBeNull();
    expect([catType(d).picture, cats(d)[0].coat, Object.keys(catType(d).fields!)]).toEqual(['coat', 'white', ['coat', 'wait', 'number']]);
    expect(renameField(d, 'cat', 'coat', 'x')).toMatch(/object's own/);
    deleteField(d, 'cat', 'coat');
    expect([catType(d).picture, 'coat' in cats(d)[0]]).toEqual([undefined, false]);
    expect(setRange(d, 'cat', 'wait', 1, 3)).toBeNull();
    expect([catType(d).fields!.wait, cats(d)[0].wait]).toEqual([[0, 3], 3]);
  });

  it('adds, renames and deletes choices', () => {
    const d = doc();
    expect(addChoice(d, 'cat', 'colour')).toBe('new');
    expect(renameChoice(d, 'cat', 'colour', 'white', 'snow')).toBeNull();
    expect(cats(d)[0].colour).toBe('snow');
    expect(deleteChoice(d, 'cat', 'colour', 'snow')).toBe(1);
    expect(cats(d)[0].colour).toBe('ginger');
    deleteChoice(d, 'cat', 'colour', 'new');
    expect(deleteChoice(d, 'cat', 'colour', 'ginger')).toMatch(/keeps one/);
  });

  it('sets a picture of several blocks, or none', () => {
    const p = { sheet: 'a', block: 3, palette: 'x' } as Record<string, unknown>;
    setLook(p, 'b', 5, [2, 2]);
    expect(p).toEqual({ palette: 'x', sheet: 'b', block: 5, size: [2, 2] });
    setLook(p, null);
    expect(p).toEqual({});
  });
});

describe('pictures and palettes', () => {
  it('names a new sheet after its file and lists what uses one', () => {
    const d = doc();
    expect(addSheet(d, 'assets/maze_gfx.png')).toBe('maze_2');
    expect(addSheet(d, 'art/big hall.png')).toBe('big_hall');
    expect(addSheet(d, 'assets/hero.sprite.json')).toBe('hero');
    expect(usesOfSheet(d, 'maze')).toEqual(['wall', 'floor', 'a palette']);
    expect(usesOfSheet(d, 'sprites')).toEqual(['cat']);
    expect(usesOfSheet(d, 'big_hall')).toEqual([]);
    // only a sheet whose blocks become tiles has to be a multiple of 8
    expect([takesBlocks(d, 'maze'), takesBlocks(d, 'sprites'), takesBlocks(d, 'big_hall')]).toEqual([true, true, false]);
    d.kinds[0].palette = 'big_hall';
    expect(usesOfSheet(d, 'big_hall')).toEqual(['a palette']);
    expect(takesBlocks(d, 'big_hall')).toBe(false);
  });

  it('turns colours as the SNES has them', () => {
    expect(snesColour('#ffffff')).toBe('#f8f8f8');
    expect(shifted('#f80000', 120, 0, 0)).toBe('#00f800');
    expect(shifted('#808080', 0, 0, -50)).toBe('#404040');
  });

  it('copies, renames and deletes palettes, and puts one in a level’s place', () => {
    const d = doc();
    expect(slotsOf(d, () => true)).toEqual(['maze']);
    const name = copyPalette(d, 'moss', ['#ffffff', '#123456']);
    expect([name, d.palettes![name]]).toEqual(['moss_2', ['#f8f8f8', '#103050']]);
    replaceInLevel(d, 0, 'maze', name);
    expect(d.levels[0].palettes).toEqual({ maze: 'moss_2' });
    expect(renamePalette(d, 'moss_2', 'stone')).toBeNull();
    expect(usesOfPalette(d, 'stone')).toEqual(['one, for maze']);
    expect(renamePalette(d, 'stone', 'maze')).toMatch(/taken/);
    deletePalette(d, 'stone');
    expect(d.levels[0].palettes).toBeUndefined();
    replaceInLevel(d, 1, 'maze', 'maze');
    expect(d.levels[1].palettes).toBeUndefined();
    d.kinds[1].palette = 'moss';
    changePaletteNames(d, (n) => (n === 'moss' ? undefined : n));
    expect(d.kinds[1].palette).toBeUndefined();
  });
});

describe('levels and their numbers', () => {
  it('grows and cuts a level at either end, dropping the objects outside', () => {
    const d = doc();
    expect(resizeLevel(d, 0, 4, 3, 1, 0)).toBe(0);
    expect([d.levels[0].rows, cats(d)[0].x]).toEqual([[' ###', ' #=#', ' ###'], 32]);
    expect(resizeLevel(d, 0, 2, 2, 0, 0)).toBe(1);
    expect([d.levels[0].rows, d.levels[0].objects]).toEqual([[' #', ' #'], undefined]);
  });

  it('makes, copies, moves and deletes levels', () => {
    const d = doc();
    newLevel(d, 1, 'one', 2, 2, 0);
    expect([d.levels[1].name, d.levels[1].rows, d.levels[1].values]).toEqual(['one 2', ['  ', '  '], { seconds: 60 }]);
    duplicateLevel(d, 0);
    expect(d.levels.map((l) => l.name)).toEqual(['one', 'one 3', 'one 2', 'two']);
    moveLevel(d, 3, 0);
    expect(d.levels[0].name).toBe('two');
    expect(deleteLevel(d, 0)).toBeNull();
    const single = newLevelFile('x', 8, 3, 2);
    expect(deleteLevel(single, 0)).toMatch(/keeps one/);
    expect(single).toEqual({ map_lab: 1, cell: 8, sheets: {}, kinds: [{ char: ' ', name: 'empty' }], levels: [{ name: 'x', rows: ['   ', '   '] }] });
  });

  it('adds, renames, ranges and deletes the numbers every level has', () => {
    const d = doc();
    expect(addValue(d, 'lives', 1, 9)).toBeNull();
    expect(d.levels.map((l) => l.values)).toEqual([{ seconds: 60, lives: 1 }, { lives: 1 }]);
    expect(addValue(d, '2x', 0, 1)).toMatch(/named as in C/);
    expect(addValue(d, 'speed', 5, 1)).toMatch(/smallest first/);
    expect(renameValue(d, 'seconds', 'time')).toBeNull();
    expect(Object.keys(d.values!)).toEqual(['time', 'lives']);
    expect(setValueRange(d, 'time', 1, 30)).toBeNull();
    expect([d.values!.time, d.levels[0].values!.time]).toEqual([[1, 30], 30]);
    deleteValue(d, 'time');
    deleteValue(d, 'lives');
    expect([d.values, d.levels[0].values]).toEqual([undefined, undefined]);
  });

  it('finds free names', () => {
    expect(freeName('new', ['new', 'new 2'])).toBe('new 3');
  });
});
