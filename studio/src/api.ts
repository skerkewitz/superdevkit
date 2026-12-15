/**
 * The client of the studio's server (server/src/api.rs has the requests). Every request carries the
 * token of the address the server printed: the page takes it from `?token=` once, keeps it for the tab
 * and takes it out of the address bar, so it is not in the history or a shared screenshot.
 */

export interface ProjectInfo {
  name: string;
  folder: string;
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

  /** Calls `changed` with the paths that changed on disk ("" means: read everything again); returns the way to stop. */
  watch(changed: (paths: string[]) => void, connected: (up: boolean) => void): () => void {
    const source = new EventSource(`/api/events?token=${encodeURIComponent(this.token)}`);
    source.addEventListener('change', (e) => changed(JSON.parse((e as MessageEvent<string>).data) as string[]));
    source.onopen = () => connected(true);
    source.onerror = () => connected(false);
    return () => source.close();
  }
}
