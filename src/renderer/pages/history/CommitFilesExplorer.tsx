import { CLOSE_DOCK_EVENT } from '../../services/dock';
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import type { CommitStatFile, FileAtCommit, FileDiff } from '../../../shared/types';
import { DiffViewer } from '../../components/DiffViewer';
import { FileDiffList } from '../../components/FileDiffList';
import { Modal } from '../../components/ui/Modal';
import { DiffTheater } from './DiffTheater';
import { createPortal } from 'react-dom';
import { call } from '../../services/api';
import { useApp } from '../../state/AppState';
import { prefGet, prefSet } from '../../services/repoPrefs';
import { dialogOpen, useTopLayer } from '../../components/ui/useTopLayer';
import { Segmented } from '../../components/ui/Segmented';
import { Menu, MenuItem, MenuSep, MenuTitle } from '../../components/ui/Menu';
import { SearchField } from '../../components/ui/SearchField';
import { Badge } from '../../components/ui/Badge';
import { EmptyState } from '../../components/ui/EmptyState';
import { Icon } from '../../components/ui/Icon';

type View = 'tree' | 'list' | 'stack';
type Status = CommitStatFile['status'];

const STATUS: Record<Status, { letter: string; label: string }> = {
  added: { letter: 'A', label: 'Added' },
  modified: { letter: 'M', label: 'Modified' },
  deleted: { letter: 'D', label: 'Deleted' },
  renamed: { letter: 'R', label: 'Renamed' },
  copied: { letter: 'C', label: 'Copied' },
  typechange: { letter: 'T', label: 'Type changed' },
};

const EXT_ICON: [RegExp, ReactNode][] = [
  [/\.(tsx?|jsx?|mjs|cjs)$/, <Icon name="file-code" />],
  [/\.(css|scss|less)$/, <Icon name="palette" />],
  [/\.(json|ya?ml|toml|ini|env)$/, <Icon name="settings" />],
  [/\.(md|mdx|txt|rst)$/, <Icon name="file-text" />],
  [/\.(png|jpe?g|gif|svg|webp|ico)$/, <Icon name="image" />],
  [/\.(py|rb|go|rs|java|kt|cs|php|c|cpp|h|swift)$/, <Icon name="file-code" />],
  [/(^|\/)(package(-lock)?\.json|Dockerfile|Makefile|\.gitignore)$/, <Icon name="box" />],
  [/\.(html?|xml)$/, <Icon name="globe" />],
  [/\.(sh|ps1|bat|cmd)$/, <Icon name="keyboard" />],
];
export const fileIcon = (p: string) => EXT_ICON.find(([re]) => re.test(p))?.[1] ?? <Icon name="file" />;
const VIEW_KEY = 'gb.history.filesView';
const VIEW_KEY_COMPACT = 'gb.ws.filesView';

interface Folder {
  name: string;
  path: string;
  folders: Map<string, Folder>;
  files: CommitStatFile[];
  add: number;
  del: number;
  count: number;
}

function buildTree(files: CommitStatFile[]): Folder {
  const root: Folder = { name: '', path: '', folders: new Map(), files: [], add: 0, del: 0, count: 0 };
  for (const f of files) {
    const parts = f.path.split('/');
    let node = root;
    node.add += f.additions;
    node.del += f.deletions;
    node.count++;
    for (const part of parts.slice(0, -1)) {
      const path = node.path ? `${node.path}/${part}` : part;
      let next = node.folders.get(part);
      if (!next) node.folders.set(part, (next = { name: part, path, folders: new Map(), files: [], add: 0, del: 0, count: 0 }));
      next.add += f.additions;
      next.del += f.deletions;
      next.count++;
      node = next;
    }
    node.files.push(f);
  }
  // Collapse single-child folder chains ("src/renderer/pages" instead of three levels).
  const squash = (n: Folder): Folder => {
    for (const [k, c] of n.folders) n.folders.set(k, squash(c));
    if (n.path && n.files.length === 0 && n.folders.size === 1) {
      const only = [...n.folders.values()][0];
      return { ...only, name: `${n.name}/${only.name}` };
    }
    return n;
  };
  return squash(root);
}

