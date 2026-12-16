import { describe, expect, it } from 'vitest';
import { badName, baseName, extension, fileKind, imageType, isInside, join, parent } from './paths';

describe('paths in the project', () => {
  it('gives every picture its media type, so the browser shows it in a tab of its own', () => {
    expect(imageType('assets/hero.png')).toBe('image/png');
    expect(imageType('a/B.JPG')).toBe('image/jpeg');
    expect(imageType('logo.svg')).toBe('image/svg+xml');
    expect(imageType('x.webp')).toBe('image/webp');
    expect(imageType('x.bmp')).toBe('image/bmp');
    expect(fileKind('x.bmp')).toEqual({ view: 'image' });
    expect(fileKind('x.json')).not.toEqual({ view: 'image' });
  });

  it('join and split', () => {
    expect(join('', 'src')).toBe('src');
    expect(join('src', 'main.c')).toBe('src/main.c');
    expect(parent('src/main.c')).toBe('src');
    expect(parent('superdevkit.toml')).toBe('');
    expect(baseName('src/gfx/hero.png')).toBe('hero.png');
    expect(baseName('main.c')).toBe('main.c');
  });

  it('knows what lies inside a folder', () => {
    expect(isInside('src/main.c', 'src')).toBe(true);
    expect(isInside('src', 'src')).toBe(true);
    expect(isInside('srcx/main.c', 'src')).toBe(false);
    expect(isInside('anything', '')).toBe(true);
  });

  it('refuses names that are no names', () => {
    expect(badName('main.c')).toBeNull();
    for (const bad of ['', '  ', '.', '..', 'a/b', 'a\\b', 'c:x', '.git']) expect(badName(bad)).not.toBeNull();
  });
});

describe('how a file is shown', () => {
  it('by its extension', () => {
    expect(extension('src/main.C')).toBe('c');
    expect(extension('Makefile')).toBe('');
    expect(fileKind('src/main.c')).toEqual({ view: 'text', language: 'c' });
    expect(fileKind('src/kit.h')).toEqual({ view: 'text', language: 'c' });
    expect(fileKind('src/irq.s')).toEqual({ view: 'text', language: 'asm' });
    expect(fileKind('superdevkit.toml')).toEqual({ view: 'text', language: 'toml' });
    expect(fileKind('assets/maze.map.json')).toEqual({ view: 'text', language: 'json' });
    expect(fileKind('assets/hero.png')).toEqual({ view: 'image' });
  });

  it('by its bytes when the name does not say it', () => {
    expect(fileKind('build/game.sfc', new Uint8Array([0x78, 0x00, 0x18]))).toEqual({ view: 'binary' });
    expect(fileKind('LICENSE', new TextEncoder().encode('MIT License'))).toEqual({ view: 'text', language: 'plain' });
  });
});
