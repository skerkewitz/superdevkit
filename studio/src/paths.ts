/**
 * Paths in the project as the server's API has them: relative to the project folder, names joined by
 * `/`, "" for the folder itself. The studio never names anything above it.
 */

/** The path of `name` in the folder `dir`. */
export function join(dir: string, name: string): string {
  return dir === '' ? name : `${dir}/${name}`;
}

/** The folder a path is in; "" for an entry of the project folder. */
export function parent(path: string): string {
  const slash = path.lastIndexOf('/');
  return slash < 0 ? '' : path.slice(0, slash);
}

/** The last name of a path. */
export function baseName(path: string): string {
  return path.slice(path.lastIndexOf('/') + 1);
}

/** Whether `path` is `dir` or lies in it. */
export function isInside(path: string, dir: string): boolean {
  return dir === '' || path === dir || path.startsWith(`${dir}/`);
}

/** Why a name typed for a new file or folder cannot be one, or null if it can (the server checks again). */
export function badName(name: string): string | null {
  if (name.trim() === '') return 'the name is empty';
  if (name === '.' || name === '..') return `'${name}' is not a name`;
  if (/[/\\:\0]/.test(name)) return 'a name may not hold /, \\ or :';
  if (name === '.git') return '.git is not the studio’s';
  return null;
}

/** How a file is shown: as text in the editor (with which highlighting), as a picture, or not at all. */
export type FileKind =
  | { view: 'text'; language: Language }
  | { view: 'image' }
  | { view: 'binary' }
  /** not a file: the game's web build, in a frame */
  | { view: 'game' }
  /** not a file: an asset's tab with its editor (assetList.ts's editorOf), apart from the file's text tab */
  | { view: 'asset' };

export type Language = 'c' | 'asm' | 'json' | 'toml' | 'markdown' | 'plain';

const LANGUAGES: Record<string, Language> = {
  c: 'c', h: 'c',
  s: 'asm', inc: 'asm', asm: 'asm',
  json: 'json',
  toml: 'toml',
  md: 'markdown',
  txt: 'plain', cfg: 'plain', ld: 'plain', gitignore: 'plain', py: 'plain', sh: 'plain', html: 'plain', css: 'plain',
};

/** The pictures the browser shows, with their media types. */
const IMAGES: Record<string, string> = {
  png: 'image/png', gif: 'image/gif', jpg: 'image/jpeg', jpeg: 'image/jpeg', svg: 'image/svg+xml', bmp: 'image/bmp', webp: 'image/webp',
};

/**
 * The media type of a picture, for the object URL its tab shows: the tab's <img> guesses without one, but
 * the browser's own tab ("Open image in new tab") shows the bytes as text.
 */
export function imageType(path: string): string {
  return IMAGES[extension(path)] ?? 'application/octet-stream';
}

/** The extension of a path, in lower case ("" without). A name like `.gitignore` is its own extension. */
export function extension(path: string): string {
  const name = baseName(path);
  const dot = name.lastIndexOf('.');
  return dot < 0 ? '' : name.slice(dot + 1).toLowerCase();
}

/**
 * How to show a file, from its name and, for names that do not say it, its first bytes: a NUL among
 * them means binary.
 */
export function fileKind(path: string, head?: Uint8Array): FileKind {
  const ext = extension(path);
  if (Object.hasOwn(IMAGES, ext)) return { view: 'image' };
  const language = LANGUAGES[ext];
  if (language) return { view: 'text', language };
  if (head && head.subarray(0, 8000).includes(0)) return { view: 'binary' };
  return { view: 'text', language: 'plain' };
}
