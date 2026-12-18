/**
 * The studio: a bar of views on the far left, and the output of the last build or run at the bottom. The
 * Project view has the project's assets (AssetView.tsx, ADR-6HJ8MJZV) or its files on the left, and the open
 * files as tabs on the right; the game's web build is a tab too, and so is each sprite file or picture in the
 * pixel art editor (PixelView.tsx), which keeps its own document while another tab or view is shown. The Sound
 * view has the sound explorer and the BRR Lab (SoundLab.tsx) on the project's sfx.json; the Maps view the level
 * explorer and the Map Lab (MapLab.tsx) on a level file; the Game view the game's asset files, its scenes and
 * kinds of actor, as pages (GameView.tsx); the Explorer view a function of the project beside the code the last
 * SNES build made of it, built again on a change while it is shown (ExplorerView.tsx). Everything goes through
 * the server's API; what changes on disk (an agent writing, the build) and what a job prints reach the page by
 * its events, so the tree, the open files, the Lab and the output stay current.
 *
 * The studio keeps one copy of each file it has open, a document: the tabs show some of them, and the
 * Sound, Maps and Game views work on the documents of sfx.json, the open level file and the asset files, with a tab or without. So the text in a tab and the Lab
 * see each other's changes, and one Save writes them.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Api, ApiError, type AssetEntry, type Job, type ProjectInfo } from './api';
import { opensIn } from './assetList';
import { AssetExplorer } from './AssetView';
import { assetOf } from './assets';
import { Editor, type Goto } from './Editor';
import { ExplorerLab, ExplorerList, useExplorer, type Cursor } from './ExplorerView';
import { GameExplorer, GameLab, useGame, type GameText } from './GameView';
import { MapExplorer, MapLab, useMaps } from './MapLab';
import { spawnsOf } from './maps';
import { Output } from './Output';
import { blankSprite, PixelTab, writeSprite } from './PixelView';
import { SoundExplorer, SoundLab, useSound } from './SoundLab';
import { badName, baseName, fileKind, imageType, isInside, join, parent, type FileKind } from './paths';
import { effectFor, writeBank } from './sfx';
import { Tree } from './Tree';

/** A file the studio has open. */
interface OpenFile {
  path: string;
  /** shown as a tab; the documents of sfx.json and a level file may be open for the Sound and Maps views alone */
  tab: boolean;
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
}

type View = 'project' | 'sound' | 'maps' | 'game' | 'explorer';

const decoder = new TextDecoder();

/** The tab of the game's web build. */
const GAME = ':game';

