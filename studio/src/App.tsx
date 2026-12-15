/**
 * The studio: the project's files on the left, the open files as tabs on the right, the output of the
 * last build or run below them; the game's web build is a tab too. Everything goes through the server's
 * API; what changes on disk (an agent writing, the build) and what a job prints reach the page by its
 * events, so the tree, the open files and the output stay current. The project's sfx.json opens in the
 * BRR Lab (SoundLab.tsx), a second view of its text.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Api, ApiError, type Job, type ProjectInfo } from './api';
import { Editor, type Goto } from './Editor';
import { Output } from './Output';
import { SoundLab } from './SoundLab';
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
  /** where the editor goes when it opens or this changes (a place in the build's output) */
  goto?: Goto;
  /** sfx.json shown in the BRR Lab rather than as text */
  lab?: boolean;
}

const decoder = new TextDecoder();

/** The tab of the game's web build. */
const GAME = ':game';

/** The targets the studio offers, with the desktop's of this machine. */
function targets(desktop: string): { id: string; label: string }[] {
  return [
    { id: 'web', label: 'Web (here)' },
    { id: desktop, label: `Desktop (${desktop})` },
    { id: 'snes', label: 'SNES (Mesen)' },
  ];
}

export function App({ api }: { api: Api }) {
  const [project, setProject] = useState<ProjectInfo | null>(null);
  const [connected, setConnected] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [tabs, setTabs] = useState<OpenFile[]>([]);
  const [active, setActive] = useState<string | null>(null);
  const [selected, setSelected] = useState<{ path: string; dir: boolean }>({ path: '', dir: true });
  const [refresh, setRefresh] = useState({ count: 0, dirs: new Set<string>() as ReadonlySet<string> });
  const [job, setJob] = useState<Job | null>(null);
  const [outputOpen, setOutputOpen] = useState(false);
  const [target, setTarget] = useState('web');
  // rises with every web build that is shown, so the game's frame loads it anew
  const [gameRun, setGameRun] = useState(0);
  // the id of a web build that is to be shown when it ends well ("Run" on the web)
  const showWhenBuilt = useRef<number | null>(null);
  // the tabs as they are now, for the listener of changes, which is made once
  const tabsNow = useRef(tabs);
  tabsNow.current = tabs;

  const fail = useCallback((message: string) => setError(message), []);
  const report = useCallback((e: unknown) => setError(e instanceof Error ? e.message : String(e)), []);

  useEffect(() => {
    api.job().then(setJob).catch(() => {});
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

  // what changed on disk (the folders in the tree, the open files), and what the job prints
  const showGame = useCallback(() => {
    setGameRun((n) => n + 1);
    setTabs((old) => (old.some((t) => t.path === GAME) ? old
      : [...old, { path: GAME, kind: { view: 'game' }, text: '', saved: '', revision: 0, onDisk: 'same', size: 0 }]));
    setActive(GAME);
  }, []);

  const changed = useCallback((paths: string[]) => {
    const dirs = new Set<string>();
    for (const p of paths) {
      dirs.add(parent(p));
      dirs.add(p);
    }
    setRefresh((old) => ({ count: old.count + 1, dirs }));
    const everything = paths.includes('');
    for (const tab of tabsNow.current) {
      if (tab.kind.view === 'game' || (!everything && !paths.includes(tab.path))) continue;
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
  }, [readFile]);

  useEffect(() => api.watch({
    change: changed,
    jobStart: (started) => { setJob(started); setOutputOpen(true); },
    jobLine: (id, line) => setJob((j) => (j && j.id === id ? { ...j, lines: [...j.lines, line] } : j)),
    jobEnd: (id, exit, stopped) => {
      setJob((j) => (j && j.id === id ? { ...j, running: false, exit, stopped } : j));
      if (showWhenBuilt.current === id) {
        showWhenBuilt.current = null;
        if (exit === 0 && !stopped) showGame();
      }
    },
    lost: () => { changed(['']); api.job().then(setJob).catch(() => {}); },
    connected: setConnected,
  }), [api, changed, showGame]);

  const startJob = async (command: 'build' | 'run') => {
    try {
      // the web build runs here, in the Game tab; the kit's own run of the web serves a page of its own
      const started = await api.startJob(target === 'web' ? 'build' : command, target);
      setJob(started);
      setOutputOpen(true);
      if (command === 'run' && target === 'web') showWhenBuilt.current = started.id;
    } catch (e) {
      report(e);
    }
  };

  const stopJob = async () => {
    try {
      await api.stopJob();
    } catch (e) {
      report(e);
    }
  };

  // a warning before the page closes with unsaved changes
  const dirty = tabs.some((t) => t.text !== t.saved);
  useEffect(() => {
    if (!dirty) return;
    const warn = (e: BeforeUnloadEvent) => e.preventDefault();
    window.addEventListener('beforeunload', warn);
    return () => window.removeEventListener('beforeunload', warn);
  }, [dirty]);

  /**
   * Opens a file in a tab, or shows its tab; with a line, the editor goes there (as text). The project's
   * sfx.json opens in the BRR Lab.
   */
  const open = useCallback(async (path: string, line?: number, column?: number) => {
    setActive(path);
    const goto = line === undefined ? undefined : { line, column, seq: Date.now() };
    if (tabs.some((t) => t.path === path)) {
      if (goto) setTabs((old) => old.map((t) => (t.path === path ? { ...t, goto, lab: false } : t)));
      return;
    }
    try {
      const file = await readFile(path);
      const lab = !goto && path === project?.sfx && file.kind.view === 'text';
      setTabs((old) => (old.some((t) => t.path === path) ? old : [...old, { ...file, revision: 0, onDisk: 'same', goto, lab }]));
    } catch (e) {
      report(e);
    }
  }, [tabs, readFile, report, project]);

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
  const folder = selected.dir ? selected.path : parent(selected.path);

  const create = async (dir: boolean) => {
    const name = window.prompt(`New ${dir ? 'folder' : 'file'} in ${folder === '' ? project?.folder ?? 'the project' : folder}:`);
    if (name === null) return;
    const why = badName(name);
    if (why) return fail(why);
    const path = join(folder, name);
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

  const setLab = (path: string, lab: boolean) => setTabs((old) => old.map((t) => (t.path === path ? { ...t, lab } : t)));

  /** Opens the project's sound effects in the BRR Lab. */
  const openSound = () => {
    const path = project?.sfx;
    if (!path) return;
    if (tabs.some((t) => t.path === path)) {
      setLab(path, true);
      setActive(path);
    } else {
      void open(path);
    }
  };

  const setText = (path: string, text: string) => setTabs((old) => old.map((t) => (t.path === path ? { ...t, text } : t)));

  return (
    <div className="studio">
      <header className="topbar">
        <span className="brand">superdevkit studio</span>
        <span className="project">{project?.name ?? '…'}</span>
        {project && (
          <div className="run-controls">
            <select value={target} onChange={(e) => setTarget(e.target.value)} aria-label="Target" disabled={job?.running}>
              {targets(project.desktop).map((t) => <option key={t.id} value={t.id}>{t.label}</option>)}
            </select>
            <button
              onClick={() => void startJob('build')}
              disabled={!project.superdevkit || job?.running}
              title={project.superdevkit ? `superdevkit build ${target}` : 'The server found no superdevkit command'}
            >Build</button>
            <button
              className="primary"
              onClick={() => void startJob('run')}
              disabled={!project.superdevkit || job?.running}
              title={target === 'web' ? 'Build for the web and play it in the Game tab' : `superdevkit run ${target}`}
            >▶ Run</button>
            <button onClick={() => void stopJob()} disabled={!job?.running} title="Stop the build, or the game it started">■ Stop</button>
          </div>
        )}
        {project && (
          <button
            className="sound-button"
            onClick={openSound}
            disabled={!project.sfx}
            title={project.sfx ? `The BRR Lab: ${project.sfx}` : 'The project has no sound effects: [sound] sfx in superdevkit.toml'}
          >♪ Sound</button>
        )}
        <span className={`status ${connected ? 'up' : 'down'}`} title={connected ? 'Changes on disk arrive' : 'No connection to the server'}>
          {connected ? '● live' : '○ offline'}
        </span>
      </header>
      {error && (
        <div className="alert" role="alert">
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
                <span>{t.path === GAME ? '▶ Game' : `${t.lab ? '♪ ' : ''}${baseName(t.path)}`}{t.text !== t.saved ? ' •' : ''}</span>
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
              {current.kind.view === 'text' && current.path === project?.sfx && (
                <div className="view-switch">
                  <button className={current.lab ? 'on' : ''} onClick={() => setLab(current.path, true)}>BRR Lab</button>
                  <button className={current.lab ? '' : 'on'} onClick={() => setLab(current.path, false)}>Text</button>
                </div>
              )}
              {current.kind.view === 'text' && current.lab && (
                <SoundLab
                  api={api}
                  path={current.path}
                  text={current.text}
                  dirty={current.text !== current.saved}
                  onChange={(text) => setText(current.path, text)}
                  onSave={() => void save(current.path)}
                  refresh={refresh}
                  onPlace={(path, line) => void open(path, line)}
                  onError={fail}
                />
              )}
              {current.kind.view === 'text' && !current.lab && (
                <Editor
                  key={current.path}
                  text={current.text}
                  revision={current.revision}
                  language={current.kind.language}
                  goto={current.goto}
                  onChange={(text) => setText(current.path, text)}
                  onSave={() => void save(current.path)}
                />
              )}
              {current.kind.view === 'image' && (
                <div className="image"><img src={current.imageUrl} alt={current.path} /></div>
              )}
              {current.kind.view === 'game' && (
                <iframe
                  key={gameRun}
                  className="game"
                  src={`/game/?run=${gameRun}`}
                  title="The game's web build"
                  allow="gamepad; autoplay; fullscreen"
                  onLoad={(e) => e.currentTarget.focus()}
                />
              )}
              {current.kind.view === 'binary' && (
                <div className="empty">{current.path}: {current.size} bytes, not text. A lab for it comes later.</div>
              )}
            </div>
          ) : (
            <div className="empty">Choose a file on the left.</div>
          )}
          <Output job={job} open={outputOpen} onToggle={() => setOutputOpen((o) => !o)} onPlace={(path, line, column) => void open(path, line, column)} />
        </section>
      </div>
    </div>
  );
}
