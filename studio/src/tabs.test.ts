import { describe, expect, it } from 'vitest';
import { closeTab, EDIT, fileOf, GAME, tabLabel, type Doc } from './tabs';

const doc = (path: string, tab: boolean, text = 'x', saved = 'x'): Doc => ({ path, tab, text, saved, revision: 0, onDisk: 'same' });
const asset = (path: string): Doc => doc(EDIT + path, true, '', '');

describe('the tabs', () => {
  it('name an asset in its editor apart from its text', () => {
    expect(tabLabel('assets/maze.map.json')).toBe('maze.map.json');
    expect(tabLabel(EDIT + 'assets/maze.map.json')).toBe('▦ maze');
    expect(tabLabel(EDIT + 'assets/cat.actor.json')).toBe('◆ cat');
    expect(tabLabel(EDIT + 'assets/sprites.sprite.json')).toBe('✎ sprites');
    expect(tabLabel(EDIT + 'assets/maze_gfx.png')).toBe('✎ maze_gfx.png');
    expect(tabLabel(GAME)).toBe('▶ Game');
    expect(fileOf(EDIT + 'assets/cat.actor.json')).toBe('assets/cat.actor.json');
  });

  it('keep the document while another tab shows the file, and ask nothing', () => {
    const docs = [doc('assets/maze.map.json', true, 'changed'), asset('assets/maze.map.json')];
    const after = closeTab(docs, EDIT + 'assets/maze.map.json', false, false);
    expect(after.ask).toBe(false);
    expect(after.docs).toEqual([docs[0]]);
    const other = closeTab(docs, 'assets/maze.map.json', false, false);
    expect(other.ask).toBe(false);
    expect(other.docs.map((t) => [t.path, t.tab, t.text])).toEqual([['assets/maze.map.json', false, 'changed'], [EDIT + 'assets/maze.map.json', true, '']]);
  });

  it('ask when the last tab of a file with changes closes, and let the changes go', () => {
    const docs = [doc('assets/maze.map.json', false, 'changed'), asset('assets/maze.map.json')];
    const after = closeTab(docs, EDIT + 'assets/maze.map.json', false, false);
    expect(after.ask).toBe(true);
    expect(after.docs).toEqual([]);
  });

  it('keep an asset file the pages read, as it is on disk', () => {
    const docs = [doc('assets/cat.actor.json', false, 'changed', 'disk'), asset('assets/cat.actor.json')];
    const after = closeTab(docs, EDIT + 'assets/cat.actor.json', false, true);
    expect(after.ask).toBe(true);
    expect(after.docs).toEqual([{ ...docs[0], text: 'disk', revision: 1 }]);
  });

  it('leave the changes of a file a view shows', () => {
    const docs = [doc('assets/catchme.game.json', true, 'changed', 'disk')];
    const after = closeTab(docs, 'assets/catchme.game.json', true, true);
    expect(after.ask).toBe(false);
    expect(after.docs).toEqual([{ ...docs[0], tab: false }]);
  });

  it('close a file without changes without asking', () => {
    const after = closeTab([doc('src/main.c', true)], 'src/main.c', false, false);
    expect(after).toEqual({ docs: [], ask: false });
  });
});