/** A tab of the pixel art editor is this before its file's path (a name has no ':'), apart from the file's tab. */
const DRAW = ':draw:';
const isDrawing = (tab: string) => tab.startsWith(DRAW);
/** The file a tab shows. */
const fileOf = (tab: string) => (isDrawing(tab) ? tab.slice(DRAW.length) : tab);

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
  const [docs, setDocs] = useState<OpenFile[]>([]);
  const [view, setView] = useState<View>('project');
  // the Project view's sidebar: the files, or the assets; kept for the next visit
  const [side, setSide] = useState<'files' | 'assets'>(() => (localStorage.getItem('studio.side') === 'files' ? 'files' : 'assets'));
  useEffect(() => localStorage.setItem('studio.side', side), [side]);
  // the files of the pixel art editor's tabs that have changes not saved
  const [drawn, setDrawn] = useState<ReadonlySet<string>>(new Set());
  const [active, setActive] = useState<string | null>(null);
  const [selected, setSelected] = useState<{ path: string; dir: boolean }>({ path: '', dir: true });
  const [refresh, setRefresh] = useState({ count: 0, dirs: new Set<string>() as ReadonlySet<string> });
  const [job, setJob] = useState<Job | null>(null);
  // the Explorer view's builds, which the Output panel does not show
  const [quietJob, setQuietJob] = useState<Job | null>(null);
  const takeJob = useCallback((j: Job | null) => (j?.quiet ? setQuietJob(j) : setJob(j)), []);
  const busy = Boolean(job?.running || quietJob?.running);
  // where the editor's cursor was last: the Explorer view opens at its function
  const cursor = useRef<Cursor | null>(null);
  const [outputOpen, setOutputOpen] = useState(false);
  const [target, setTarget] = useState('web');
  // rises with every web build that is shown, so the game's frame loads it anew
  const [gameRun, setGameRun] = useState(0);
  // the id of a web build that is to be shown when it ends well ("Run" on the web)
  const showWhenBuilt = useRef<number | null>(null);
  // the documents as they are now, for the listener of changes, which is made once
  const docsNow = useRef(docs);
  docsNow.current = docs;

  const fail = useCallback((message: string) => setError(message), []);
  const report = useCallback((e: unknown) => setError(e instanceof Error ? e.message : String(e)), []);

  useEffect(() => {
    api.job().then(takeJob).catch(() => {});
    api.project().then(setProject).catch((e) => {
      setError(e instanceof ApiError && e.status === 401
        ? 'The studio does not know this page: open the address superdevkit-studio printed.'
        : `The studio's server does not answer: ${(e as Error).message}`);
    });
  }, [api, takeJob]);

  const readFile = useCallback(async (path: string): Promise<Omit<OpenFile, 'revision' | 'onDisk' | 'tab'>> => {
    const bytes = await api.read(path);
    const kind = fileKind(path, bytes);
    if (kind.view === 'image') {
      const imageUrl = URL.createObjectURL(new Blob([bytes.slice()], { type: imageType(path) }));
      return { path, kind, text: '', saved: '', imageUrl, size: bytes.length };
    }
    const text = kind.view === 'text' ? decoder.decode(bytes) : '';
    return { path, kind, text, saved: text, size: bytes.length };
  }, [api]);

  // what changed on disk (the folders in the tree, the open files), and what the job prints
  const showGame = useCallback(() => {
    setGameRun((n) => n + 1);
    setDocs((old) => (old.some((t) => t.path === GAME) ? old
      : [...old, { path: GAME, tab: true, kind: { view: 'game' }, text: '', saved: '', revision: 0, onDisk: 'same', size: 0 }]));
    setActive(GAME);
    setView('project');
  }, []);

  const changed = useCallback((paths: string[]) => {
    const dirs = new Set<string>();
    for (const p of paths) {
      dirs.add(parent(p));
      dirs.add(p);
    }
    setRefresh((old) => ({ count: old.count + 1, dirs }));
    const everything = paths.includes('');
    for (const tab of docsNow.current) {
      // (a tab of the pixel art editor reads its file itself)
      if (tab.kind.view === 'game' || tab.kind.view === 'pixels' || (!everything && !paths.includes(tab.path))) continue;
      readFile(tab.path).then((fresh) => setDocs((now) => now.map((t) => {
        if (t.path !== tab.path) return t;
        if (fresh.kind.view === 'image') {
          if (t.imageUrl) URL.revokeObjectURL(t.imageUrl);
          return { ...t, ...fresh, revision: t.revision + 1, onDisk: 'same' };
        }
        if (fresh.saved === t.saved) return t.onDisk === 'removed' ? { ...t, onDisk: 'same' } : t;   // (our own save)
        if (t.text !== t.saved) return { ...t, onDisk: 'changed' };   // keep the person's changes
        return { ...t, text: fresh.text, saved: fresh.saved, size: fresh.size, revision: t.revision + 1, onDisk: 'same' };
      }))).catch(() => setDocs((now) => now.map((t) => (t.path === tab.path ? { ...t, onDisk: 'removed' } : t))));
    }
  }, [readFile]);

  useEffect(() => api.watch({
    change: changed,
    jobStart: (started) => {
      takeJob(started);
      if (!started.quiet) setOutputOpen(true);
    },
    jobLine: (id, line) => {
      const add = (j: Job | null) => (j && j.id === id ? { ...j, lines: [...j.lines, line] } : j);
      setJob(add);
      setQuietJob(add);
    },
    jobEnd: (id, exit, stopped) => {
      const end = (j: Job | null) => (j && j.id === id ? { ...j, running: false, exit, stopped } : j);
      setJob(end);
      setQuietJob(end);
      if (showWhenBuilt.current === id) {
        showWhenBuilt.current = null;
        if (exit === 0 && !stopped) showGame();
      }
    },
    lost: () => { changed(['']); api.job().then(takeJob).catch(() => {}); },
    connected: setConnected,
  }), [api, changed, showGame, takeJob]);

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
  const dirty = docs.some((t) => t.text !== t.saved) || drawn.size > 0;
  useEffect(() => {
    if (!dirty) return;
    const warn = (e: BeforeUnloadEvent) => e.preventDefault();
    window.addEventListener('beforeunload', warn);
    return () => window.removeEventListener('beforeunload', warn);
  }, [dirty]);

  /** Opens a file in a tab of the Project view, or shows its tab; with a line, the editor goes there. */
  const open = useCallback(async (path: string, line?: number, column?: number) => {
    setActive(path);
    setView('project');
    const goto = line === undefined ? undefined : { line, column, seq: Date.now() };
    if (docs.some((t) => t.path === path)) {
      setDocs((old) => old.map((t) => (t.path === path ? { ...t, tab: true, goto: goto ?? t.goto } : t)));
      return;
    }
    try {
      const file = await readFile(path);
      setDocs((old) => (old.some((t) => t.path === path) ? old : [...old, { ...file, tab: true, revision: 0, onDisk: 'same', goto }]));
    } catch (e) {
      report(e);
    }
  }, [docs, readFile, report]);

  const close = (path: string) => {
    if (isDrawing(path)) {
      if (drawn.has(fileOf(path)) && !window.confirm(`${baseName(fileOf(path))} has changes that are not saved. Close it anyway?`)) return;
      const rest = docs.filter((t) => t.path !== path);
      setDocs(rest);
      if (active === path) setActive(rest.filter((t) => t.tab).at(-1)?.path ?? null);
      return;
    }
    const tab = docs.find((t) => t.path === path);
    // (the Sound and Maps views keep the documents of sfx.json and the open level file, with their changes)
    const kept = path === project?.sfx || path === mapPath || game.files.includes(path);
    if (!kept && tab && tab.text !== tab.saved && !window.confirm(`${baseName(path)} has changes that are not saved. Close it anyway?`)) return;
    if (tab?.imageUrl) URL.revokeObjectURL(tab.imageUrl);
    const rest = kept ? docs.map((t) => (t.path === path ? { ...t, tab: false } : t)) : docs.filter((t) => t.path !== path);
    setDocs(rest);
    if (active === path) setActive(rest.filter((t) => t.tab).at(-1)?.path ?? null);
  };

  const save = useCallback(async (path: string) => {
    const tab = docs.find((t) => t.path === path);
    if (!tab || tab.kind.view !== 'text') return;
    if (tab.onDisk === 'changed' && !window.confirm(`${baseName(path)} was changed on disk too. Write yours over it?`)) return;
    try {
      await api.write(path, tab.text);
      setDocs((old) => old.map((t) => (t.path === path ? { ...t, saved: tab.text, onDisk: 'same' } : t)));
    } catch (e) {
      report(e);
    }
  }, [api, docs, report]);

  const reload = async (path: string) => {
    try {
      const fresh = await readFile(path);
      setDocs((old) => old.map((t) => (t.path === path ? { ...t, ...fresh, revision: t.revision + 1, onDisk: 'same' } : t)));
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
      const moved = (tab: string) => (isInside(fileOf(tab), from) ? (isDrawing(tab) ? DRAW : '') + to + fileOf(tab).slice(from.length) : tab);
      setDocs((old) => old.map((t) => ({ ...t, path: moved(t.path) })));
      if (active) setActive(moved(active));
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
      for (const t of docs) if (isInside(t.path, path) && t.imageUrl) URL.revokeObjectURL(t.imageUrl);
      const rest = docs.filter((t) => !isInside(fileOf(t.path), path));
      setDocs(rest);
      if (active && isInside(fileOf(active), path)) setActive(rest.filter((t) => t.tab).at(-1)?.path ?? null);
      setSelected({ path: parent(path), dir: true });
    } catch (e) {
      report(e);
    }
  };

  const tabs = useMemo(() => docs.filter((t) => t.tab), [docs]);
  const current = useMemo(() => tabs.find((t) => t.path === active) ?? null, [tabs, active]);
  const setText = (path: string, text: string) => setDocs((old) => old.map((t) => (t.path === path ? { ...t, text } : t)));

  // the Sound view: the document of sfx.json, read when the view is first shown
  const sfxPath = project?.sfx ?? null;
  const sfxDoc = docs.find((t) => t.path === sfxPath) ?? null;
  const [sfxMissing, setSfxMissing] = useState(false);
  // the Maps view: the document of the level file chosen in its explorer
  const [mapPath, setMapPath] = useState<string | null>(null);
  const mapDoc = docs.find((t) => t.path === mapPath) ?? null;
  const labPath = view === 'sound' ? sfxPath : view === 'maps' ? mapPath : null;
  useEffect(() => {
    if (labPath === null || docs.some((t) => t.path === labPath)) return;
    let live = true;
    readFile(labPath).then((file) => {
      if (!live) return;
      if (labPath === sfxPath) setSfxMissing(false);
      setDocs((old) => (old.some((t) => t.path === labPath) ? old : [...old, { ...file, tab: false, revision: 0, onDisk: 'same' }]));
    }).catch((e) => {
      if (!live) return;
      if (labPath === sfxPath) setSfxMissing(true);
      else report(e);
    });
    return () => { live = false; };
  }, [labPath, sfxPath, docs, readFile, refresh, report]);
  const sound = useSound({
    api,
    path: sfxPath,
    text: sfxDoc && sfxDoc.kind.view === 'text' ? sfxDoc.text : null,
    onChange: (text) => sfxPath !== null && setText(sfxPath, text),
    refresh,
    onError: fail,
  });

  const maps = useMaps({
    api,
    path: mapPath,
    text: mapDoc && mapDoc.kind.view === 'text' ? mapDoc.text : null,
    onChange: (text) => mapPath !== null && setText(mapPath, text),
    refresh,
    onError: fail,
  });
  const dirtyMaps = useMemo(() => new Set(docs.filter((t) => t.path.endsWith('.map.json') && t.text !== t.saved).map((t) => t.path)), [docs]);

  // the Game view: the documents of every asset file, read when the view is first shown
  const gameTexts = useMemo(() => {
    const out = new Map<string, GameText>();
    for (const d of docs) if (d.kind.view === 'text' && assetOf(d.path)) out.set(d.path, { text: d.text, saved: d.saved });
    return out;
  }, [docs]);
  // (the Maps view needs the kinds of actor too: which ones the objects of a level file spawn)
  const game = useGame({ api, active: view === 'game' || view === 'maps', texts: gameTexts, onChange: setText, refresh: refresh.count, onError: fail });
  const spawns = useMemo(() => (maps.looks ? spawnsOf(game.model.kinds, maps.looks.name) : new Map<string, string[]>()), [game.model, maps.looks]);
  const dirtyGame = useMemo(() => new Set([...gameTexts].filter(([, t]) => t.text !== t.saved).map(([p]) => p)), [gameTexts]);
  useEffect(() => {
    if (view !== 'game' && view !== 'maps') return;
    let live = true;
    for (const path of game.files) {
      if (docs.some((t) => t.path === path)) continue;
      readFile(path).then((file) => {
        if (live) setDocs((old) => (old.some((t) => t.path === path) ? old : [...old, { ...file, tab: false, revision: 0, onDisk: 'same' }]));
      }).catch(report);
    }
    return () => { live = false; };
  }, [view, game.files, docs, readFile, report]);

  // the Explorer view: a function of the last SNES build; its builds on a change are quiet
  const explorer = useExplorer({
    api, active: view === 'explorer', refresh, job: quietJob, busy, onStarted: setQuietJob, cursor: cursor.current, onError: fail,
  });
  /** Opens a sprite file or a picture in a tab of the pixel art editor, or shows its tab. */
  const draw = useCallback((path: string) => {
    const tab = DRAW + path;
    setDocs((old) => (old.some((t) => t.path === tab) ? old
      : [...old, { path: tab, tab: true, kind: { view: 'pixels' }, text: '', saved: '', revision: 0, onDisk: 'same', size: 0 }]));
    setActive(tab);
    setView('project');
  }, []);
  const drawnChanged = useCallback((path: string, changed: boolean) => setDrawn((old) => {
    if (old.has(path) === changed) return old;
    const next = new Set(old);
    if (changed) next.add(path);
    else next.delete(path);
    return next;
  }), []);
  // an Aseprite file imported: its tab shows the sprite file it became
  const drawnMoved = useCallback((from: string, to: string) => {
    setDocs((old) => (old.some((t) => t.path === DRAW + to) ? old.filter((t) => t.path !== DRAW + from)
      : old.map((t) => (t.path === DRAW + from ? { ...t, path: DRAW + to } : t))));
    setActive((a) => (a === DRAW + from ? DRAW + to : a));
  }, []);

  // the assets with changes not saved: the text tabs', the Maps and Game views', the pixel art editor's
  const assetsDirty = useMemo(() => new Set([...docs.filter((t) => t.text !== t.saved).map((t) => t.path), ...drawn]), [docs, drawn]);

  /** Opens an asset of the asset list: a single one in a tab, one a project has once in its view. */
  const openAsset = (a: AssetEntry) => {
    switch (opensIn(a.kind)) {
      case 'pixels':
        draw(a.path);
        break;
      case 'maps':
        setMapPath(a.path);
        setView('maps');
        break;
      case 'game':
        game.open(a.path);
        setView('game');
        break;
      case 'sound':
        setView('sound');
        break;
      case 'file':
        void open(a.path);
        break;
    }
  };

  /** Makes a new sprite file, its sprites 16 x 16 pixels, in the first folder of [assets], and opens it. */
  const newSprite = async (folders: string[]) => {
    const name = window.prompt('The new sprite file’s name (a C name: hero, coins); its sprites are 16 x 16 pixels:')?.trim();
    if (!name) return;
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) return fail(`${name} is no C name: letters a to z, digits and _, not first a digit.`);
    const d = blankSprite(folders[0] ?? '', name, 16);
    try {
      for (const p of [d.path, ...d.layers.map((l) => l.png)]) {
        if (await api.read(p).then(() => true, () => false)) return fail(`${p} is there already`);
      }
      await writeSprite(api, d);
      draw(d.path);
    } catch (e) {
      report(e);
    }
  };

  /** Makes the project's sfx.json, one effect for each WAV file in its folder. */
  const createSfx = async () => {
    if (sfxPath === null) return;
    try {
      const names = (await api.list(parent(sfxPath))).filter((e) => !e.dir && /\.wav$/i.test(e.name)).map((e) => e.name).sort();
      const taken = new Set<string>();
      const sounds = names.map((n) => {
        const e = effectFor(n, taken);
        taken.add(e.id);
        return e;
      });
      await api.write(sfxPath, writeBank({ voices: 2, sounds }));
      setSfxMissing(false);
    } catch (e) {
      report(e);
    }
  };

  return (
    <div className="studio">
      <header className="topbar">
        <span className="brand">superdevkit studio</span>
        <span className="project">{project?.name ?? '…'}</span>
        {project && (
          <div className="run-controls">
            <select value={target} onChange={(e) => setTarget(e.target.value)} aria-label="Target" disabled={busy}>
              {targets(project.desktop).map((t) => <option key={t.id} value={t.id}>{t.label}</option>)}
            </select>
            <button
              onClick={() => void startJob('build')}
              disabled={!project.superdevkit || busy}
              title={project.superdevkit ? `superdevkit build ${target}` : 'The server found no superdevkit command'}
            >Build</button>
            <button
              className="primary"
              onClick={() => void startJob('run')}
              disabled={!project.superdevkit || busy}
              title={target === 'web' ? 'Build for the web and play it in the Game tab' : `superdevkit run ${target}`}
            >▶ Run</button>
            <button onClick={() => void stopJob()} disabled={!busy} title="Stop the build, or the game it started">■ Stop</button>
          </div>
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
        <nav className="activity" aria-label="Views">
          <button className={view === 'project' ? 'on' : ''} onClick={() => setView('project')} title="Project: the assets or the files, open in tabs">
            ▤{drawn.size > 0 && <span className="activity-dot" aria-label="not saved" />}
          </button>
          <button
            className={view === 'sound' ? 'on' : ''}
            onClick={() => setView('sound')}
            title={sfxPath ? `Sound: the BRR Lab on ${sfxPath}` : 'Sound: the project has no sound effects yet'}
          >♪{sfxDoc && sfxDoc.text !== sfxDoc.saved && <span className="activity-dot" aria-label="not saved" />}</button>
          <button
            className={view === 'maps' ? 'on' : ''}
            onClick={() => setView('maps')}
            title="Maps: the Map Lab on the level files"
          >▦{dirtyMaps.size > 0 && <span className="activity-dot" aria-label="not saved" />}</button>
          <button
            className={view === 'game' ? 'on' : ''}
            onClick={() => setView('game')}
            title="Game: the scenes and the kinds of actor, their states and events"
          >◆{dirtyGame.size > 0 && <span className="activity-dot" aria-label="not saved" />}</button>
          <button
            className={view === 'explorer' ? 'on' : ''}
            onClick={() => setView('explorer')}
            title="Explorer: a function's C beside the code the compiler made of it"
          >⚙</button>
        </nav>
        <aside className="sidebar">
          {view === 'sound' && sound && <SoundExplorer sound={sound} />}
          {view === 'sound' && !sound && <p className="note sidebar-note">No sound effects in this project.</p>}
          {view === 'maps' && <MapExplorer maps={maps} dirty={dirtyMaps} onOpen={setMapPath} />}
          {view === 'game' && <GameExplorer game={game} dirty={dirtyGame} api={api} onError={fail} />}
          {view === 'explorer' && <ExplorerList explorer={explorer} />}
          {view === 'project' && <div className="side-switch" role="tablist" aria-label="Show">
            <button role="tab" aria-selected={side === 'assets'} className={side === 'assets' ? 'on' : ''} onClick={() => setSide('assets')}>Assets</button>
            <button role="tab" aria-selected={side === 'files'} className={side === 'files' ? 'on' : ''} onClick={() => setSide('files')}>Files</button>
          </div>}
          {view === 'project' && side === 'assets' && (
            <AssetExplorer
              api={api}
              refresh={refresh}
              open={active ? fileOf(active) : null}
              dirty={assetsDirty}
              onOpen={openAsset}
              onNewSprite={(folders) => void newSprite(folders)}
              onError={fail}
            />
          )}
          {view === 'project' && side === 'files' && <>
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
          </>}
        </aside>
        <section className="content">
          {view === 'sound' && (
            sound && sfxDoc ? (
              <div className="file">
                {sfxDoc.onDisk !== 'same' && (
                  <div className="notice">
                    {sfxDoc.onDisk === 'changed'
                      ? <>{sfxDoc.path} was changed on disk. <button onClick={() => void reload(sfxDoc.path)}>Take the disk’s</button> or save to keep yours.</>
                      : <>{sfxDoc.path} was removed on disk. Saving writes it again.</>}
                  </div>
                )}
                <SoundLab
                  sound={sound}
                  dirty={sfxDoc.text !== sfxDoc.saved}
                  onSave={() => void save(sfxDoc.path)}
                  onPlace={(path, line) => void open(path, line)}
                />
              </div>
            ) : (
              <div className="empty">
                {sfxPath === null
                  ? <>The project has no sound effects. Name their file in superdevkit.toml: <code>[sound] sfx = "assets/sfx/sfx.json"</code> (docs/sound.md).</>
                  : sfxMissing
                    ? <>{sfxPath} does not exist yet. <button onClick={() => void createSfx()}>Make it</button>, with one effect for each WAV file in its folder.</>
                    : 'reading…'}
              </div>
            )
          )}
          {view === 'maps' && (
            mapDoc ? (
              <div className="file">
                {mapDoc.onDisk !== 'same' && (
                  <div className="notice">
                    {mapDoc.onDisk === 'changed'
                      ? <>{mapDoc.path} was changed on disk. <button onClick={() => void reload(mapDoc.path)}>Take the disk’s</button> or save to keep yours.</>
                      : <>{mapDoc.path} was removed on disk. Saving writes it again.</>}
                  </div>
                )}
                <MapLab
                  maps={maps}
                  api={api}
                  dirty={mapDoc.text !== mapDoc.saved}
                  onSave={() => void save(mapDoc.path)}
                  onPlace={(path, line) => void open(path, line)}
                  spawns={spawns}
                />
              </div>
            ) : (
              <div className="empty">{mapPath === null ? 'Choose a level file on the left.' : 'reading…'}</div>
            )
          )}
          {view === 'game' && (
            <div className="file">
              {(() => {
                const d = docs.find((t) => t.path === game.path);
                return d && d.onDisk !== 'same' && (
                  <div className="notice">
                    {d.onDisk === 'changed'
                      ? <>{d.path} was changed on disk. <button onClick={() => void reload(d.path)}>Take the disk’s</button> or save to keep yours.</>
                      : <>{d.path} was removed on disk. Saving writes it again.</>}
                  </div>
                );
              })()}
              <GameLab
                game={game}
                dirty={game.path !== null && dirtyGame.has(game.path)}
                onSave={() => game.path && void save(game.path)}
                onPlace={(path, line) => void open(path, line)}
                onDraw={draw}
              />
            </div>
          )}
          {view === 'explorer' && <ExplorerLab explorer={explorer} onPlace={(path, line) => void open(path, line)} />}
          {view === 'project' && <>
          <nav className="tabs">
            {tabs.map((t) => (
              <div
                key={t.path}
                className={`tab${t.path === active ? ' active' : ''}`}
                onClick={() => setActive(t.path)}
                title={fileOf(t.path)}
              >
                <span>
                  {t.path === GAME ? '▶ Game' : isDrawing(t.path) ? `✎ ${baseName(fileOf(t.path))}` : baseName(t.path)}
                  {t.text !== t.saved || (isDrawing(t.path) && drawn.has(fileOf(t.path))) ? ' •' : ''}
                </span>
                <button onClick={(e) => { e.stopPropagation(); close(t.path); }} aria-label={`Close ${t.path}`}>×</button>
              </div>
            ))}
          </nav>
          {current?.kind.view === 'pixels' ? null : current ? (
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
                  goto={current.goto}
                  onChange={(text) => setText(current.path, text)}
                  onSave={() => void save(current.path)}
                  onCursor={(line) => { cursor.current = { path: current.path, line }; }}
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
            <div className="empty">Open an asset on the left (a double click), or a file.</div>
          )}
          </>}
          {/* the pixel art editor's tabs stay, with their documents and undo, while another tab or view is shown */}
          {tabs.filter((t) => isDrawing(t.path)).map((t) => {
            const shown = view === 'project' && t.path === active;
            return (
              <div key={t.path} className="file" style={shown ? undefined : { display: 'none' }}>
                <PixelTab
                  api={api}
                  path={fileOf(t.path)}
                  active={shown}
                  refresh={refresh}
                  onError={fail}
                  onDirty={drawnChanged}
                  onPath={drawnMoved}
                />
              </div>
            );
          })}
          <Output job={job} open={outputOpen} onToggle={() => setOutputOpen((o) => !o)} onPlace={(path, line, column) => void open(path, line, column)} />
        </section>
      </div>
    </div>
  );
}
