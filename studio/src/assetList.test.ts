import { describe, expect, it } from 'vitest';
import type { AssetEntry } from './api';
import { editorOf, grouped, noteOf, opensIn, usedBy, usesOf, withMade } from './assetList';

const asset = (kind: AssetEntry['kind'], name: string, path: string, uses: string[] = []): AssetEntry => ({ kind, name, path, uses, picture: null, cell: null });

/** A part of the studio CatchMe's list, as the server gives it (server/tests/assets.rs). */
const list: AssetEntry[] = [
  asset('actor', 'cat', 'assets/cat.actor.json', ['assets/maze.map.json', 'assets/mouse.actor.json', 'assets/sprites.sprite.json']),
  asset('game', 'catchme', 'assets/catchme.game.json', ['assets/cat.actor.json', 'assets/mouse.actor.json', 'assets/play.scene.json']),
  asset('actor', 'mouse', 'assets/mouse.actor.json', ['assets/maze.map.json', 'assets/sprites.sprite.json']),
  asset('scene', 'play', 'assets/play.scene.json', ['assets/maze.map.json', 'assets/music/chase.wav']),
  asset('sprite', 'sprites', 'assets/sprites.sprite.json', ['assets/sprites.png']),
  asset('level', 'maze', 'assets/maze.map.json', ['assets/sprites.sprite.json']),
  asset('picture', 'sprites.png', 'assets/sprites.png'),
  asset('picture', 'maze_gfx', 'assets/maze_gfx.png'),
  asset('song', 'chase', 'assets/music/chase.wav'),
  asset('aseprite', 'hero.aseprite', 'art/hero.aseprite'),
];

describe('the asset list', () => {
  it('groups the assets in the order of a game, each group by name', () => {
    expect(grouped(list).map((g) => [g.title, g.assets.map((a) => a.name)])).toEqual([
      ['Game', ['catchme']],
      ['Scenes', ['play']],
      ['Actors', ['cat', 'mouse']],
      ['Levels', ['maze']],
      ['Sprites', ['sprites', 'hero.aseprite']],
      ['Pictures', ['maze_gfx', 'sprites.png']],
      ['Sound', ['chase']],
    ]);
  });

  it('reads "uses" the other way as "used by"', () => {
    const names = (as: AssetEntry[]) => as.map((a) => a.name);
    expect(names(usedBy(list, 'assets/sprites.sprite.json'))).toEqual(['cat', 'maze', 'mouse']);
    expect(names(usedBy(list, 'assets/mouse.actor.json'))).toEqual(['cat', 'catchme']);
    expect(usedBy(list, 'art/hero.aseprite')).toEqual([]);
    expect(names(usesOf(list, list[0]))).toEqual(['maze', 'mouse', 'sprites']);
  });

  it('opens a single asset in a tab and one a project has once in its view', () => {
    for (const k of ['sprite', 'picture', 'aseprite', 'level', 'scene', 'actor', 'anim'] as const) expect(opensIn(k)).toBe('tab');
    expect(opensIn('game')).toBe('game');
    expect(opensIn('sfx')).toBe('sound');
    expect(opensIn('song')).toBe('file');
  });

  it('shows the groups it makes assets in while they are empty', () => {
    expect(withMade(grouped([asset('level', 'maze', 'assets/maze.map.json')])).map((g) => [g.title, g.assets.length])).toEqual([['Scenes', 0], ['Actors', 0], ['Levels', 1], ['Sprites', 0]]);
  });

  it('gives a tab the editor of its file', () => {
    expect(editorOf('assets/sprites.sprite.json')).toBe('pixels');
    expect(editorOf('assets/maze_gfx.png')).toBe('pixels');
    expect(editorOf('art/hero.aseprite')).toBe('pixels');
    expect(editorOf('assets/maze.map.json')).toBe('level');
    expect(editorOf('assets/play.scene.json')).toBe('page');
    expect(editorOf('assets/cat.actor.json')).toBe('page');
    expect(editorOf('assets/hero.anim.json')).toBe('page');
  });

  it('says what a picture outside [graphics] and an Aseprite file are', () => {
    expect(noteOf(list[6])).toBe('not in [graphics]');
    expect(noteOf(list[7])).toBe('');
    expect(noteOf(list[9])).toBe('Aseprite, to import');
  });
});
