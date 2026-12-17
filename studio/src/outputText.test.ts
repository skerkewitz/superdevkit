import { describe, expect, it } from 'vitest';
import { jobStatus } from './Output';
import { lineKind, pieces } from './outputText';

describe('places in a line of output', () => {
  it('become links with line and column', () => {
    expect(pieces('src/game.c:12:5: error: no such name')).toEqual([
      { text: 'src/game.c:12:5', path: 'src/game.c', line: 12, column: 5 },
      { text: ': error: no such name' },
    ]);
    expect(pieces('in hello.h:3')).toEqual([{ text: 'in ' }, { text: 'hello.h:3', path: 'hello.h', line: 3 }]);
  });

  it('stay text outside the project or without a line', () => {
    expect(pieces('/usr/include/stdio.h:1: x')).toEqual([{ text: '/usr/include/stdio.h:1: x' }]);
    expect(pieces('built build/web/index.html')).toEqual([{ text: 'built build/web/index.html' }]);
    expect(pieces('')).toEqual([{ text: '' }]);
  });

  it('can be several', () => {
    const links = pieces('a.c:1 and src/b.s:2').filter((p) => 'path' in p);
    expect(links.map((p) => p.text)).toEqual(['a.c:1', 'src/b.s:2']);
  });
});

describe('how a line reads', () => {
  it('by its words', () => {
    expect(lineKind('$ superdevkit build web .')).toBe('command');
    expect(lineKind('src/game.c:1:1: error: x')).toBe('error');
    expect(lineKind('emcc: warning: unexpected binaryen version')).toBe('warning');
    expect(lineKind('built build/web/index.html')).toBe('plain');
  });
});

describe('the status of a job', () => {
  const job = { id: 1, command: 'build' as const, target: 'web', running: false, exit: 0, stopped: false, lines: [] };
  it('says what it does and how it ended', () => {
    expect(jobStatus({ ...job, running: true, exit: null })).toBe('build web: running…');
    expect(jobStatus(job)).toBe('build web: done');
    expect(jobStatus({ ...job, exit: 2 })).toBe('build web: failed (exit 2)');
    expect(jobStatus({ ...job, exit: null, stopped: true })).toBe('build web: stopped');
  });
});
