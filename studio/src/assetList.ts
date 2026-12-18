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
 * Where an asset opens: a tab of the pixel art editor (sprite files, pictures, Aseprite files to import), a
 * view (the Maps view for a level file, the Game view for the game file, scenes, kinds and animation files,
 * the Sound view for the sound effects), or its file in a tab (a song).
 */
export function opensIn(kind: AssetKind): 'pixels' | 'maps' | 'game' | 'sound' | 'file' {
  switch (kind) {
    case 'sprite':
    case 'picture':
    case 'aseprite':
      return 'pixels';
    case 'level':
      return 'maps';
    case 'game':
    case 'scene':
    case 'actor':
    case 'anim':
      return 'game';
    case 'sfx':
      return 'sound';
    case 'song':
      return 'file';
  }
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
