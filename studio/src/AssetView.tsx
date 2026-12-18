/**
 * The Project view's Assets (assetList.ts): every asset of the project in groups, a picture beside the ones that
 * have one, and below the list what the chosen asset uses and what uses it. A click chooses an asset, a double
 * click (or Enter) opens it; the groups of scenes, actors, levels and sprites make new ones; the list comes from the server (GET /api/assets) and is read again when something
 * changes on disk.
 */
import { useEffect, useMemo, useRef, useState } from 'react';
import type { Api, AssetEntry, AssetList } from './api';
import { grouped, MADE, noteOf, usedBy, usesOf, withMade } from './assetList';

/** Object URLs of the pictures the list shows, read again when they change on disk. */
function usePictures(api: Api, paths: string[], refresh: { count: number; dirs: ReadonlySet<string> }): ReadonlyMap<string, string> {
  const [urls, setUrls] = useState<ReadonlyMap<string, string>>(new Map());
  const now = useRef(urls);
  now.current = urls;
  const key = paths.join('\n');
  useEffect(() => {
    let live = true;
    const wanted = key === '' ? [] : key.split('\n');
    const stale = (p: string) => refresh.dirs.has('') || refresh.dirs.has(p);
    const missing = wanted.filter((p) => !now.current.has(p) || stale(p));
    void Promise.all(missing.map(async (p) => {
      try {
        return [p, URL.createObjectURL(new Blob([(await api.read(p)).slice()], { type: 'image/png' }))] as const;
      } catch {
        return null;
      }
    })).then((got) => {
      if (!live) {
        got.forEach((g) => g && URL.revokeObjectURL(g[1]));
        return;
      }
      setUrls((old) => {
        const next = new Map(old);
        for (const g of got) {
          if (!g) continue;
          const before = next.get(g[0]);
          if (before) URL.revokeObjectURL(before);
          next.set(g[0], g[1]);
        }
        for (const [p, u] of next) {
          if (!wanted.includes(p)) {
            URL.revokeObjectURL(u);
            next.delete(p);
          }
        }
        return next;
      });
    });
    return () => { live = false; };
  }, [api, key, refresh]);
  useEffect(() => () => now.current.forEach((u) => URL.revokeObjectURL(u)), []);
  return urls;
}

/** A picture in 24 x 24 pixels: the whole of it, or its first sprite of `cell` pixels. */
function Small({ url, cell }: { url: string; cell: number | null }) {
  const [width, setWidth] = useState<number | null>(null);
  if (cell === null) return <img src={url} alt="" />;
  const scale = 24 / cell;
  return (
    <span className="asset-cell">
      <img
        src={url}
        alt=""
        style={width === null ? { visibility: 'hidden' } : { width: width * scale, maxWidth: 'none', maxHeight: 'none' }}
        onLoad={(e) => setWidth(e.currentTarget.naturalWidth)}
      />
    </span>
  );
}

/** The kind of asset the list makes, with the folders of [assets]. */
export type NewAsset = (kind: (typeof MADE)[number]['kind'], folders: string[]) => void;

export function AssetExplorer({ api, refresh, open, dirty, onOpen, onNew, onError }: {
  api: Api;
  refresh: { count: number; dirs: ReadonlySet<string> };
  /** the path of the asset whose tab is shown, marked in the list */
  open: string | null;
  /** the assets with changes that are not saved */
  dirty: ReadonlySet<string>;
  onOpen: (asset: AssetEntry) => void;
  onNew: NewAsset;
  onError: (message: string) => void;
}) {
  const [list, setList] = useState<AssetList | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    api.assets().then((l) => { if (live) setList(l); }).catch((e) => onError(`The assets: ${(e as Error).message}`));
    return () => { live = false; };
  }, [api, refresh.count, onError]);

  const assets = useMemo(() => list?.assets ?? [], [list]);
  const groups = useMemo(() => grouped(assets), [assets]);
  const pictures = usePictures(api, useMemo(() => [...new Set(assets.flatMap((a) => (a.picture ? [a.picture] : [])))].sort(), [assets]), refresh);
  const current = assets.find((a) => a.path === chosen) ?? null;

  const entry = (a: AssetEntry) => {
    const url = a.picture ? pictures.get(a.picture) : undefined;
    const note = noteOf(a);
    return (
      <li key={a.path}>
        <div
          className={`asset${a.path === chosen ? ' selected' : ''}${a.path === open ? ' open' : ''}`}
          onClick={() => setChosen(a.path)}
          onDoubleClick={() => onOpen(a)}
          onKeyDown={(e) => { if (e.key === 'Enter') onOpen(a); }}
          tabIndex={0}
          title={a.path}
        >
          <span className="asset-picture">{url && <Small url={url} cell={a.cell} />}</span>
          <span className="asset-name">{a.name}{dirty.has(a.path) ? ' •' : ''}</span>
          {note && <span className="note">{note}</span>}
        </div>
      </li>
    );
  };

  const link = (a: AssetEntry) => (
    <li key={a.path}>
      <button className="link" onClick={() => setChosen(a.path)} onDoubleClick={() => onOpen(a)} title={a.path}>{a.name}</button>
    </li>
  );

  return (
    <div className="asset-explorer">
      <div className="asset-groups">
        {list && assets.length === 0 && <p className="note sidebar-note">No assets yet: sprite files, level files, pictures and the files of [assets].</p>}
        {(list ? withMade(groups) : groups).map((g) => {
          const made = MADE.find((m) => m.group === g.title);
          return (
            <section key={g.title}>
              <div className="toolbar">
                <span className="sidebar-title">{g.title}</span>
                {made && list && <button onClick={() => onNew(made.kind, list.folders)} title={made.label}>+ {made.kind === 'actor' ? 'Actor' : made.kind[0].toUpperCase() + made.kind.slice(1)}</button>}
              </div>
              <ul className="assets">{g.assets.map(entry)}</ul>
            </section>
          );
        })}
      </div>
      {current && (
        <div className="asset-uses">
          <div className="sidebar-title">{current.name}</div>
          <div className="note">{current.path}</div>
          <div className="asset-uses-lists">
            <div>
              <span className="note">uses</span>
              <ul>{usesOf(assets, current).map(link)}</ul>
              {usesOf(assets, current).length === 0 && <span className="note">nothing</span>}
            </div>
            <div>
              <span className="note">used by</span>
              <ul>{usedBy(assets, current.path).map(link)}</ul>
              {usedBy(assets, current.path).length === 0 && <span className="note">nothing</span>}
            </div>
          </div>
          <button onClick={() => onOpen(current)}>Open</button>
        </div>
      )}
    </div>
  );
}

