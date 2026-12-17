/**
 * The output of the last build or run, at the bottom of the window: the kit's messages as they arrive,
 * errors and warnings in their colours, and every place in the project (`src/game.c:12:5`) a link that
 * opens the file at that line.
 */
import { useEffect, useRef } from 'react';
import type { Job } from './api';
import { lineKind, pieces } from './outputText';

interface Props {
  job: Job | null;
  open: boolean;
  onToggle: () => void;
  onPlace: (path: string, line: number, column?: number) => void;
}

/** What the job is doing, in a few words. */
export function jobStatus(job: Job): string {
  const what = `${job.command} ${job.target}`;
  if (job.running) return `${what}: running…`;
  if (job.stopped) return `${what}: stopped`;
  if (job.exit === 0) return `${what}: done`;
  return `${what}: failed${job.exit === null ? '' : ` (exit ${job.exit})`}`;
}

export function Output({ job, open, onToggle, onPlace }: Props) {
  const body = useRef<HTMLDivElement>(null);
  const following = useRef(true);

  // keep the newest line in view, unless the reader scrolled up
  useEffect(() => {
    const el = body.current;
    if (el && following.current) el.scrollTop = el.scrollHeight;
  }, [job?.lines.length, open]);

  const state = !job ? 'none' : job.running ? 'running' : job.exit === 0 && !job.stopped ? 'ok' : 'failed';
  return (
    <div className={`output${open ? ' open' : ''}`}>
      <div className="output-bar" onClick={onToggle} title={open ? 'Hide the output' : 'Show the output'}>
        <span className="output-toggle">{open ? '▾' : '▸'}</span>
        <span>Output</span>
        {job && <span className={`job-status ${state}`}>{jobStatus(job)}</span>}
      </div>
      {open && (
        <div
          className="output-body"
          ref={body}
          onScroll={(e) => {
            const el = e.currentTarget;
            following.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
          }}
        >
          {!job && <div className="output-line plain">Nothing built yet: choose a target and Build or Run.</div>}
          {job?.lines.map((line, i) => (
            <div key={i} className={`output-line ${lineKind(line)}`}>
              {pieces(line).map((p, j) => ('path' in p
                ? <a key={j} href="#" onClick={(e) => { e.preventDefault(); onPlace(p.path, p.line, p.column); }}>{p.text}</a>
                : <span key={j}>{p.text}</span>))}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
