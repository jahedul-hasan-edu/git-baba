import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import type { CommitStatFile, FileAtCommit, FileDiff } from '../../../shared/types';
import { DiffViewer } from '../../components/DiffViewer';
import { PaneIcon } from '../../components/PaneIcon';
import { FileDiffList } from '../../components/FileDiffList';
import { IconButton } from '../../components/ui/Button';
import { Modal } from '../../components/ui/Modal';
import { call } from '../../services/api';
import { useApp } from '../../state/AppState';
import { prefGet, prefSet } from '../../services/repoPrefs';
import { useTopLayer } from '../../components/ui/useTopLayer';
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
const LIST_KEY = 'gb.history.filesList';
const LIST_W_KEY = 'gb.history.filesW';
/** With `split`: the list's part of the width in percent, and the least it needs in pixels (as in styles.css). */
const LIST_W = { start: 30, min: 15, max: 60, least: 240 };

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
 * `dialog`: a clicked file opens in a dialog over the page, with all files beside it. Without it a click
 * only picks the file, and its diff shows below the list, or beside it with `split`.
 */
export function CommitFilesExplorer({ repoId, files, diffs, atCommit, context, dialog = false, split = false, start, baseRev, compact = false }: { /** Workspace commit pane: a plain "Files changed" header with a Path / Tree toggle. */ compact?: boolean; /** The older side, for line authors (the commit's parent; omitted: only the new side shows authors). */ baseRev?: string | null; repoId: string; files: CommitStatFile[]; diffs: FileDiff[]; atCommit: string | null; context?: string; dialog?: boolean; /** Files on the left, the picked one's diff on the right. */ split?: boolean; /** With `split`: the file to begin with. */ start?: string }) {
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
  const [focus, setFocus] = useState<string | null>(start ?? null);
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const [viewing, setViewing] = useState<FileAtCommit | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  // With `split`: the list can be hidden, or made wider and narrower. Both are remembered.
  const [listHidden, setListHidden] = useState(() => {
    try {
      return split && prefGet(LIST_KEY) === '0';
    } catch {
      return false;
    }
  });
  const [listW, setListW] = useState(() => {
    try {
      const w = Number(prefGet(LIST_W_KEY));
      return w >= LIST_W.min && w <= LIST_W.max ? w : LIST_W.start;
    } catch {
      return LIST_W.start;
    }
  });
  useEffect(() => {
    if (!split) return;
    try {
      prefSet(LIST_KEY, listHidden ? '0' : '1');
      prefSet(LIST_W_KEY, listW.toFixed(1));
    } catch {
      /* per-viewer convenience only */
    }
  }, [split, listHidden, listW]);
  const toggleRef = useRef<HTMLButtonElement>(null);
  const handleRef = useRef<HTMLDivElement>(null);
  /** While dragging: where on the handle it was taken. */
  const grab = useRef<number | null>(null);
  /** Moves the handle's left edge to `x` in the window. */
  const moveHandle = (x: number) => {
    const box = handleRef.current?.parentElement?.getBoundingClientRect();
    if (!box?.width) return;
    const least = Math.max(LIST_W.min, (LIST_W.least / box.width) * 100);
    setListW(Math.min(LIST_W.max, Math.max(least, ((x - box.left) / box.width) * 100)));
  };
  /** The file opened in the dialog, still marked in the list after it is closed. */
  const [opened, setOpened] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  // Another commit (or comparison): the dialog was about the last one.
  useEffect(() => {
    setOpen(false);
    setOpened(null);
  }, [files]);
  // In the dialog the list (or its button, when it is hidden) has the keyboard, so [ and ] step through the files at once.
  useLayoutEffect(() => {
    if (start) (listRef.current ?? toggleRef.current)?.focus({ preventScroll: true });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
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
  }, [focus, listHidden]);

  const fi = ordered.findIndex((f) => f.path === focus);
  const step = (d: number) => ordered.length && setFocus(ordered[(fi + d + ordered.length) % ordered.length].path);
  // Split (pop-up window): files on the left, the picked file's diff on the right — something is always open.
  const focused = fi >= 0 ? ordered[fi] : split ? (ordered[0] ?? null) : null;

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
      className={`fx-file ${depth ? 'tn' : ''} ${(compact ? opened : focus) === f.path ? 'on' : ''}`}
      style={{ paddingLeft: compact ? 10 + depth * 16 : 8 + depth * 14 }}
      onClick={() => {
        setFocus(f.path);
        if (!dialog) return;
        setOpened(f.path);
        setOpen(true);
      }}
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
        {split && (
          <IconButton ref={toggleRef} size="md" label={listHidden ? 'Show files' : 'Hide files'} onClick={() => setListHidden(!listHidden)}>
            <PaneIcon />
          </IconButton>
        )}
        {!listHidden && <Segmented
          label="View"
          value={(split || dialog) && view === 'stack' ? 'tree' : view}
          onChange={setView}
          options={(
            [
              { value: 'tree', label: <><Icon name="tree" size={14} /> Tree</>, title: 'Folders' },
              { value: 'list', label: <><Icon name="list" size={14} /> Path</>, title: 'Flat list with full paths' },
              { value: 'stack', label: <><Icon name="stack" size={14} /> All diffs</>, title: 'Every file diff stacked (classic view)' },
            ] as { value: View; label: ReactNode; title: string }[]
          ).filter((o) => !(split || dialog) || o.value !== 'stack')}
        />}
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
        <SearchField className="fx-search" value={search} onChange={setSearch} placeholder="Search files & changes" title="Search file names and changed lines" />
      </div>
      )}

      {view === 'stack' && !split && !dialog ? (
        <FileDiffList repoId={repoId} files={shown} diffs={diffs} atCommit={atCommit} search={search} />
      ) : (
        <>
          <div className={split ? `fx-split ${listHidden ? 'no-list' : ''}` : 'fx-flow'} style={split ? { ['--files-w' as string]: `${listW}%` } : undefined}>
          {listHidden ? (
            shown.length === 0 && <EmptyState small>No files match.</EmptyState>
          ) : (
            <div className="fx-list" ref={listRef} tabIndex={0}>
              {shown.length === 0 && <EmptyState small>No files match.</EmptyState>}
              {view === 'tree' || ((split || dialog) && view === 'stack') ? folderRows(tree, 0) : shown.map((f) => fileRow(f, 0, f.path))}
            </div>
          )}
          {split && !listHidden && (
            <div
              ref={handleRef}
              className="cx-rail-handle"
              role="separator"
              aria-orientation="vertical"
              aria-label="Width of the file list"
              aria-valuemin={LIST_W.min}
              aria-valuemax={LIST_W.max}
              aria-valuenow={Math.round(listW)}
              tabIndex={0}
              title="Drag to resize · double-click to reset"
              onDoubleClick={() => setListW(LIST_W.start)}
              onPointerDown={(e) => {
                if (e.button !== 0) return;
                grab.current = e.clientX - e.currentTarget.getBoundingClientRect().left;
                e.currentTarget.setPointerCapture(e.pointerId);
              }}
              // No text gets selected on the way, and the keyboard stays where it is.
              onMouseDown={(e) => e.preventDefault()}
              onPointerMove={(e) => grab.current !== null && moveHandle(e.clientX - grab.current)}
              onPointerUp={() => (grab.current = null)}
              onPointerCancel={() => (grab.current = null)}
              onKeyDown={(e) => {
                if (e.altKey || (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight')) return;
                e.preventDefault();
                moveHandle(e.currentTarget.getBoundingClientRect().left + (e.key === 'ArrowLeft' ? -16 : 16));
              }}
            />
          )}
          {!dialog && focused && (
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

      {open && opened && (
        <Modal title={context ?? 'Changes'} icon={<Icon name="commit" />} size="full" flush onClose={() => setOpen(false)}>
          <div className="hist-modal-body hist-modal-split">
            <CommitFilesExplorer split start={opened} repoId={repoId} files={files} diffs={diffs} atCommit={atCommit} baseRev={baseRev} context={context} />
          </div>
        </Modal>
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
