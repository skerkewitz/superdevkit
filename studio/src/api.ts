/**
 * The client of the studio's server (server/src/api.rs has the requests). Every request carries the
 * token of the address the server printed: the page takes it from `?token=` once, keeps it for the tab
 * and takes it out of the address bar, so it is not in the history or a shared screenshot.
 */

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

/** A build or a run of the game (server/src/jobs.rs). */
export interface Job {
  id: number;
  command: 'build' | 'run';
  target: string;
  running: boolean;
  /** the exit code; null while it runs or when a signal ended it */
  exit: number | null;
  stopped: boolean;
  lines: string[];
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
  async startJob(command: 'build' | 'run', target: string, debug = false): Promise<Job> {
    return (await this.request('POST', '/api/jobs', JSON.stringify({ command, target, debug }), 'application/json')).json();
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