function ChangeBar({ add, del, max }: { add: number; del: number; max: number }) {
  const total = add + del;
  const w = Math.max(6, Math.round((Math.min(total, max) / Math.max(max, 1)) * 48));
  return (
    <span className="fx-bar" style={{ width: w }} title={`+${add} −${del}`}>
      <span className="fx-bar-add" style={{ width: `${total ? (add / total) * 100 : 0}%` }} />
      <span className="fx-bar-del" style={{ width: `${total ? (del / total) * 100 : 0}%` }} />
    </span>
  );
}

/** Commit file changes, GitKraken-style: tree/list of files with filters and a focused diff, or every diff stacked. */
/**
 * `dockHost`: where a clicked file's diff opens (the centre pane, over the graph). Without it a click
 * only focuses the file and the diff opens inline or in the focus view.
 */
export function CommitFilesExplorer({ repoId, files, diffs, atCommit, context, dockHost, split = false, baseRev, compact = false }: { /** Workspace commit pane: a plain "Files changed" header with a Path / Tree toggle. */ compact?: boolean; /** The older side, for line authors (the commit's parent; omitted: only the new side shows authors). */ baseRev?: string | null; repoId: string; files: CommitStatFile[]; diffs: FileDiff[]; atCommit: string | null; context?: string; dockHost?: HTMLElement | null; split?: boolean }) {
  const { toast, showError } = useApp();
  const [view, setView] = useState<View>(() => {
    try {
      if (compact) return prefGet(VIEW_KEY_COMPACT) === 'tree' ? 'tree' : 'list';
      return (prefGet(VIEW_KEY) as View) || 'tree';
    } catch {
      return 'tree';
    }
  });
  const [only, setOnly] = useState<Set<Status>>(new Set());
  const [search, setSearch] = useState('');
  const [focus, setFocus] = useState<string | null>(null);
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const [viewing, setViewing] = useState<FileAtCommit | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const [theater, setTheater] = useState<string | null>(null);
  const [docked, setDocked] = useState(false);
  // Another commit (or comparison): close the centre diff.
  useEffect(() => setDocked(false), [files]);
  // Inline / pop-up diff: one header row; layout and file actions live behind ⋮.
  const [more, setMore] = useState(false);
  const moreRef = useRef<HTMLDivElement>(null);
  const [diffMode, setDiffMode] = useState<'unified' | 'split'>(() => {
    try {
      return prefGet('gb.history.diffMode') === 'split' ? 'split' : 'unified';
    } catch {
      return 'unified';
    }
  });
  const pickDiffMode = (m: 'unified' | 'split') => {
    setDiffMode(m);
    try {
      prefSet('gb.history.diffMode', m);
    } catch {
      /* per-viewer convenience */
    }
  };
  useTopLayer(more, () => setMore(false), moreRef);
  useEffect(() => {
    const close = () => setDocked(false);
    window.addEventListener(CLOSE_DOCK_EVENT, close);
    return () => window.removeEventListener(CLOSE_DOCK_EVENT, close);
  }, []);
  const [openMode, setOpenMode] = useState<'focus' | 'inline'>(() => {
    try {
      return prefGet('gb.history.diffOpen') === 'inline' ? 'inline' : 'focus';
    } catch {
      return 'focus';
    }
  });
  const pickOpenMode = (m: 'focus' | 'inline') => {
    setOpenMode(m);
    try {
      prefSet('gb.history.diffOpen', m);
    } catch {
      /* per-viewer convenience */
    }
  };

  useEffect(() => {
    try {
      prefSet(compact ? VIEW_KEY_COMPACT : VIEW_KEY, view);
    } catch {
      /* per-viewer convenience only */
    }
  }, [view]);

  const byPath = useMemo(() => new Map(diffs.map((d) => [d.status === 'deleted' ? d.oldPath : d.newPath, d])), [diffs]);
  const term = search.trim().toLowerCase();
  const counts = useMemo(() => {
    const c = new Map<Status, number>();
    files.forEach((f) => c.set(f.status, (c.get(f.status) ?? 0) + 1));
    return c;
  }, [files]);
  const shown = useMemo(
    () =>
      files.filter((f) => {
        if (only.size && !only.has(f.status)) return false;
        if (term) {
          const d = byPath.get(f.path);
          return f.path.toLowerCase().includes(term) || !!d?.hunks.some((h) => h.lines.some((l) => l.content.toLowerCase().includes(term)));
        }
        return true;
      }),
    [files, only, term, byPath],
  );
  const maxChange = useMemo(() => Math.max(1, ...files.map((f) => f.additions + f.deletions)), [files]);
  const tree = useMemo(() => buildTree(shown), [shown]);

  // Order used for keyboard / prev-next: the visual order of the current view.
  const ordered = useMemo(() => {
    if (view !== 'tree') return shown;
    const out: CommitStatFile[] = [];
    const walk = (n: Folder) => {
      [...n.folders.values()].sort((a, b) => a.name.localeCompare(b.name)).forEach((c) => !collapsed.has(c.path) && walk(c));
      [...n.files].sort((a, b) => a.path.localeCompare(b.path)).forEach((f) => out.push(f));
    };
    walk(tree);
    return out;
  }, [view, shown, tree, collapsed]);

  useEffect(() => {
    if (!ordered.length) return setFocus(null);
    if (!focus || !ordered.some((f) => f.path === focus)) setFocus(ordered[0].path);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ordered]);
  useEffect(() => {
    listRef.current?.querySelector(`[data-file="${CSS.escape(focus ?? '')}"]`)?.scrollIntoView({ block: 'nearest' });
  }, [focus]);

  const fi = ordered.findIndex((f) => f.path === focus);
  const step = (d: number) => ordered.length && setFocus(ordered[(fi + d + ordered.length) % ordered.length].path);
  // Split (pop-up window): files on the left, the picked file's diff on the right — something is always open.
  const focused = fi >= 0 ? ordered[fi] : split ? (ordered[0] ?? null) : null;
  const dock = !!dockHost;
  const inline = split || openMode === 'inline';

  useEffect(() => {
    if (!docked) return;
    const onKey = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement).tagName === 'INPUT' || dialogOpen()) return;
      if (e.key === 'Escape') (e.preventDefault(), setDocked(false));
      if (e.key === ']') (e.preventDefault(), step(1));
      if (e.key === '[') (e.preventDefault(), step(-1));
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  const copy = async (text: string, what: string) => {
    try {
      await call('app:copyText', { text });
      toast(`${what} copied`);
    } catch (err) {
      showError(err);
    }
  };
  const openAt = (f: CommitStatFile) =>
    atCommit &&
    call('graph:fileAt', { repoId, hash: atCommit, path: f.path })
      .then(setViewing)
      .catch(showError);

  const toggleStatus = (s: Status) =>
    setOnly((o) => {
      const n = new Set(o);
      if (n.has(s)) n.delete(s);
      else n.add(s);
      return n;
    });

  const fileRow = (f: CommitStatFile, depth: number, label: string) => (
    <div
      key={f.path}
      data-file={f.path}
      className={`fx-file ${depth ? 'tn' : ''} ${focus === f.path && !compact ? 'on' : ''} ${docked && focus === f.path ? 'docked' : ''}`}
      style={{ paddingLeft: compact ? 10 + depth * 16 : 8 + depth * 14 }}
      onClick={() => {
        setFocus(f.path);
        if (dock) setDocked(true);
      }}
      onDoubleClick={() => setTheater(f.path)}
      title={f.oldPath ? `${f.oldPath} → ${f.path}` : f.path}
    >
      <span className={`fx-st ${f.status}`}>{STATUS[f.status].letter}</span>
      <span className="fx-ico">{fileIcon(f.path)}</span>
      <span className="fx-name ellipsis grow">
        {view === 'list' && label.includes('/') ? (
          <>
            <span className="fx-dir">{label.slice(0, label.lastIndexOf('/') + 1)}</span>
            {label.slice(label.lastIndexOf('/') + 1)}
          </>
        ) : (
          label
        )}
        {f.oldPath && <span className="fx-dir"> ← {f.oldPath.split('/').pop()}</span>}
      </span>
      {f.binary ? (
        <span className="badge">bin</span>
      ) : (
        <>
          <span className="fx-num add">+{f.additions}</span>
          <span className="fx-num del">−{f.deletions}</span>
          <ChangeBar add={f.additions} del={f.deletions} max={maxChange} />
        </>
      )}
    </div>
  );

  const folderRows = (n: Folder, depth: number): React.ReactNode[] => {
    const out: React.ReactNode[] = [];
    [...n.folders.values()]
      .sort((a, b) => a.name.localeCompare(b.name))
      .forEach((c) => {
        const closed = collapsed.has(c.path);
        out.push(
          <div
            key={`d:${c.path}`}
            className={`fx-folder ${depth ? 'tn' : ''}`}
            style={{ paddingLeft: compact ? 10 + depth * 16 : 8 + depth * 14 }}
            onClick={() =>
              setCollapsed((s) => {
                const x = new Set(s);
                if (x.has(c.path)) x.delete(c.path);
                else x.add(c.path);
                return x;
              })
            }
          >
            {compact ? (
              <>
                <span className={`rn-caret ${closed ? '' : 'open'}`} aria-hidden>›</span>
                <span className="chg-folder" aria-hidden>
                  <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round">
                    <path d="M3 6.5A1.5 1.5 0 0 1 4.5 5h4.6l2 2h8.4A1.5 1.5 0 0 1 21 8.5v9A1.5 1.5 0 0 1 19.5 19h-15A1.5 1.5 0 0 1 3 17.5z" />
                  </svg>
                </span>
                <span className="chg-dir-name">{c.name}</span>
                <span className="chg-n">{c.count}</span>
              </>
            ) : (
              <>
                <span className="fx-caret">{closed ? '▸' : '▾'}</span>
                <span className="fx-ico">{closed ? <Icon name="folder" size={14} /> : <Icon name="folder" size={14} />}</span>
                <span className="ellipsis grow">{c.name}</span>
                <span className="fx-count">{c.count}</span>
                <ChangeBar add={c.add} del={c.del} max={maxChange * 2} />
              </>
            )}
          </div>,
        );
        if (!closed) out.push(...folderRows(c, depth + 1));
      });
    [...n.files].sort((a, b) => a.path.localeCompare(b.path)).forEach((f) => out.push(fileRow(f, depth, f.path.split('/').pop()!)));
    return out;
  };

  return (
    <div className={`fx ${compact ? 'fx-compact' : ''}`} onKeyDown={(e) => {
      if ((e.target as HTMLElement).tagName === 'INPUT') return;
      if (e.key === ']' || (e.altKey && e.key === 'ArrowDown')) (e.preventDefault(), step(1));
      if (e.key === '[' || (e.altKey && e.key === 'ArrowUp')) (e.preventDefault(), step(-1));
    }}>
      {compact ? (
        <div className="cdv-files-h">
          Files changed <Badge>{files.length}</Badge>
          <span className="grow" />
          <Segmented
            size="sm"
            label="View"
            value={view === 'list' ? 'list' : 'tree'}
            onChange={setView}
            options={[
              { value: 'list', label: 'Path' },
              { value: 'tree', label: 'Tree' },
            ]}
          />
        </div>
      ) : (
      <div className="fx-toolbar">
        <Segmented
          label="View"
          value={(split || dock) && view === 'stack' ? 'tree' : view}
          onChange={setView}
          options={(
            [
              { value: 'tree', label: <><Icon name="tree" size={14} /> Tree</>, title: 'Folders' },
              { value: 'list', label: <><Icon name="list" size={14} /> Path</>, title: 'Flat list with full paths' },
              { value: 'stack', label: <><Icon name="stack" size={14} /> All diffs</>, title: 'Every file diff stacked (classic view)' },
            ] as { value: View; label: ReactNode; title: string }[]
          ).filter((o) => !(split || dock) || o.value !== 'stack')}
        />
        <div className="fx-chips">
          {(Object.keys(STATUS) as Status[])
            .filter((s) => counts.get(s))
            .map((s) => (
              <button key={s} className={`fx-chip ${s} ${only.has(s) ? 'on' : ''}`} onClick={() => toggleStatus(s)} title={`Show only ${STATUS[s].label.toLowerCase()} files`}>
                {STATUS[s].letter} {counts.get(s)}
              </button>
            ))}
          {only.size > 0 && (
            <button className="fx-chip clear" onClick={() => setOnly(new Set())}>
              <Icon name="close" size={14} />
            </button>
          )}
        </div>
        {view !== 'stack' && !dock && !split && (
          <Segmented
            label="How a file’s diff opens"
            value={openMode}
            onChange={pickOpenMode}
            options={[
              { value: 'focus', label: <><Icon name="full" size={14} /> Focus view</>, title: 'Open diffs in the focus view (button below, double-click or )' },
              { value: 'inline', label: <><Icon name="below" size={14} /> Inline</>, title: 'Show the diff below the file list' },
            ]}
          />
        )}
        <SearchField className="fx-search" value={search} onChange={setSearch} placeholder="Search files & changes" title="Search file names and changed lines" />
      </div>
      )}

      {view === 'stack' && !split && !dock ? (
        <FileDiffList repoId={repoId} files={shown} diffs={diffs} atCommit={atCommit} search={search} />
      ) : (
        <>
          <div className={split ? 'fx-split' : 'fx-flow'}>
          <div className="fx-list" ref={listRef} tabIndex={0}>
            {shown.length === 0 && <EmptyState small>No files match.</EmptyState>}
            {view === 'tree' || ((split || dock) && view === 'stack') ? folderRows(tree, 0) : shown.map((f) => fileRow(f, 0, f.path))}
          </div>
          {!split && !dock && openMode === 'focus' && shown.length > 0 && (
            <button className="fx-focus-cta" onClick={() => setTheater(focused?.path ?? ordered[0]?.path ?? null)}>
              <span className="fx-focus-ico"><Icon name="full" size={14} /></span>
              <span>
                <strong>Open the changes in focus view</strong>
                <span className="small muted"> — big, readable diff with file rail{focused ? ` · starts at ${focused.path.split('/').pop()}` : ''}</span>
              </span>
            </button>
          )}
          {!dock && inline && focused && (
            <div className="fx-diff">
              <div className="fx-diff-head">
                <span className={`fx-st ${focused.status}`}>{STATUS[focused.status].letter}</span>
                <span className="mono ellipsis grow" title={focused.oldPath ? `${focused.oldPath} → ${focused.path}` : focused.path}>
                  {focused.path.includes('/') && <span className="muted">{focused.path.slice(0, focused.path.lastIndexOf('/') + 1)}</span>}
                  <strong>{focused.path.split('/').pop()}</strong>
                  {focused.oldPath && <span className="muted"> ← {focused.oldPath.split('/').pop()}</span>}
                </span>
                {!focused.binary && (
                  <span className="small mono nowrap">
                    <span className="text-ok">+{focused.additions}</span> <span className="text-danger">−{focused.deletions}</span>
                  </span>
                )}
                <div className="hd-more" ref={moreRef}>
                  <button className={`hd-more-btn ${more ? 'on' : ''}`} onClick={() => setMore((m) => !m)} title="View and file actions" aria-haspopup="menu" aria-expanded={more}>
                    <Icon name="more" size={14} />
                  </button>
                  {more && (
                    <Menu label="View and file actions" onClick={() => setMore(false)}>
                      <MenuTitle>View</MenuTitle>
                      {(
                        [
                          ['unified', <Icon name="list" />, 'Unified'],
                          ['split', <Icon name="split" />, 'Side-by-side'],
                        ] as const
                      ).map(([m, ico, label]) => (
                        <MenuItem key={m} icon={ico} checked={diffMode === m} onClick={() => pickDiffMode(m)}>
                          {label}
                        </MenuItem>
                      ))}
                      <MenuSep />
                      <MenuItem icon={<Icon name="up" />} hint="[" onClick={() => step(-1)}>
                        Previous file
                      </MenuItem>
                      <MenuItem icon={<Icon name="down" />} hint={`] · ${fi + 1}/${ordered.length}`} onClick={() => step(1)}>
                        Next file
                      </MenuItem>
                      <MenuSep />
                      {!split && (
                        <MenuItem icon={<Icon name="full" />} onClick={() => setTheater(focused.path)}>
                          Focus view
                        </MenuItem>
                      )}
                      {atCommit && focused.status !== 'deleted' && (
                        <MenuItem icon={<Icon name="eye" />} onClick={() => openAt(focused)}>
                          View whole file
                        </MenuItem>
                      )}
                      <MenuItem icon={<Icon name="copy" />} onClick={() => copy(focused.path, 'File path')}>
                        Copy path
                      </MenuItem>
                      <MenuItem icon={<Icon name="folder" />} onClick={() => call('graph:reveal', { repoId, path: focused.path }).catch(showError)}>
                        Show in folder
                      </MenuItem>
                    </Menu>
                  )}
                </div>
              </div>
              {byPath.get(focused.path) ? <DiffViewer diff={byPath.get(focused.path)!} highlight={term} hideHeader forceMode={diffMode} blame={atCommit ? { repoId, oldRev: baseRev ?? null, newRev: atCommit } : undefined} /> : <EmptyState small>No textual changes.</EmptyState>}
            </div>
          )}
          </div>
        </>
      )}

      {dock &&
        docked &&
        focused &&
        createPortal(
          <div className="ws-diff">
            <div className="ws-diff-body">{byPath.get(focused.path) ? <DiffViewer diff={byPath.get(focused.path)!} highlight={term} /> : <EmptyState>No textual changes for this file.</EmptyState>}</div>
          </div>,
          dockHost!,
        )}
      {theater && (
        <DiffTheater
          files={ordered.length ? ordered : shown}
          diffs={byPath}
          start={theater}
          context={context ?? (atCommit ? `Commit ${atCommit.slice(0, 7)}` : undefined)}
          highlight={term}
          onClose={() => setTheater(null)}
          onViewFile={atCommit ? (f) => void openAt(f) : undefined}
        />
      )}
      {viewing && (
        <Modal title={`${viewing.path} @ ${viewing.hash.slice(0, 8)}`} size="lg" onClose={() => setViewing(null)} footer={<button className="btn" onClick={() => setViewing(null)}>Close</button>}>
        {viewing.binary ? (
          <EmptyState>Binary file.</EmptyState>
        ) : (
          <pre className="file-view">
            {viewing.content.split('\n').map((l, i) => (
              <div key={i}>
                <span className="ln-view">{i + 1}</span>
                {l}
              </div>
            ))}
          </pre>
        )}
        </Modal>
      )}
    </div>
  );
}
