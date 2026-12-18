/**
 * The tabs of the Project view (App.tsx): a file's text, the game's web build, and a single asset in its editor
 * (ADR-6HJ8MJZV), whose tab is apart from the file's text tab; and what closing one does to the documents.
 */
import { editorOf } from './assetList';
import { assetOf } from './assets';
import { baseName } from './paths';

/** The tab of the game's web build. */
export const GAME = ':game';

/** An asset's tab with its editor is this before its file's path (a name has no ':'), apart from the file's text tab. */
export const EDIT = ':edit:';
export const isEditing = (tab: string) => tab.startsWith(EDIT);
/** The file a tab shows. */
export const fileOf = (tab: string) => (isEditing(tab) ? tab.slice(EDIT.length) : tab);

/** What a tab is called: its file's name, with the mark of its editor. */
export function tabLabel(tab: string): string {
  if (tab === GAME) return '▶ Game';
  if (!isEditing(tab)) return baseName(tab);
  const file = fileOf(tab), editor = editorOf(file);
  return `${editor === 'pixels' ? '✎' : editor === 'level' ? '▦' : '◆'} ${assetOf(file)?.name ?? baseName(file).replace(/\.map\.json$/, '')}`;
}

/** What closing a tab needs of a document of the studio (App's OpenFile). */
export interface Doc {
  path: string;
  tab: boolean;
  text: string;
  saved: string;
  revision: number;
  onDisk: 'same' | 'changed' | 'removed';
}

/**
 * The documents after `tab` closes, and whether to ask first. A text tab's document stays as long as another
 * tab shows the file. Closing the last tab of a file with changes not saved asks, and the changes go, unless a
 * view shows the file (`viewed`: sfx.json, the game file), which keeps them. A document the editors need
 * without a tab (`needed`: the asset files, which every page reads) stays as it is on disk; any other goes.
 * The pixel art editor's tabs keep their own documents, which this does not see.
 */
export function closeTab<D extends Doc>(docs: D[], tab: string, viewed: boolean, needed: boolean): { docs: D[]; ask: boolean } {
  const file = fileOf(tab);
  const rest = isEditing(tab) ? docs.filter((t) => t.path !== tab) : docs.map((t) => (t.path === tab ? { ...t, tab: false } : t));
  const doc = docs.find((t) => t.path === file);
  if (!doc || viewed || rest.some((t) => t.tab && fileOf(t.path) === file)) return { docs: rest, ask: false };
  const ask = doc.text !== doc.saved;
  return {
    ask,
    docs: needed
      ? rest.map((t) => (t.path === file && ask ? { ...t, text: t.saved, revision: t.revision + 1, onDisk: 'same' } : t))
      : rest.filter((t) => t.path !== file),
  };
}
