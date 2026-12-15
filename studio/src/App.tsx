/**
 * The studio: the project's files on the left, the open files as tabs on the right. Everything goes
 * through the server's API; what changes on disk (an agent writing, the build) reaches the page by its
 * events, so the tree and the open files stay current.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Api, ApiError, type ProjectInfo } from './api';
import { Editor } from './Editor';
import { badName, baseName, fileKind, isInside, join, parent, type FileKind } from './paths';
import { Tree } from './Tree';

interface OpenFile {
  path: string;
  kind: FileKind;
  /** what the editor holds */
  text: string;
  /** what is on disk, as far as the studio knows */
  saved: string;
  /** rises when the file was read again, so the editor takes the new text */
  revision: number;
  /** changed on disk while it had changes in the editor; or removed there */
  onDisk: 'same' | 'changed' | 'removed';
  /** a picture, as an object URL */
  imageUrl?: string;
  size: number;
}

const decoder = new TextDecoder();

export function App({ api }: { api: Api }) {
  const [project, setProject] = useState<ProjectInfo | null>(null);
  const [connected, setConnected] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [tabs, setTabs] = useState<OpenFile[]>([]);
  const [active, setActive] = useState<string | null>(null);
  const [selected, setSelected] = useState<{ path: string; dir: boolean }>({ path: '', dir: true });
  const [refresh, setRefresh] = useState({ count: 0, dirs: new Set<string>() as ReadonlySet<string> });
  // the tabs as they are now, for the listener of changes, which is made once
  const tabsNow = useRef(tabs);
  tabsNow.current = tabs;

  const fail = useCallback((message: string) => setError(message), []);
  const report = useCallback((e: unknown) => setError(e instanceof Error ? e.message : String(e)), []);

  useEffect(() => {
    api.project().then(setProject).catch((e) => {
      setError(e instanceof ApiError && e.status === 401
        ? 'The studio does not know this page: open the address superdevkit-studio printed.'
        : `The studio's server does not answer: ${(e as Error).message}`);
    });
  }, [api]);

  const readFile = useCallback(async (path: string): Promise<Omit<OpenFile, 'revision' | 'onDisk'>> => {
    const bytes = await api.read(path);
    const kind = fileKind(path, bytes);
    if (kind.view === 'image') {
      const type = path.toLowerCase().endsWith('.svg') ? 'image/svg+xml' : '';
      const imageUrl = URL.createObjectURL(new Blob([bytes.slice()], type ? { type } : {}));
      return { path, kind, text: '', saved: '', imageUrl, size: bytes.length };
    }
    const text = kind.view === 'text' ? decoder.decode(bytes) : '';
    return { path, kind, text, saved: text, size: bytes.length };
  }, [api]);

  // what changed on disk: the folders in the tree, and the open files
  useEffect(() => api.watch((paths) => {
    const dirs = new Set<string>();
    for (const p of paths) {
      dirs.add(parent(p));
      dirs.add(p);
    }
    setRefresh((old) => ({ count: old.count + 1, dirs }));
    const everything = paths.includes('');
    for (const tab of tabsNow.current) {
      if (!everything && !paths.includes(tab.path)) continue;
      readFile(tab.path).then((fresh) => setTabs((now) => now.map((t) => {
        if (t.path !== tab.path) return t;
        if (fresh.kind.view === 'image') {
          if (t.imageUrl) URL.revokeObjectURL(t.imageUrl);
          return { ...t, ...fresh, revision: t.revision + 1, onDisk: 'same' };
        }
        if (fresh.saved === t.saved) return t.onDisk === 'removed' ? { ...t, onDisk: 'same' } : t;   // (our own save)
        if (t.text !== t.saved) return { ...t, onDisk: 'changed' };   // keep the person's changes
        return { ...t, text: fresh.text, saved: fresh.saved, size: fresh.size, revision: t.revision + 1, onDisk: 'same' };
      }))).catch(() => setTabs((now) => now.map((t) => (t.path === tab.path ? { ...t, onDisk: 'removed' } : t))));
    }
  }, setConnected), [api, readFile]);

  // a warning before the page closes with unsaved changes
  const dirty = tabs.some((t) => t.text !== t.saved);
  useEffect(() => {
    if (!dirty) return;
    const warn = (e: BeforeUnloadEvent) => e.preventDefault();
    window.addEventListener('beforeunload', warn);
    return () => window.removeEventListener('beforeunload', warn);
  }, [dirty]);

  const open = useCallback(async (path: string) => {
    setActive(path);
    if (tabs.some((t) => t.path === path)) return;
    try {
      const file = await readFile(path);
      setTabs((old) => (old.some((t) => t.path === path) ? old : [...old, { ...file, revision: 0, onDisk: 'same' }]));
    } catch (e) {
      report(e);
    }
  }, [tabs, readFile, report]);

  const close = (path: string) => {
    const tab = tabs.find((t) => t.path === path);
    if (tab && tab.text !== tab.saved && !window.confirm(`${baseName(path)} has changes that are not saved. Close it anyway?`)) return;
    if (tab?.imageUrl) URL.revokeObjectURL(tab.imageUrl);
    const rest = tabs.filter((t) => t.path !== path);
    setTabs(rest);
    if (active === path) setActive(rest.at(-1)?.path ?? null);
  };

  const save = useCallback(async (path: string) => {
    const tab = tabs.find((t) => t.path === path);
    if (!tab || tab.kind.view !== 'text') return;
    if (tab.onDisk === 'changed' && !window.confirm(`${baseName(path)} was changed on disk too. Write yours over it?`)) return;
    try {
      await api.write(path, tab.text);
      setTabs((old) => old.map((t) => (t.path === path ? { ...t, saved: tab.text, onDisk: 'same' } : t)));
    } catch (e) {
      report(e);
    }
  }, [api, tabs, report]);

  const reload = async (path: string) => {
    try {
      const fresh = await readFile(path);
      setTabs((old) => old.map((t) => (t.path === path ? { ...t, ...fresh, revision: t.revision + 1, onDisk: 'same' } : t)));
    } catch (e) {
      report(e);
    }
  };

  // the folder new entries go into: the selected folder, or the folder of the selected file
  const target = selected.dir ? selected.path : parent(selected.path);

  const create = async (dir: boolean) => {
    const name = window.prompt(`New ${dir ? 'folder' : 'file'} in ${target === '' ? project?.folder ?? 'the project' : target}:`);
    if (name === null) return;
    const why = badName(name);
    if (why) return fail(why);
    const path = join(target, name);
    try {
      if (dir) {
        await api.makeDir(path);
      } else {
        await api.write(path, '');
        void open(path);
      }
      setSelected({ path, dir });
    } catch (e) {
      report(e);
    }
  };

  const rename = async () => {
    const from = selected.path;
    if (from === '') return;
    const name = window.prompt(`New name for ${from}:`, baseName(from));
    if (name === null || name === baseName(from)) return;
    const why = badName(name);
    if (why) return fail(why);
    const to = join(parent(from), name);
    try {
      await api.move(from, to);
      setTabs((old) => old.map((t) => (isInside(t.path, from) ? { ...t, path: to + t.path.slice(from.length) } : t)));
      if (active && isInside(active, from)) setActive(to + active.slice(from.length));
      setSelected({ path: to, dir: selected.dir });
    } catch (e) {
      report(e);
    }
  };

  const remove = async () => {
    const path = selected.path;
    if (path === '') return;
    if (!window.confirm(selected.dir ? `Remove the folder ${path} with all it holds?` : `Remove ${path}?`)) return;
    try {
      await api.remove(path);
      for (const t of tabs) if (isInside(t.path, path) && t.imageUrl) URL.revokeObjectURL(t.imageUrl);
      const rest = tabs.filter((t) => !isInside(t.path, path));
      setTabs(rest);
      if (active && isInside(active, path)) setActive(rest.at(-1)?.path ?? null);
      setSelected({ path: parent(path), dir: true });
    } catch (e) {
      report(e);
    }
  };

  const current = useMemo(() => tabs.find((t) => t.path === active) ?? null, [tabs, active]);

  return (
    <div className="studio">
      <header className="topbar">
        <span className="brand">superdevkit studio</span>
        <span className="project">{project?.name ?? '…'}</span>
        <span className={`status ${connected ? 'up' : 'down'}`} title={connected ? 'Changes on disk arrive' : 'No connection to the server'}>
          {connected ? '● live' : '○ offline'}
        </span>
      </header>
      {error && (
        <div className="error" role="alert">
          <span>{error}</span>
          <button onClick={() => setError(null)} aria-label="Dismiss">×</button>
        </div>
      )}
      <div className="main">
        <aside className="sidebar">
          <div className="toolbar">
            <button onClick={() => void create(false)} title="New file">+ File</button>
            <button onClick={() => void create(true)} title="New folder">+ Folder</button>
            <button onClick={() => void rename()} disabled={selected.path === ''} title="Rename">Rename</button>
            <button onClick={() => void remove()} disabled={selected.path === ''} title="Delete">Delete</button>
          </div>
          {project && (
            <Tree
              api={api}
              projectName={project.folder}
              refresh={refresh.count}
              changedDirs={refresh.dirs}
              selected={selected.path}
              onSelect={(path, dir) => setSelected({ path, dir })}
              onOpen={(path) => void open(path)}
              onError={fail}
            />
          )}
        </aside>
        <section className="content">
          <nav className="tabs">
            {tabs.map((t) => (
              <div
                key={t.path}
                className={`tab${t.path === active ? ' active' : ''}`}
                onClick={() => setActive(t.path)}
                title={t.path}
              >
                <span>{baseName(t.path)}{t.text !== t.saved ? ' •' : ''}</span>
                <button onClick={(e) => { e.stopPropagation(); close(t.path); }} aria-label={`Close ${t.path}`}>×</button>
              </div>
            ))}
          </nav>
          {current ? (
            <div className="file">
              {current.onDisk !== 'same' && (
                <div className="notice">
                  {current.onDisk === 'changed'
                    ? <>The file was changed on disk. <button onClick={() => void reload(current.path)}>Take the disk’s</button> or save to keep yours.</>
                    : <>The file was removed on disk. Saving writes it again.</>}
                </div>
              )}
              {current.kind.view === 'text' && (
                <Editor
                  key={current.path}
                  text={current.text}
                  revision={current.revision}
                  language={current.kind.language}
                  onChange={(text) => setTabs((old) => old.map((t) => (t.path === current.path ? { ...t, text } : t)))}
                  onSave={() => void save(current.path)}
                />
              )}
              {current.kind.view === 'image' && (
                <div className="image"><img src={current.imageUrl} alt={current.path} /></div>
              )}
              {current.kind.view === 'binary' && (
                <div className="empty">{current.path}: {current.size} bytes, not text. A lab for it comes later.</div>
              )}
            </div>
          ) : (
            <div className="empty">Choose a file on the left.</div>
          )}
        </section>
      </div>
    </div>
  );
}
