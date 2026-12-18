/**
 * The client of the studio's server (server/src/api.rs has the requests). Every request carries the
 * token of the address the server printed: the page takes it from `?token=` once, keeps it for the tab
 * and takes it out of the address bar, so it is not in the history or a shared screenshot.
 */
import type { Menus } from './assets';

export interface ProjectInfo {
  name: string;
  folder: string;
  /** this machine's desktop target: linux or win64 */
  desktop: string;
  /** whether the server found the kit's command, so that the game can be built */
  superdevkit: boolean;
  /** the sound effects' file (`[sound] sfx` of superdevkit.toml), null without */
  sfx: string | null;
}

/** A sample converted by the kit's converter (POST /api/sfx/sample, server/src/sound.rs). */
export interface SampleResult {
  source: { rate: number; channels: number; bits: number; float: boolean; frames: number };
  /** the DSP's pitch register, and the rate it plays at */
  pitch: number;
  rate: number;
  bytes: number;
  blocks: number;
  /** how long the library lets the voice play */
  frames: number;
  clipped: number;
  filters: number[];
  samples: number;
  seconds: number;
  /** signal to error in dB; null when the BRR is exact */
  snr: number | null;
  /** base64 of 16-bit samples: what went into the encoder (at `rate`), the voice as the SNES plays it (32 kHz) */
  input: string;
  played: string;
}

/** A whole sfx.json checked as the build checks it (POST /api/sfx/check). */
export interface BankCheck {
  /** whether the file could be read; if not, nothing was converted */
  read: boolean;
  /** the build's messages, "path:line: ..."; empty when it would go on */
  errors: string[];
  /** what the build prints when it makes the C */
  lines: string[];
  bytes: number;
  space: number;
  entries: number;
  /** the game has songs of Krautrecker's, which leave less room; only the build checks that */
  songs: boolean;
  effects: { index: number; bytes: number; pitch: number; frames: number; clipped: number }[];
}

/** How a cell looks (server/src/maps.rs): a block of a sheet, mirrored or not, or its 8 x 8 tiles; without a sheet the backdrop. */
export interface MapLook {
  kind: number;
  sheet: string | null;
  /** the kind's palette, before a level puts another in its place */
  palette: string | null;
  block: number | null;
  /** mirrored left to right, top to bottom */
  x: boolean;
  y: boolean;
  tiles: (number | null)[] | null;
}

/** A level file checked as the build checks it, with the look of every cell (POST /api/map/looks). */
export interface MapLooks {
  /** whether the file, its pictures and kinds could be read; if not, there are no looks */
  read: boolean;
  /** the build's mistake, "path, line N: ..."; empty when it would make the header */
  errors: string[];
  /** the name of its header, and whether superdevkit.toml lists it under [levels] */
  name: string;
  listed: boolean;
  cell: number;
  sheets: { name: string; file: string; width: number; height: number; blocks: number; palette: boolean }[];
  looks: MapLook[];
  /** a number into `looks` a cell; null for a level the build refuses */
  levels: ({ width: number; height: number; cells: number[][] } | null)[];
  /** each kind as a cell of its own */
  kinds: MapLook[];
}

/** A level file of the project (GET /api/map/files). */
export interface MapFile {
  path: string;
  name: string;
  listed: boolean;
}

/** A picture's pixels (GET /api/map/picture): base64 of a colour a pixel with a palette, else of red, green, blue, alpha. */
export interface MapPicture {
  width: number;
  height: number;
  palette: [number, number, number, number][] | null;
  pixels: string;
}

/** An asset of the project, with the paths of the assets it names (GET /api/assets, server/src/assets.rs). */
export interface AssetEntry {
  kind: 'game' | 'sprite' | 'anim' | 'actor' | 'scene' | 'level' | 'picture' | 'song' | 'sfx' | 'aseprite';
  /** the name the files know it by; for a file without one, its file's name */
  name: string;
  path: string;
  uses: string[];
  /** the PNG that shows it small, if it has one */
  picture: string | null;
  /** the size of a sprite of that PNG, whose first one shows it (a sprite or animation file) */
  cell: number | null;
}

/** The asset view's list: the folders of [assets], where a new asset file goes, and every asset. */
export interface AssetList {
  folders: string[];
  assets: AssetEntry[];
}

/** What the pixel art editor draws (GET /api/pixels/files, server/src/pixels.rs). */
export interface PixelFiles {
  /** the folders of [assets], where a new sprite file goes */
  folders: string[];
  /** the sprite files (*.sprite.json) */
  sprites: string[];
  /** the PNGs, with their size and whether they have a palette */
  pictures: { path: string; width: number; height: number; indexed: boolean }[];
  /** Aseprite's files, which the view imports */
  aseprite: string[];
}

