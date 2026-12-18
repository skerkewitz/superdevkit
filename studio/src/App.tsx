/**
 * The studio: a bar of views on the far left, and the output of the last build or run at the bottom. The
 * Project view has the project's assets (AssetView.tsx, ADR-6HJ8MJZV) or its files on the left, and the open
 * files as tabs on the right; the game's web build is a tab too, and so is each single asset in its editor, kept
 * with its state while another tab or view is shown: a sprite file or a picture in the pixel art editor
 * (PixelView.tsx), a level file in the Map Lab (MapLab.tsx), a scene, a kind of actor or an animation file on its
 * page (GameView.tsx). The Sound view has the sound explorer and the BRR Lab (SoundLab.tsx) on the project's
 * sfx.json; the Game view the game file's page, with whether the build takes the asset files; the Explorer view
 * a function of the project beside the code the last SNES build made of it, built again on a change while it is
 * shown (ExplorerView.tsx). Everything goes through the server's API; what changes on disk (an agent writing,
 * the build) and what a job prints reach the page by its events, so the tree, the open files, the editors and
 * the output stay current.
 *
 * The studio keeps one copy of each file it has open, a document: a text tab shows it, and the Sound view, the
 * Map Lab and the pages work on the documents of sfx.json, the level files and the asset files, with a text tab
 * or without. So the text and the editor see each other's changes, and one Save writes them. The pixel art
 * editor reads and writes its files itself.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Api, ApiError, type AssetEntry, type Job, type ProjectInfo } from './api';
import { editorOf, opensIn } from './assetList';
import { AssetExplorer, type NewAsset } from './AssetView';
import { assetOf } from './assets';
import { Editor, type Goto } from './Editor';
import { ExplorerLab, ExplorerList, useExplorer, type Cursor } from './ExplorerView';
import { GameExplorer, GameLab, makeGameAsset, useGame, type GameText } from './GameView';
import { makeLevelFile, MapTab } from './MapLab';
import { Output } from './Output';
import { blankSprite, PixelTab, writeSprite } from './PixelView';
import { SoundExplorer, SoundLab, useSound } from './SoundLab';
import { badName, baseName, fileKind, imageType, isInside, join, parent, type FileKind } from './paths';
import { effectFor, writeBank } from './sfx';
import { closeTab, EDIT, fileOf, GAME, isEditing, tabLabel } from './tabs';
import { Tree } from './Tree';

/** A file the studio has open. */
interface OpenFile {
  path: string;
  /** shown as a tab; the document of sfx.json, a level file or an asset file may be open for an editor alone */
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

type View = 'project' | 'sound' | 'game' | 'explorer';

const decoder = new TextDecoder();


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
      // (an asset's tab works on the file's document, or reads it itself)
      if (tab.kind.view === 'game' || tab.kind.view === 'asset' || (!everything && !paths.includes(tab.path))) continue;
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

