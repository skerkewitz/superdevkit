import { describe, expect, it } from 'vitest';
import { Api, ApiError, encodePath, takeToken } from './api';

/** A fetch that records its calls and answers with `status` and `body`. */
function fakeFetch(status: number, body: unknown) {
  const calls: { url: string; init: RequestInit }[] = [];
  const fn = (async (url: string, init: RequestInit) => {
    calls.push({ url, init });
    const text = typeof body === 'string' ? body : JSON.stringify(body);
    return new Response(status === 204 ? null : text, { status });
  }) as unknown as typeof fetch;
  return { fn, calls };
}

describe('the token', () => {
  it('comes from the address once, then from the tab', () => {
    const kept = new Map<string, string>();
    const storage = { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v) } as Storage;
    let address = '';
    const history = { replaceState: (_s: unknown, _t: string, url: string) => { address = url; } } as History;
    const location = { search: '?token=abc&x=1', pathname: '/', hash: '' } as Location;
    expect(takeToken(location, storage, history)).toBe('abc');
    expect(address).toBe('/?x=1');
    expect(takeToken({ search: '', pathname: '/', hash: '' } as Location, storage, history)).toBe('abc');
  });
});

describe('the API client', () => {
  it('sends the token and encodes each name of a path', async () => {
    const { fn, calls } = fakeFetch(200, [{ name: 'main.c', dir: false, size: 3 }]);
    const entries = await new Api('t0k', fn).list('src/my files');
    expect(entries[0].name).toBe('main.c');
    expect(calls[0].url).toBe('/api/dirs/src/my%20files');
    expect((calls[0].init.headers as Record<string, string>).Authorization).toBe('Bearer t0k');
  });

  it('lists the project folder without a path', async () => {
    const { fn, calls } = fakeFetch(200, []);
    await new Api('t', fn).list('');
    expect(calls[0].url).toBe('/api/dirs');
  });

  it('writes with PUT and moves with a JSON body', async () => {
    const { fn, calls } = fakeFetch(204, '');
    const api = new Api('t', fn);
    await api.write('src/main.c', 'int x;');
    await api.move('a.c', 'b.c');
    expect(calls[0].init.method).toBe('PUT');
    expect(calls[0].url).toBe('/api/files/src/main.c');
    expect(calls[1].init.body).toBe('{"from":"a.c","to":"b.c"}');
  });

  it("reports the server's reason", async () => {
    const { fn } = fakeFetch(403, { error: 'outside the project' });
    const error = await new Api('t', fn).read('x').catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).status).toBe(403);
    expect((error as ApiError).message).toBe('outside the project');
  });

  it('keeps slashes and encodes the rest', () => {
    expect(encodePath('a b/c#d')).toBe('a%20b/c%23d');
  });
});
