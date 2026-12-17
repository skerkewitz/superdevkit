/**
 * The Explorer view (ADR-6HGBK23G): one function of the project as the last SNES build compiled it, with the whole
 * program. The list on the left has the functions by their worst case; the view opens at the function the editor's
 * cursor was last in. The function's C lines stand beside its code, a line and its code lit together; a function
 * inlined at every call shows its copies in its callers. While the view is shown, a change of a source starts the
 * ordinary build quietly (its output is not in the Output panel), and the view marks what the build changed.
 * The listing and the timing report are read by the server (server/src/explorer.rs); the logic is explorer.ts.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { Api, ExplorerDetail, ExplorerOverview, Job } from './api';
import { byWorst, compare, copyCost, cycles, delta, functionAt, isSource, lineCosts, place, type Change } from './explorer';

export interface Cursor {
  path: string;
  line: number;
}

export interface Explorer {
  overview: ExplorerOverview | null;
  label: string | null;
  choose: (label: string) => void;
  detail: ExplorerDetail | null;
  /** what the last build changed in the function, compared with the build before it */
  change: Change | null;
  /** a source changed since the build the view shows */
  stale: boolean;
  building: boolean;
  /** the end of the output of a build that failed */
  failed: string[] | null;
  build: () => void;
}

interface Options {
  api: Api;
  active: boolean;
  /** the paths that changed on disk, as the page's events bring them */
  refresh: { count: number; dirs: ReadonlySet<string> };
  /** the explorer's own build, the last one */
  job: Job | null;
  /** a job runs, the explorer's or the person's */
  busy: boolean;
  onStarted: (job: Job) => void;
  /** where the editor's cursor was last */
  cursor: Cursor | null;
  onError: (message: string) => void;
}

export function useExplorer({ api, active, refresh, job, busy, onStarted, cursor, onError }: Options): Explorer {
  const [overview, setOverview] = useState<ExplorerOverview | null>(null);
  const [label, setLabel] = useState<string | null>(null);
  const [detail, setDetail] = useState<ExplorerDetail | null>(null);
  const [change, setChange] = useState<Change | null>(null);
  // the changes of a source seen, and how many of them the build that is shown or runs had
  const [edits, setEdits] = useState(0);
  const [tried, setTried] = useState(0);
  const [built, setBuilt] = useState(0);
  const [failed, setFailed] = useState<string[] | null>(null);
  // the explorer's build that runs: its job, once the server answered, and the changes it has
  const [run, setRun] = useState<{ id: number | null; edits: number } | null>(null);
  const detailNow = useRef(detail);
  detailNow.current = detail;
  // the build the detail shown comes from
  const shownBuilt = useRef<number | null>(null);
  const followed = useRef<Cursor | null>(null);

  const load = useCallback(async () => {
    try {
      setOverview(await api.explorer());
    } catch (e) {
      onError((e as Error).message);
    }
  }, [api, onError]);

  // the last build, when the view is first shown
  useEffect(() => {
    if (active && overview === null) void load();
  }, [active, overview, load]);

  // the function at the cursor, each time the view is shown after the cursor moved
  useEffect(() => {
    if (!active || !overview || !cursor || cursor === followed.current) return;
    followed.current = cursor;
    const f = functionAt(overview.functions, cursor.path, cursor.line);
    if (f) setLabel(f.label);
  }, [active, overview, cursor]);

  // (for the listener of changes, which runs only with a new list of them)
  const now = useRef({ active, run, load });
  now.current = { active, run, load };

  // the changes on disk: a source asks for a build, a new listing is read
  useEffect(() => {
    const paths = [...refresh.dirs];
    if (paths.some(isSource)) setEdits((n) => n + 1);
    // (a build of the person's; the explorer's own is read when it ends)
    const { active: shown, run: running, load: read } = now.current;
    if (shown && !running && paths.some((p) => p.startsWith('build/snes/') && /\.(s|timing\.txt)$/.test(p))) void read();
    // (only a new list of changes; refresh.count tells one of the same paths)
  }, [refresh]);

  const build = useCallback(() => {
    if (busy || run) return;
    setRun({ id: null, edits });
    setTried(edits);
    setFailed(null);
    api.startJob('build', 'snes', false, true).then((j) => {
      setRun((r) => (r ? { ...r, id: j.id } : r));
      onStarted(j);
    }).catch((e) => {
      setRun(null);
      onError((e as Error).message);
    });
  }, [api, busy, run, edits, onStarted, onError]);

  // on a change of a source while the view is shown; when a job runs, after it
  useEffect(() => {
    if (active && edits > tried && !busy && !run) build();
  }, [active, edits, tried, busy, run, build]);

  // the end of the explorer's build
  useEffect(() => {
    const b = run;
    if (!b || !job || job.id !== b.id || job.running) return;
    setRun(null);
    if (job.exit === 0 && !job.stopped) {
      setBuilt(b.edits);
      void load();
    } else if (!job.stopped) {
      setFailed(job.lines.slice(-12));
    }
  }, [job, run, load]);

  // the chosen function, read again with every build; what changed against the build before
  useEffect(() => {
    if (!label || !overview) return;
    let live = true;
    api.explorerFunction(label).then((d) => {
      if (!live) return;
      const before = detailNow.current;
      // (the same build read again keeps what it changed)
      if (!before || before.function.label !== d.function.label) setChange(null);
      else if (shownBuilt.current !== overview.built) setChange(compare(before, d));
      shownBuilt.current = overview.built;
      setDetail(d);
    }).catch((e) => {
      if (!live) return;
      setDetail(null);
      onError((e as Error).message);
    });
    return () => { live = false; };
  }, [api, label, overview, onError]);

  const choose = useCallback((l: string) => {
    setChange(null);
    setLabel(l);
  }, []);

  return {
    overview, label, choose, detail, change,
    stale: edits > built,
    building: run !== null,
    failed,
    build,
  };
}

