import { describe, expect, it } from 'vitest';
import type { ExplorerDetail, ExplorerFunction } from './api';
import { byWorst, compare, copyCost, cycles, delta, functionAt, isSource, lineCosts, place } from './explorer';

const fn = (name: string, worst: string | null, file = 'src/a.c', first = 1, last = 9, inlined = false): ExplorerFunction => ({
  label: `_${name}`, name, file, first, last, best: worst, worst, note: null, inlined, hot: [],
});

const detail = (ops: string[], worst = '100', file = 'src/a.c'): ExplorerDetail => ({
  function: { ...fn('f', worst, file), best: worst },
  source: [],
  copies: [{
    caller: null,
    blocks: [{ file, line: 3, text: 'x = 1;', cost: '30 mc', code: ops.map((text) => ({ kind: 'op' as const, text, cycles: '12' })) }],
  }],
});

describe('the explorer', () => {
  it('builds again for a change of a source, never for one of the build', () => {
    expect(['src/game.c', 'src/game.h', 'asm/x.s', 'assets/cat.actor.json', 'superdevkit.toml'].every(isSource)).toBe(true);
    expect(['build/snes/catchme.s', 'build/gen/assets.c', 'assets/cat.png', 'README.md'].some(isSource)).toBe(false);
  });

  it('lists the unbounded first, then the most expensive, the never-run last', () => {
    const list = byWorst([fn('a', '200'), fn('b', 'never'), fn('c', 'unbounded'), fn('d', '1,000'), fn('e', '200')]);
    expect(list.map((f) => f.name)).toEqual(['c', 'd', 'a', 'e', 'b']);
  });

  it('finds the function at the cursor: the narrowest that holds the line', () => {
    const fs = [fn('outer', '1', 'src/a.c', 10, 40), fn('inner', '1', 'src/a.c', 20, 25, true), fn('other', '1', 'src/b.c', 1, 99)];
    expect(functionAt(fs, 'src/a.c', 22)?.name).toBe('inner');
    expect(functionAt(fs, 'src/a.c', 30)?.name).toBe('outer');
    expect(functionAt(fs, 'src/a.c', 5)).toBeNull();
  });

  it('writes the cycles as people read them', () => {
    expect([cycles('1808'), cycles('unbounded'), cycles(null)]).toEqual(['1,808 mc', 'unbounded', '–']);
    expect([delta('400', '380'), delta('380', '400'), delta('400', '400'), delta('unbounded', '400')]).toEqual(['−20', '+20', null, null]);
  });

  it('sums a C line over its blocks, without the lines of what it inlined', () => {
    const d = detail(['lda #1']);
    d.copies[0].blocks.push(
      { file: 'src/a.c', line: 3, text: 'x = 1;', cost: '1,000 mc + calls', code: [] },
      { file: '(kit) lib/snes/snes.c', line: 3, text: 'REG = 1;', cost: '28 mc', code: [] },
    );
    expect(lineCosts(d, 0).get(3)).toEqual({ cycles: 1030, calls: true });
    expect(copyCost(d.copies[0].blocks)).toBe(1058);
    // a line with a label inside has no sum: neither has the C line, nor the copy
    d.copies[0].blocks.push({ file: 'src/a.c', line: 3, text: 'x = 1;', cost: null, code: [] });
    expect(lineCosts(d, 0).get(3)?.cycles).toBeNull();
    expect(copyCost(d.copies[0].blocks)).toBeNull();
  });

  it('marks the instructions a build added and counts the ones it removed', () => {
    const before = detail(['lda #1', 'sta _x', 'inc a', 'beq b3_end'], '100');
    const after = detail(['lda #1', 'inc a', 'asl a', 'beq b7_end'], '90');
    const c = compare(before, after);
    expect(c.worst).toBe('100');
    expect([...c.added]).toEqual([place(0, 0, 2)]);
    expect(c.removed).toBe(1);
  });
});
