/**
 * The asset view's list (the Project view's Assets): the server's assets in groups, what uses an asset, and
 * where an asset opens. A single asset (a sprite file, a picture) opens in a tab of its own; one a project has
 * once (the game file, the sound effects) opens its view (ADR-6HJ8MJZV).
 */
import type { AssetEntry } from './api';

export type AssetKind = AssetEntry['kind'];

/** The groups of the list, in their order, each with the kinds it holds. */
export const GROUPS: { title: string; kinds: AssetKind[] }[] = [
  { title: 'Game', kinds: ['game'] },
  { title: 'Scenes', kinds: ['scene'] },
  { title: 'Actors', kinds: ['actor'] },
  { title: 'Levels', kinds: ['level'] },
  { title: 'Sprites', kinds: ['sprite', 'aseprite'] },
  { title: 'Animations', kinds: ['anim'] },
  { title: 'Pictures', kinds: ['picture'] },
  { title: 'Sound', kinds: ['sfx', 'song'] },
];

/** The assets of each group, by name; groups without assets are left out. */
export function grouped(assets: AssetEntry[]): { title: string; assets: AssetEntry[] }[] {
  return GROUPS.map((g) => ({
    title: g.title,
    assets: assets
      .filter((a) => g.kinds.includes(a.kind))
      .sort((a, b) => g.kinds.indexOf(a.kind) - g.kinds.indexOf(b.kind) || a.name.localeCompare(b.name) || a.path.localeCompare(b.path)),
  })).filter((g) => g.assets.length > 0);
}

/** The assets that name `path`, by name. */
export function usedBy(assets: AssetEntry[], path: string): AssetEntry[] {
  return assets.filter((a) => a.uses.includes(path)).sort((a, b) => a.name.localeCompare(b.name));
}

/** The assets `asset` names, by name; a path no asset has is left out. */
export function usesOf(assets: AssetEntry[], asset: AssetEntry): AssetEntry[] {
  return asset.uses.flatMap((p) => assets.filter((a) => a.path === p)).sort((a, b) => a.name.localeCompare(b.name));
}

/**
 * Where an asset opens: a tab of its own with its editor (sprite files, pictures, Aseprite files to import,
 * level files, scenes, kinds of actor, animation files), a view (the Game view for the game file, the Sound
 * view for the sound effects), or its file in a tab as text (a song).
 */
export function opensIn(kind: AssetKind): 'tab' | 'game' | 'sound' | 'file' {
  switch (kind) {
    case 'sprite':
    case 'picture':
    case 'aseprite':
    case 'level':
    case 'scene':
    case 'actor':
    case 'anim':
      return 'tab';
    case 'game':
      return 'game';
    case 'sfx':
      return 'sound';
    case 'song':
      return 'file';
  }
}

/**
 * The editor of an asset's tab, by its file: the pixel art editor (a sprite file, a picture, an Aseprite file),
 * the Map Lab (a level file), or the asset's page (a scene, a kind of actor, an animation file).
 */
export function editorOf(path: string): 'pixels' | 'level' | 'page' {
  if (/\.map\.json$/i.test(path)) return 'level';
  if (/\.(scene|actor|anim)\.json$/i.test(path)) return 'page';
  return 'pixels';
}

/** The kinds of asset the list makes, with the group they are made in. */
export const MADE: { group: string; kind: 'scene' | 'actor' | 'level' | 'sprite'; label: string }[] = [
  { group: 'Scenes', kind: 'scene', label: 'A new scene' },
  { group: 'Actors', kind: 'actor', label: 'A new kind of actor' },
  { group: 'Levels', kind: 'level', label: 'A new level file' },
  { group: 'Sprites', kind: 'sprite', label: 'A new sprite file' },
];

/** The groups with assets, and the groups the list makes assets in while they have none, in the order of GROUPS. */
export function withMade(groups: { title: string; assets: AssetEntry[] }[]): { title: string; assets: AssetEntry[] }[] {
  const empty = MADE.filter((m) => !groups.some((g) => g.title === m.group)).map((m) => ({ title: m.group, assets: [] }));
  const at = (title: string) => GROUPS.findIndex((g) => g.title === title);
  return [...groups, ...empty].sort((a, b) => at(a.title) - at(b.title));
}

/** What the list says of an asset beside its name. */
export function noteOf(asset: AssetEntry): string {
  switch (asset.kind) {
    case 'aseprite':
      return 'Aseprite, to import';
    case 'picture':
      return asset.name.endsWith('.png') ? 'not in [graphics]' : '';
    case 'sfx':
      return 'sound effects';
    case 'song':
      return 'song';
    default:
      return '';
  }
}