/** A build or a run of the game (server/src/jobs.rs). */
/** The Game view's check of the asset files (server/src/game.rs). */
export interface GameCheck {
  /** the asset files of [assets] */
  files: string[];
  /** the build's first mistake, as it prints it, or null */
  error: string | null;
  menus: Menus;
}

export interface Job {
  id: number;
  command: 'build' | 'run';
  target: string;
  running: boolean;
  /** the exit code; null while it runs or when a signal ended it */
  exit: number | null;
  stopped: boolean;
  /** a build the compiler explorer started when a file was saved: the Output panel does not show it */
  quiet?: boolean;
  lines: string[];
}

/** The compiler explorer's view of the last build (server/src/explorer.rs). */
export interface ExplorerOverview {
  /** the listing it read, none before the first build */
  listing: string | null;
  /** when the listing was written, in milliseconds since 1970 */
  built: number | null;
  functions: ExplorerFunction[];
}

export interface ExplorerFunction {
  label: string;
  name: string;
  /** the project's path, or the kit's marked `(kit) ` */
  file: string | null;
  first: number | null;
  last: number | null;
  /** master cycles, `unbounded` or `never`, as the timing report has them */
  best: string | null;
  worst: string | null;
  note: string | null;
  /** inlined at every call: no code of its own, its copies are in its callers */
  inlined: boolean;
  /** its most expensive lines */
  hot: { name: string; line: number; cost: string; text: string }[];
}

export interface ExplorerCode {
  kind: 'op' | 'label' | 'directive' | 'note';
  text: string;
  /** an instruction's master cycles: `34`, `12/18` (a branch not taken, taken) */
  cycles: string | null;
}

/** The code of one C line. */
export interface ExplorerBlock {
  file: string | null;
  line: number | null;
  text: string | null;
  /** the line's sum, `262 mc + calls`; none on a line with a label inside it */
  cost: string | null;
  code: ExplorerCode[];
}

export interface ExplorerDetail {
  function: ExplorerFunction;
  source: { line: number; text: string }[];
  /** its own code (caller null), or each copy of a function inlined at every call */
  copies: { caller: string | null; blocks: ExplorerBlock[] }[];
}

/** What the server tells the page (GET /api/events). */
export interface ServerEvents {
  /** paths that changed on disk; "" means read everything again */
  change: (paths: string[]) => void;
  jobStart: (job: Job) => void;
  jobLine: (id: number, line: string) => void;
  jobEnd: (id: number, exit: number | null, stopped: boolean) => void;
  /** the page fell behind and lost events: read the files and the job again */
  lost: () => void;
  connected: (up: boolean) => void;
}

export interface Entry {
  name: string;
  dir: boolean;
  size: number;
}

/** An answer of the server that is not a success, with its status and the server's reason. */
export class ApiError extends Error {
  readonly status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

const TOKEN_KEY = 'superdevkit-studio-token';

/** The token: from the address (then kept and taken out of it), else the one kept for this tab. */
export function takeToken(location: Location, storage: Storage, history: History): string | null {
  const params = new URLSearchParams(location.search);
  const fromUrl = params.get('token');
  if (fromUrl) {
    storage.setItem(TOKEN_KEY, fromUrl);
    params.delete('token');
    const rest = params.toString();
    history.replaceState(null, '', location.pathname + (rest ? `?${rest}` : '') + location.hash);
    return fromUrl;
  }
  return storage.getItem(TOKEN_KEY);
}

/** A path for a URL: each name encoded, the slashes kept. */
export function encodePath(path: string): string {
  return path.split('/').map(encodeURIComponent).join('/');
}

export class Api {
  private readonly token: string;
  private readonly fetchFn: typeof fetch;

  constructor(token: string, fetchFn: typeof fetch = (...args) => fetch(...args)) {
    this.token = token;
    this.fetchFn = fetchFn;
  }

  private async request(method: string, url: string, body?: BodyInit, type?: string): Promise<Response> {
    const headers: Record<string, string> = { Authorization: `Bearer ${this.token}` };
    if (type) headers['Content-Type'] = type;
    const response = await this.fetchFn(url, { method, headers, body });
    if (!response.ok) {
      let reason = response.statusText;
      try {
        reason = ((await response.json()) as { error?: string }).error ?? reason;
      } catch {
        // (not JSON: keep the status text)
      }
      throw new ApiError(response.status, reason);
    }
    return response;
  }

  async project(): Promise<ProjectInfo> {
    return (await this.request('GET', '/api/project')).json();
  }

  async list(dir: string): Promise<Entry[]> {
    return (await this.request('GET', dir === '' ? '/api/dirs' : `/api/dirs/${encodePath(dir)}`)).json();
  }

  /** Whether a file or folder is there, by its folder's list (a read of a missing file is an error the browser logs). */
  async exists(path: string): Promise<boolean> {
    const at = path.lastIndexOf('/');
    try {
      return (await this.list(at < 0 ? '' : path.slice(0, at))).some((e) => e.name === path.slice(at + 1));
    } catch {
      return false;
    }
  }