// --- the list --------------------------------------------------------------------------------------------------

export function ExplorerList({ explorer }: { explorer: Explorer }) {
  const [filter, setFilter] = useState('');
  const [kit, setKit] = useState(true);
  const list = useMemo(() => byWorst(explorer.overview?.functions ?? [])
    .filter((f) => (kit || !f.file?.startsWith('(kit) ')) && f.name.toLowerCase().includes(filter.toLowerCase())), [explorer.overview, filter, kit]);
  return (
    <div className="explorer-list">
      <div className="toolbar"><span className="sidebar-title">Functions</span><span className="note">by worst case</span></div>
      <div className="explorer-filter">
        <input value={filter} onChange={(e) => setFilter(e.target.value)} placeholder="Find a function" aria-label="Find a function" />
        <label title="The functions of the kit's library"><input type="checkbox" checked={kit} onChange={(e) => setKit(e.target.checked)} /> kit</label>
      </div>
      {explorer.overview?.listing === null && <p className="note sidebar-note">No SNES build yet.</p>}
      <ul>
        {list.map((f) => (
          <li
            key={f.label}
            className={f.label === explorer.label ? 'selected' : ''}
            onClick={() => explorer.choose(f.label)}
            title={`${f.file ?? ''}${f.first ? `:${f.first}` : ''}${f.note ? `\n${f.note}` : ''}`}
          >
            <span className={`explorer-name${f.file?.startsWith('(kit) ') ? ' kit' : ''}`}>{f.name}</span>
            {f.inlined && <span className="explorer-tag" title="Inlined at every call: no code of its own">inl</span>}
            <span className="note">{cycles(f.worst)}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}

// --- the function --------------------------------------------------------------------------------------------

const time = (ms: number | null) => (ms === null ? '' : new Date(ms).toLocaleTimeString());

export function ExplorerLab({ explorer, onPlace }: { explorer: Explorer; onPlace: (path: string, line: number) => void }) {
  const { overview, detail, change, stale, building, failed } = explorer;
  // the C line under the pointer, on either side
  const [lit, setLit] = useState<number | null>(null);
  const code = useRef<HTMLDivElement>(null);

  // to the first block of a C line, when one on the left is clicked
  const show = (line: number) => code.current?.querySelector(`[data-line="${line}"]`)?.scrollIntoView({ block: 'center', behavior: 'smooth' });

  const status = building ? 'building…' : failed ? 'the last build failed' : stale ? 'out of date: building when the current job ends'
    : `built ${time(overview?.built ?? null)}`;
  if (!overview) return <div className="empty">reading…</div>;
  if (overview.listing === null) {
    return (
      <div className="empty">
        The project has no SNES build yet. <button onClick={explorer.build} disabled={building}>Build it</button>
        <p className="note">The explorer shows what <code>superdevkit build snes</code> wrote: build/snes/*.s and the timing report.</p>
      </div>
    );
  }
  if (!detail) return <div className="empty">Choose a function on the left, or open the explorer from a function in the editor.<p className="note">{status}</p></div>;

  const f = detail.function;
  const own = f.file !== null && !f.file.startsWith('(kit) ');
  // the C lines' cycles, and where a click on one goes: the copy with the most lines (the function's own code has one)
  const main = detail.copies.reduce((best, c, i) => (c.blocks.length > detail.copies[best].blocks.length ? i : best), 0);
  const costs = lineCosts(detail, main);
  const worstDelta = change ? delta(change.worst, f.worst) : null;
  return (
    <div className="explorer-lab">
      <div className="explorer-head">
        <h2>{f.name}</h2>
        <span className="note">{f.file}{f.first !== null && `:${f.first}–${f.last}`}</span>
        <span className="explorer-bounds">
          best {cycles(f.best)} · worst {cycles(f.worst)}
          {worstDelta && <span className={`explorer-delta ${worstDelta.startsWith('+') ? 'worse' : 'better'}`}> ({worstDelta} since the build before)</span>}
        </span>
        <span className={`explorer-status${stale || building ? ' stale' : ''}`}>{status}</span>
      </div>
      {f.note && <p className="note explorer-note">{f.note}</p>}
      {change && (change.added.size > 0 || change.removed > 0) && (
        <p className="note explorer-note">The last build: {change.added.size} instructions new (marked), {change.removed} gone.</p>
      )}
      {failed && <pre className="explorer-failed" role="alert">The build failed; the view shows the build before.{'\n'}{failed.join('\n')}</pre>}
      <div className="explorer-sides">
        <div className="explorer-c" aria-label="The C code">
          {detail.source.map((l) => {
            const c = costs.get(l.line);
            return (
              <div
                key={l.line}
                className={`explorer-cline${lit === l.line ? ' lit' : ''}${c ? '' : ' nocode'}`}
                onMouseEnter={() => setLit(l.line)}
                onMouseLeave={() => setLit(null)}
                onClick={() => show(l.line)}
              >
                <button
                  className="explorer-lineno"
                  disabled={!own}
                  onClick={(e) => { e.stopPropagation(); if (own) onPlace(f.file!, l.line); }}
                  title={own ? 'Open in the editor' : undefined}
                >{l.line}</button>
                <code>{l.text}</code>
                <span className="explorer-cost" title={c?.calls ? 'and the calls on the line' : undefined}>{c && c.cycles !== null ? `${c.cycles}${c.calls ? '+' : ''}` : ''}</span>
              </div>
            );
          })}
          {detail.source.length === 0 && <p className="note">The file is not where the build read it.</p>}
        </div>
        <div className="explorer-asm" ref={code} aria-label="The code">
          {detail.copies.length === 0 && <p className="note">No copy of it in the code: nothing calls it.</p>}
          {detail.copies.map((copy, ci) => (
            <div key={ci} className="explorer-copy">
              {copy.caller !== null && (
                <div className="explorer-caller">
                  copy {ci + 1} of {detail.copies.length}, in <button className="link" onClick={() => explorer.choose(copy.caller!)}>{copy.caller.replace(/^_/, '')}</button>
                  {(() => {
                    const c = copyCost(copy.blocks);
                    return c !== null && ` · ${cycles(String(c))} on one pass`;
                  })()}
                </div>
              )}
              {copy.blocks.map((b, bi) => {
                const mine = b.file === f.file;
                const nested = !mine && b.line !== null && overview ? functionAt(overview.functions, b.file ?? '', b.line) : null;
                return (
                  <div
                    key={bi}
                    data-line={mine && ci === main ? b.line ?? undefined : undefined}
                    className={`explorer-block${mine ? '' : ' other'}${mine && lit !== null && lit === b.line ? ' lit' : ''}`}
                    onMouseEnter={() => mine && setLit(b.line)}
                    onMouseLeave={() => mine && setLit(null)}
                  >
                    {b.line !== null && (
                      <div className="explorer-bhead">
                        <span className="explorer-where">
                          {mine ? b.line : nested
                            ? <button className="link" onClick={() => explorer.choose(nested.label)} title={`${nested.name}, inlined here`}>{b.file?.split('/').pop()}:{b.line}</button>
                            : `${b.file?.split('/').pop()}:${b.line}`}
                        </span>
                        <code>{b.text}</code>
                        <span className="explorer-cost">{b.cost ?? ''}</span>
                      </div>
                    )}
                    {b.code.map((k, ki) => (
                      <div key={ki} className={`explorer-op ${k.kind}${change?.added.has(place(ci, bi, ki)) ? ' added' : ''}`}>
                        <code>{k.kind === 'note' ? `; ${k.text}` : k.text}</code>
                        {k.cycles && <span className="explorer-cyc">{k.cycles}</span>}
                      </div>
                    ))}
                  </div>
                );
              })}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
