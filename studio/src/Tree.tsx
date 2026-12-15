/**
 * The project's files as a tree, the project folder at the top: nothing above it is shown or reachable.
 * Folders are read when they are opened, and read again when something in them changed on disk.
 */
import { useCallback, useEffect, useState } from 'react';
import type { Api, Entry } from './api';
import { join } from './paths';

interface Props {
  api: Api;
  projectName: string;
  /** changes when folders must be read again; `changedDirs` says which ("" among them: all) */
  refresh: number;
  changedDirs: ReadonlySet<string>;
  selected: string | null;
  onSelect: (path: string, dir: boolean) => void;
  onOpen: (path: string) => void;
  onError: (message: string) => void;
}

export function Tree({ api, projectName, refresh, changedDirs, selected, onSelect, onOpen, onError }: Props) {
  const [listings, setListings] = useState<ReadonlyMap<string, Entry[]>>(new Map());
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(new Set(['']));

  const load = useCallback(async (dir: string) => {
    try {
      const entries = await api.list(dir);
      setListings((old) => new Map(old).set(dir, entries));
    } catch (e) {
      // a folder that went away is closed
      setExpanded((old) => { const next = new Set(old); next.delete(dir); return next; });
      setListings((old) => { const next = new Map(old); next.delete(dir); return next; });
      if (dir === '') onError(`The project folder: ${(e as Error).message}`);
    }
  }, [api, onError]);

  useEffect(() => { void load(''); }, [load]);

  // read again what changed and is open
  useEffect(() => {
    if (refresh === 0) return;
    for (const dir of expanded) {
      if (changedDirs.has('') || changedDirs.has(dir)) void load(dir);
    }
    // (only on a new refresh, not when a folder is opened)
  }, [refresh]);

  const toggle = (dir: string) => {
    const next = new Set(expanded);
    if (next.has(dir)) {
      next.delete(dir);
    } else {
      next.add(dir);
      void load(dir);
    }
    setExpanded(next);
  };

  const rows: React.ReactNode[] = [];
  const walk = (dir: string, depth: number) => {
    for (const entry of listings.get(dir) ?? []) {
      const path = join(dir, entry.name);
      const open = entry.dir && expanded.has(path);
      rows.push(
        <div
          key={path}
          className={`tree-row${selected === path ? ' selected' : ''}`}
          style={{ paddingLeft: 8 + depth * 14 }}
          title={entry.dir ? path : `${path} (${entry.size} bytes)`}
          onClick={() => { onSelect(path, entry.dir); if (entry.dir) toggle(path); else onOpen(path); }}
          onKeyDown={(e) => { if (e.key === 'Enter') { onSelect(path, entry.dir); if (entry.dir) toggle(path); else onOpen(path); } }}
          tabIndex={0}
          role="treeitem"
          aria-expanded={entry.dir ? open : undefined}
        >
          <span className="tree-icon">{entry.dir ? (open ? '▾' : '▸') : ''}</span>
          <span className={entry.dir ? 'tree-dir' : 'tree-file'}>{entry.name}</span>
        </div>,
      );
      if (open) walk(path, depth + 1);
    }
  };
  walk('', 1);

  return (
    <div className="tree" role="tree">
      <div
        className={`tree-row tree-root${selected === '' ? ' selected' : ''}`}
        style={{ paddingLeft: 8 }}
        onClick={() => onSelect('', true)}
        title="The project folder: the studio sees it and what is below it"
        role="treeitem"
        aria-expanded
      >
        <span className="tree-icon">▾</span>
        <span className="tree-dir">{projectName}</span>
      </div>
      {rows}
    </div>
  );
}