  async read(path: string): Promise<Uint8Array> {
    return new Uint8Array(await (await this.request('GET', `/api/files/${encodePath(path)}`)).arrayBuffer());
  }

  /** Writes a file, a new one or over an old one. */
  async write(path: string, content: string | Uint8Array): Promise<void> {
    const body = typeof content === 'string' ? content : new Blob([content.slice()]);
    await this.request('PUT', `/api/files/${encodePath(path)}`, body, 'application/octet-stream');
  }

  async makeDir(path: string): Promise<void> {
    await this.request('POST', `/api/dirs/${encodePath(path)}`);
  }

  /** Removes a file, or a folder with all it holds. */
  async remove(path: string): Promise<void> {
    await this.request('DELETE', `/api/entries/${encodePath(path)}`);
  }

  async move(from: string, to: string): Promise<void> {
    await this.request('POST', '/api/move', JSON.stringify({ from, to }), 'application/json');
  }

  /** The current or last job, null before the first. */
  async job(): Promise<Job | null> {
    return (await this.request('GET', '/api/jobs')).json();
  }

  /** Starts `superdevkit build|run TARGET` in the project folder. */
  async startJob(command: 'build' | 'run', target: string, debug = false, quiet = false): Promise<Job> {
    return (await this.request('POST', '/api/jobs', JSON.stringify({ command, target, debug, quiet }), 'application/json')).json();
  }

  /** The functions of the last SNES build, for the compiler explorer. */
  async explorer(): Promise<ExplorerOverview> {
    return (await this.request('GET', '/api/explorer')).json();
  }

  /** One function of the last SNES build: its C lines and its code, or its copies. */
  async explorerFunction(label: string): Promise<ExplorerDetail> {
    return (await this.request('GET', `/api/explorer/function?label=${encodeURIComponent(label)}`)).json();
  }

  async stopJob(): Promise<void> {
    await this.request('POST', '/api/jobs/stop');
  }

  /** Converts a WAV file of the project with a sample's settings. */
  async sfxSample(file: string, settings: { rate: number; treble: number; gain: number; trim: boolean; volume: number }): Promise<SampleResult> {
    return (await this.request('POST', '/api/sfx/sample', JSON.stringify({ file, ...settings }), 'application/json')).json();
  }

  /** Checks the sfx.json at `path`, with `text` rather than the file's when given. */
  async sfxCheck(path: string, text?: string): Promise<BankCheck> {
    return (await this.request('POST', '/api/sfx/check', JSON.stringify({ path, text }), 'application/json')).json();
  }

  /** The level files of the project. */
  async mapFiles(): Promise<MapFile[]> {
    return (await this.request('GET', '/api/map/files')).json();
  }

  /** Checks the level file at `path`, with `text` rather than the file's when given, and the looks of its cells. */
  async mapLooks(path: string, text?: string): Promise<MapLooks> {
    return (await this.request('POST', '/api/map/looks', JSON.stringify({ path, text }), 'application/json')).json();
  }

  /** A picture of the project as the build reads it. */
  async mapPicture(path: string): Promise<MapPicture> {
    return (await this.request('GET', `/api/map/picture?path=${encodeURIComponent(path)}`)).json();
  }

  /** The sprite files and pictures the pixel art editor draws. */
  async pixelFiles(): Promise<PixelFiles> {
    return (await this.request('GET', '/api/pixels/files')).json();
  }

  /** Every asset of the project, with what each one names. */
  async assets(): Promise<AssetList> {
    return (await this.request('GET', '/api/assets')).json();
  }

  /** The asset files checked as the build checks them, with the texts not saved yet in place of their files. */
  async gameCheck(texts: Record<string, string>): Promise<GameCheck> {
    return (await this.request('POST', '/api/game/check', JSON.stringify({ texts }), 'application/json')).json();
  }

  /** Listens to the server's events; returns the way to stop. */
  watch(on: ServerEvents): () => void {
    const source = new EventSource(`/api/events?token=${encodeURIComponent(this.token)}`);
    const listen = <T>(name: string, handle: (data: T) => void) =>
      source.addEventListener(name, (e) => handle(JSON.parse((e as MessageEvent<string>).data) as T));
    listen<string[]>('change', on.change);
    listen<Job>('job-start', on.jobStart);
    listen<{ id: number; line: string }>('job-line', (d) => on.jobLine(d.id, d.line));
    listen<{ id: number; exit: number | null; stopped: boolean }>('job-end', (d) => on.jobEnd(d.id, d.exit, d.stopped));
    listen<null>('lost', on.lost);
    source.onopen = () => on.connected(true);
    source.onerror = () => on.connected(false);
    return () => source.close();
  }
}