  /** Closes a tab (tabs.ts's closeTab), asking first when changes would go. */
  const close = (tab: string) => {
    const file = fileOf(tab);
    let rest: OpenFile[];
    if (isEditing(tab) && editorOf(file) === 'pixels') {
      // (the pixel art editor has its own document)
      if (drawn.has(file) && !window.confirm(`${baseName(file)} has changes that are not saved. Close it anyway?`)) return;
      rest = docs.filter((t) => t.path !== tab);
    } else {
      const after = closeTab(docs, tab, file === project?.sfx || assetOf(file)?.kind === 'game', game.files.includes(file));
      if (after.ask && !window.confirm(`${baseName(file)} has changes that are not saved. Close it anyway?`)) return;
      rest = after.docs;
      // a picture's document that goes takes its object URL with it
      const was = docs.find((t) => t.path === file);
      if (was?.imageUrl && !rest.some((t) => t.path === file)) URL.revokeObjectURL(was.imageUrl);
    }
    setDocs(rest);
    if (active === tab) setActive(rest.filter((t) => t.tab).at(-1)?.path ?? null);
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
      const moved = (tab: string) => (isInside(fileOf(tab), from) ? (isEditing(tab) ? EDIT : '') + to + fileOf(tab).slice(from.length) : tab);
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

  // the documents the editors work on: sfx.json while the Sound view is shown, the level file of each tab of the
  // Map Lab; each is read once
  const sfxPath = project?.sfx ?? null;
  const sfxDoc = docs.find((t) => t.path === sfxPath) ?? null;
  const [sfxMissing, setSfxMissing] = useState(false);
  const levelTabs = useMemo(() => docs.filter((t) => isEditing(t.path) && editorOf(fileOf(t.path)) === 'level').map((t) => fileOf(t.path)), [docs]);
  const wanted = useMemo(() => [...(view === 'sound' && sfxPath !== null ? [sfxPath] : []), ...levelTabs], [view, sfxPath, levelTabs]);
  const reading = useRef(new Set<string>());
  useEffect(() => {
    for (const path of wanted) {
      if (docs.some((t) => t.path === path) || reading.current.has(path)) continue;
      reading.current.add(path);
      readFile(path).then((file) => {
        if (path === sfxPath) setSfxMissing(false);
        setDocs((old) => (old.some((t) => t.path === path) ? old : [...old, { ...file, tab: false, revision: 0, onDisk: 'same' }]));
      }).catch((e) => {
        if (path === sfxPath) setSfxMissing(true);
        else report(e);
      }).finally(() => reading.current.delete(path));
    }
  }, [wanted, sfxPath, docs, readFile, refresh, report]);
  const sound = useSound({
    api,
    path: sfxPath,
    text: sfxDoc && sfxDoc.kind.view === 'text' ? sfxDoc.text : null,
    onChange: (text) => sfxPath !== null && setText(sfxPath, text),
    refresh,
    onError: fail,
  });

  // the pages and the Map Lab: the documents of every asset file, read when the Game view or a tab of them is shown
  const gameTexts = useMemo(() => {
    const out = new Map<string, GameText>();
    for (const d of docs) if (d.kind.view === 'text' && assetOf(d.path)) out.set(d.path, { text: d.text, saved: d.saved });
    return out;
  }, [docs]);
  // (the Map Lab needs the kinds of actor too: which ones the objects of a level file spawn)
  const shownEditor = view === 'project' && active !== null && isEditing(active) ? editorOf(fileOf(active)) : null;
  const game = useGame({
    api, active: view === 'game' || shownEditor === 'page' || shownEditor === 'level', texts: gameTexts, onChange: setText, refresh: refresh.count, onError: fail,
  });
  const dirtyGame = useMemo(() => new Set([...gameTexts].filter(([, t]) => t.text !== t.saved).map(([p]) => p)), [gameTexts]);
  const gameFile = game.files.find((f) => assetOf(f)?.kind === 'game') ?? null;
  const gameOn = view === 'game' || docs.some((t) => isEditing(t.path) && editorOf(fileOf(t.path)) !== 'pixels');
  useEffect(() => {
    if (!gameOn) return;
    let live = true;
    for (const path of game.files) {
      if (docs.some((t) => t.path === path)) continue;
      readFile(path).then((file) => {
        if (live) setDocs((old) => (old.some((t) => t.path === path) ? old : [...old, { ...file, tab: false, revision: 0, onDisk: 'same' }]));
      }).catch(report);
    }
    return () => { live = false; };
  }, [gameOn, game.files, docs, readFile, report]);

  // the Explorer view: a function of the last SNES build; its builds on a change are quiet
  const explorer = useExplorer({
    api, active: view === 'explorer', refresh, job: quietJob, busy, onStarted: setQuietJob, cursor: cursor.current, onError: fail,
  });
  /** Opens a single asset in a tab with its editor (assetList.ts's editorOf), or shows its tab. */
  const edit = useCallback((path: string) => {
    const tab = EDIT + path;
    setDocs((old) => (old.some((t) => t.path === tab) ? old
      : [...old, { path: tab, tab: true, kind: { view: 'asset' }, text: '', saved: '', revision: 0, onDisk: 'same', size: 0 }]));
    setActive(tab);
    setView('project');
  }, []);
  /** Opens an asset file a page names: the game file in the Game view, another in its tab. */
  const show = useCallback((path: string) => {
    if (assetOf(path)?.kind === 'game') setView('game');
    else edit(path);
  }, [edit]);
  const drawnChanged = useCallback((path: string, changed: boolean) => setDrawn((old) => {
    if (old.has(path) === changed) return old;
    const next = new Set(old);
    if (changed) next.add(path);
    else next.delete(path);
    return next;
  }), []);
  // an Aseprite file imported: its tab shows the sprite file it became
  const drawnMoved = useCallback((from: string, to: string) => {
    setDocs((old) => (old.some((t) => t.path === EDIT + to) ? old.filter((t) => t.path !== EDIT + from)
      : old.map((t) => (t.path === EDIT + from ? { ...t, path: EDIT + to } : t))));
    setActive((a) => (a === EDIT + from ? EDIT + to : a));
  }, []);

  // the assets with changes not saved: their documents', the pixel art editor's
  const assetsDirty = useMemo(() => new Set([...docs.filter((t) => t.text !== t.saved).map((t) => t.path), ...drawn]), [docs, drawn]);

  /** Opens an asset of the asset list: a single one in a tab, one a project has once in its view. */
  const openAsset = (a: AssetEntry) => {
    switch (opensIn(a.kind)) {
      case 'tab':
        edit(a.path);
        break;
      case 'game':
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

  /**
   * Makes a new asset in the first folder of [assets] (a scene or a kind beside the game file), and opens it: a
   * scene or a kind of actor, listed in the game file; a level file of one level, 16 x 14 cells of 16 pixels; a
   * sprite file of 16 x 16 pixel sprites.
   */
  const newAsset: NewAsset = async (kind, folders) => {
    const what = { scene: 'scene', actor: 'kind of actor', level: 'level file', sprite: 'sprite file' }[kind];
    const size = kind === 'level' ? '; its level is 16 x 14 cells of 16 pixels, which Level changes' : kind === 'sprite' ? '; its sprites are 16 x 16 pixels' : '';
    const name = window.prompt(`The new ${what}’s name (${kind === 'level' ? 'letters, digits, _ and -: cave, level-2' : `a C name: ${kind === 'actor' ? 'bat, coin' : kind === 'scene' ? 'menu, round_two' : 'hero, coins'}`})${size}:`)?.trim();
    if (!name) return;
    // (a level file's name is the name of a file; the others are C names)
    if (kind === 'level' ? !/^[A-Za-z0-9_-]+$/.test(name) : !/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) {
      return fail(kind === 'level' ? `${name} is no name for a level file: letters, digits, _ and -.` : `${name} is no C name: letters a to z, digits and _, not first a digit.`);
    }
    const folder = folders[0] ?? '';
    try {
      if (kind === 'scene' || kind === 'actor') {
        edit(await makeGameAsset(api, game, kind, name, gameFile ? parent(gameFile) : folder));
      } else if (kind === 'level') {
        const path = await makeLevelFile(api, folder, name, 16, 16, 14);
        if (path === null) return fail(`${name}.map.json is there already.`);
        edit(path);
      } else {
        const d = blankSprite(folder, name, 16);
        for (const p of [d.path, ...d.layers.map((l) => l.png)]) {
          if (await api.exists(p)) return fail(`${p} is there already`);
        }
        await writeSprite(api, d);
        edit(d.path);
      }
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

  /** Says when the file of an editor was changed or removed on disk while it has changes here. */
  const notice = (path: string) => {
    const d = docs.find((t) => t.path === path);
    return d && d.onDisk !== 'same' && (
      <div className="notice">
        {d.onDisk === 'changed'
          ? <>{d.path} was changed on disk. <button onClick={() => void reload(d.path)}>Take the disk’s</button> or save to keep yours.</>
          : <>{d.path} was removed on disk. Saving writes it again.</>}
      </div>
    );
  };
  /** Whether what a tab shows has changes not saved. */
  const tabDirty = (tab: string) => {
    if (isEditing(tab) && editorOf(fileOf(tab)) === 'pixels') return drawn.has(fileOf(tab));
    const d = docs.find((t) => t.path === fileOf(tab));
    return d !== undefined && d.text !== d.saved;
  };
  const projectDirty = tabs.some((t) => tabDirty(t.path));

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
            ▤{projectDirty && <span className="activity-dot" aria-label="not saved" />}
          </button>
          <button
            className={view === 'sound' ? 'on' : ''}
            onClick={() => setView('sound')}
            title={sfxPath ? `Sound: the BRR Lab on ${sfxPath}` : 'Sound: the project has no sound effects yet'}
          >♪{sfxDoc && sfxDoc.text !== sfxDoc.saved && <span className="activity-dot" aria-label="not saved" />}</button>
          <button
            className={view === 'game' ? 'on' : ''}
            onClick={() => setView('game')}
            title="Game: the game file, and whether the build takes the asset files"
          >◆{gameFile !== null && dirtyGame.has(gameFile) && <span className="activity-dot" aria-label="not saved" />}</button>
          <button
            className={view === 'explorer' ? 'on' : ''}
            onClick={() => setView('explorer')}
            title="Explorer: a function's C beside the code the compiler made of it"
          >⚙</button>
        </nav>
        <aside className="sidebar">
          {view === 'sound' && sound && <SoundExplorer sound={sound} />}
          {view === 'sound' && !sound && <p className="note sidebar-note">No sound effects in this project.</p>}
          {view === 'game' && <GameExplorer game={game} dirty={dirtyGame} open={gameFile} onOpen={show} />}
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
              onNew={(kind, folders) => void newAsset(kind, folders)}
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
          {view === 'game' && (
            gameFile ? (
              <div className="file">
                {notice(gameFile)}
                <GameLab
                  game={game}
                  path={gameFile}
                  dirty={dirtyGame.has(gameFile)}
                  onSave={() => void save(gameFile)}
                  onPlace={(path, line) => void open(path, line)}
                  onOpen={show}
                />
              </div>
            ) : (
              <div className="empty">{game.check ? 'The project has no game file (*.game.json) in the folders of [assets].' : 'reading…'}</div>
            )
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
                <span>{tabLabel(t.path)}{tabDirty(t.path) ? ' •' : ''}</span>
                <button onClick={(e) => { e.stopPropagation(); close(t.path); }} aria-label={`Close ${t.path}`}>×</button>
              </div>
            ))}
          </nav>
          {current?.kind.view === 'asset' ? null : current ? (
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
          {/* the assets' tabs stay, with their editors' state, while another tab or view is shown */}
          {tabs.filter((t) => isEditing(t.path)).map((t) => {
            const shown = view === 'project' && t.path === active;
            const file = fileOf(t.path), editor = editorOf(file);
            const doc = docs.find((d) => d.path === file);
            return (
              <div key={t.path} className="file" style={shown ? undefined : { display: 'none' }}>
                {editor !== 'pixels' && notice(file)}
                {editor === 'pixels' && (
                  <PixelTab api={api} path={file} active={shown} refresh={refresh} onError={fail} onDirty={drawnChanged} onPath={drawnMoved} />
                )}
                {editor === 'level' && (
                  <MapTab
                    api={api}
                    path={file}
                    text={doc && doc.kind.view === 'text' ? doc.text : null}
                    onChange={(text) => setText(file, text)}
                    refresh={refresh}
                    kinds={game.model.kinds}
                    dirty={doc !== undefined && doc.text !== doc.saved}
                    onSave={() => void save(file)}
                    onPlace={(path, line) => void open(path, line)}
                    onError={fail}
                  />
                )}
                {editor === 'page' && (
                  doc ? (
                    <GameLab
                      game={game}
                      path={file}
                      dirty={doc.text !== doc.saved}
                      onSave={() => void save(file)}
                      onPlace={(path, line) => void open(path, line)}
                      onOpen={show}
                    />
                  ) : <div className="empty">reading…</div>
                )}
              </div>
            );
          })}
          <Output job={job} open={outputOpen} onToggle={() => setOutputOpen((o) => !o)} onPlace={(path, line, column) => void open(path, line, column)} />
        </section>
      </div>
    </div>
  );
}
