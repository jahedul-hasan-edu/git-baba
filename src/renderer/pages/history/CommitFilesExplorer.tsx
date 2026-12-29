import { useDeferredValue, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import type { CommitStatFile, FileAtCommit, FileDiff } from '../../../shared/types';
import { DiffViewer } from '../../components/DiffViewer';
import { PaneIcon } from '../../components/PaneIcon';
import { FileDiffList } from '../../components/FileDiffList';
import { IconButton } from '../../components/ui/Button';
import { Modal } from '../../components/ui/Modal';
import { call } from '../../services/api';
import { useApp } from '../../state/AppState';
import { isMac, shortcut } from '../../services/keys';
import { prefGet, prefSet } from '../../services/repoPrefs';
import { useTopLayer } from '../../components/ui/useTopLayer';
import { Segmented } from '../../components/ui/Segmented';
import { Menu, MenuItem, MenuSep, MenuTitle } from '../../components/ui/Menu';
import { SearchField } from '../../components/ui/SearchField';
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
  // Sort the folders, and collapse single-child chains ("src/renderer/pages" instead of three levels).
  const squash = (n: Folder): Folder => {
    const inside = [...n.folders.values()].map(squash).sort((a, b) => a.name.localeCompare(b.name));
    n.folders = new Map(inside.map((c) => [c.path, c]));
    if (n.path && n.files.length === 0 && n.folders.size === 1) {
      const only = [...n.folders.values()][0];
      return { ...only, name: `${n.name}/${only.name}` };
    }
    return n;
  };
  return squash(root);
}

/**
 * For a narrow panel: one level, with every folder that has changed files of its own, and a subfolder before the
 * folder it is in. A folder goes by its own name, with as much of its path as sets it apart from the others.
 */
function buildGroups(files: CommitStatFile[]): Folder {
  const tree = buildTree(files);
  const groups: Folder[] = [];
  const walk = (n: Folder) => {
    foldersIn(n).forEach(walk);
    if (n.path && n.files.length) groups.push({ ...n, folders: new Map() });
  };
  walk(tree);
  let same = groups;
  for (let parts = 1; same.length; parts++) {
    const times = new Map<string, number>();
    for (const g of same) {
      g.name = g.path.split('/').slice(-parts).join('/');
      times.set(g.name, (times.get(g.name) ?? 0) + 1);
    }
    same = same.filter((g) => times.get(g.name)! > 1);
  }
  return { ...tree, folders: new Map(groups.map((g) => [g.path, g])) };
}

/** What is in a folder, in the order it is shown. */
const foldersIn = (n: Folder) => [...n.folders.values()];
const filesIn = (n: Folder) => [...n.files].sort((a, b) => a.path.localeCompare(b.path));
/** "a/b/c.ts" → "a", "a/b". */
const dirsOf = (path: string) => path.split('/').slice(0, -1).map((_, i, parts) => parts.slice(0, i + 1).join('/'));
/** Gives a part the keyboard when it appears. Not an inline function: that would run again each time it is drawn. */
const takeFocus = (el: HTMLElement | null) => el?.focus({ preventScroll: true });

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
 * only picks the file, and its diff shows below the list, or beside it with `split`. There the folders start
 * folded, except those of the picked file, and everything has a key (see "Files of a commit" in the shortcuts window).
 */
export function CommitFilesExplorer({ repoId, files, diffs, atCommit, context, dialog = false, split = false, start, baseRev, compact = false }: { /** The commit's side panel: the totals and a Path / Tree toggle above, and the folders on one level. */ compact?: boolean; /** The older side, for line authors (the commit's parent; omitted: only the new side shows authors). */ baseRev?: string | null; repoId: string; files: CommitStatFile[]; diffs: FileDiff[]; atCommit: string | null; context?: string; dialog?: boolean; /** Files on the left, the picked one's diff on the right. */ split?: boolean; /** With `split`: the file to begin with. */ start?: string }) {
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
  /** The folders that aren't as they start: open ones with `split`, folded ones without it. */
  const [toggled, setToggled] = useState<Set<string>>(() => new Set(split && start ? dirsOf(start) : []));
  /** The folder the arrow keys are on. Null: they are on the picked file. */
  const [cursor, setCursor] = useState<string | null>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const diffRef = useRef<HTMLDivElement>(null);
  const uid = useId();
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
  // In the dialog the list (or its button, when it is hidden) has the keyboard, so the arrow keys step through the files at once.
  useLayoutEffect(() => {
    if (start) (listRef.current ?? toggleRef.current)?.focus({ preventScroll: true });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  // Hiding the list from the list itself: the keyboard moves on to its button.
  const wasHidden = useRef(listHidden);
  useLayoutEffect(() => {
    if (wasHidden.current === listHidden) return;
    wasHidden.current = listHidden;
    if (document.activeElement === document.body) (listRef.current ?? toggleRef.current)?.focus({ preventScroll: true });
  }, [listHidden]);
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
  const tree = useMemo(() => (compact ? buildGroups(shown) : buildTree(shown)), [compact, shown]);

  const asTree = view === 'tree' || ((split || dialog) && view === 'stack');
  /** Every file in the order of the current view, also those in folded folders, and for each row the folder it is in. */
  const { ordered, folders, parent } = useMemo(() => {
    const ordered: CommitStatFile[] = [];
    const folders = new Map<string, Folder>();
    const parent = new Map<string, string>();
    const walk = (n: Folder) => {
      for (const c of foldersIn(n)) {
        if (n.path) parent.set(c.path, n.path);
        folders.set(c.path, c);
        walk(c);
      }
      for (const f of filesIn(n)) {
        if (n.path) parent.set(f.path, n.path);
        ordered.push(f);
      }
    };
    if (asTree) walk(tree);
    return { ordered: asTree ? ordered : shown, folders, parent };
  }, [asTree, shown, tree]);

  // Every match shows: nothing is folded while the files are searched or filtered.
  const filtering = !!term || only.size > 0;
  const isFolded = (dir: string) => !filtering && toggled.has(dir) !== split;
  const at = cursor !== null && folders.has(cursor) ? cursor : null;
  const setFolded = (dirs: string[], folded: boolean) =>
    setToggled((s) => {
      const n = new Set(s);
      for (const d of dirs) {
        if (folded === split) n.delete(d);
        else n.add(d);
      }
      return n;
    });
  /** Picks a file and unfolds the folders it is in. */
  const show = (path: string) => {
    setFocus(path);
    setCursor(null);
    setFolded(compact ? dirsOf(path).slice(-1) : dirsOf(path), false);
  };
  const toggleFolder = (dir: string) => {
    // A list that leaves the keys to the page has no place for them to show.
    if (!dialog) setCursor(dir);
    if (!filtering) setFolded([dir], !isFolded(dir));
  };

  useEffect(() => {
    if (!ordered.length) return setFocus(null);
    if (!focus || !ordered.some((f) => f.path === focus)) show(ordered[0].path);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ordered]);
  useEffect(() => {
    const row = at !== null ? `[data-dir="${CSS.escape(at)}"]` : `[data-file="${CSS.escape(focus ?? '')}"]`;
    listRef.current?.querySelector(row)?.scrollIntoView({ block: 'nearest' });
  }, [focus, at, listHidden]);

  const fi = ordered.findIndex((f) => f.path === focus);
  const step = (d: number, from = fi) => ordered.length && show(ordered[(from + d + ordered.length) % ordered.length].path);
  // Split (pop-up window): files on the left, the picked file's diff on the right — something is always open.
  const focused = fi >= 0 ? ordered[fi] : split ? (ordered[0] ?? null) : null;
  // With an arrow key held down the list keeps up, and only the file it stops at gets its diff drawn.
  const later = useDeferredValue(focused);
  const showing = later && ordered.includes(later) ? later : focused;
  useLayoutEffect(() => {
    if (split && diffRef.current) diffRef.current.scrollTop = 0;
  }, [split, showing?.path]);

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

  const canOpen = (f: CommitStatFile) => !!atCommit && f.status !== 'deleted';

  /** What a key does while the list or the space around it has the keyboard. */
  const treeKey = (key: string): (() => unknown) | null => {
    if (key === 'Home') return () => step(0, 0);
    if (key === 'End') return () => step(-1, 0);
    if (listHidden) return null;
    if (key === 'ArrowLeft') {
      if (at !== null && !filtering && !isFolded(at)) return () => setFolded([at], true);
      const up = parent.get(at ?? focus ?? '');
      return up === undefined ? null : () => setCursor(up);
    }
    if (at === null) return null;
    if (key === 'Enter' || key === ' ') return () => toggleFolder(at);
    if (key !== 'ArrowRight') return null;
    if (isFolded(at)) return () => setFolded([at], false);
    const [inner] = foldersIn(folders.get(at)!);
    return () => (inner ? setCursor(inner.path) : show(filesIn(folders.get(at)!)[0].path));
  };
  /** Keys that work anywhere in here while nothing is typed. */
  const LETTERS: Record<string, () => unknown> = {
    f: () => split && setListHidden(!listHidden),
    t: () => !listHidden && setView(asTree ? 'list' : 'tree'),
    s: () => pickDiffMode(diffMode === 'split' ? 'unified' : 'split'),
    o: () => focused && canOpen(focused) && openAt(focused),
    c: () => focused && copy(focused.path, 'File path'),
  };
  const keyAction = (e: KeyboardEvent<HTMLDivElement>): (() => unknown) | null | undefined => {
    const { key } = e;
    const target = e.target as HTMLElement;
    const typing = target.tagName === 'INPUT';
    const inDiff = !!diffRef.current?.contains(target);
    const by = key === 'ArrowDown' || key === 'PageDown' || key === ']' ? 1 : -1;
    if ((e.altKey && (key === 'ArrowDown' || key === 'ArrowUp')) || (!typing && (key === ']' || key === '['))) return () => step(by);
    if ((isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey) && !e.altKey && !e.shiftKey && key.toLowerCase() === 'f')
      return () => {
        searchRef.current?.focus();
        searchRef.current?.select();
      };
    if (!typing && focused && (key === 'ContextMenu' || (e.shiftKey && key === 'F10'))) return () => setMore(true);
    if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return null;
    if (key === 'ArrowDown' || key === 'ArrowUp') {
      if (inDiff) return null;
      // From a folder: down to its first file, up to the one before that.
      return () => (at === null ? step(by) : step(by === 1 ? 0 : -1, ordered.findIndex((f) => f.path.startsWith(`${at}/`))));
    }
    if (key === 'PageDown' || key === 'PageUp') {
      const diff = diffRef.current;
      return inDiff || !diff ? null : () => diff.scrollBy({ top: by * diff.clientHeight * 0.9 });
    }
    if (typing) return null;
    return (target === listRef.current || target === e.currentTarget ? treeKey(key) : null) ?? LETTERS[key.toLowerCase()];
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    // A list that opens its files in a dialog leaves the keys to the page. A menu or a dialog over this one has its own.
    if (dialog || more || e.defaultPrevented || e.nativeEvent.isComposing || !e.currentTarget.contains(e.target as Node)) return;
    const action = keyAction(e);
    if (action) {
      e.preventDefault();
      action();
    }
    // In the diff the arrows scroll; the page behind must not take them for its own list.
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') e.stopPropagation();
  };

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
      id={`${uid}f-${encodeURIComponent(f.path)}`}
      data-file={f.path}
      role="treeitem"
      aria-level={depth + 1}
      aria-selected={(compact ? opened : focus) === f.path}
      className={`fx-file ${depth ? 'tn' : ''} ${(compact ? opened : focus) === f.path ? 'on' : ''}`}
      style={{ paddingLeft: 8 + depth * (compact ? 16 : 14) }}
      onClick={() => {
        show(f.path);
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
    foldersIn(n).forEach((c) => {
        const closed = isFolded(c.path);
        out.push(
          <div
            key={`d:${c.path}`}
            id={`${uid}d-${encodeURIComponent(c.path)}`}
            data-dir={c.path}
            role="treeitem"
            aria-level={depth + 1}
            aria-expanded={!closed}
            className={`fx-folder ${depth ? 'tn' : ''} ${at === c.path ? 'at' : ''}`}
            style={{ paddingLeft: 8 + depth * (compact ? 16 : 14) }}
            title={compact ? `${c.path} · ${c.files.length} file${c.files.length === 1 ? '' : 's'}` : undefined}
            onClick={() => toggleFolder(c.path)}
          >
            {compact ? (
              <>
                <span className={`rn-caret ${closed ? '' : 'open'}`} aria-hidden>›</span>
                <span className="row fx-dir" aria-hidden>
                  <Icon name="folder" size={14} />
                </span>
                <span className="ellipsis">{c.name}</span>
              </>
            ) : (
              <>
                <span className="fx-caret" aria-hidden>{closed ? '▸' : '▾'}</span>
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
    filesIn(n).forEach((f) => out.push(fileRow(f, depth, f.path.split('/').pop()!)));
    return out;
  };

  /** The row the arrow keys are on, for screen readers: a folder, or the picked file unless it is folded away. */
  let up = parent.get(focus ?? '');
  while (up !== undefined && !isFolded(up)) up = parent.get(up);
  const activeRow = at !== null ? `${uid}d-${encodeURIComponent(at)}` : focus && up === undefined ? `${uid}f-${encodeURIComponent(focus)}` : undefined;

  return (
    <div className={`fx ${compact ? 'fx-compact' : ''}`} tabIndex={dialog ? undefined : -1} onKeyDown={onKeyDown}>
      {compact ? (
        <div className="cdv-files-h">
          <strong>
            {files.length} file{files.length === 1 ? '' : 's'}
          </strong>
          <span className="fx-num add">+{files.reduce((n, f) => n + f.additions, 0)}</span>
          <span className="fx-num del">−{files.reduce((n, f) => n + f.deletions, 0)}</span>
          <span className="spacer" />
          <Segmented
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
          <IconButton ref={toggleRef} size="md" label={listHidden ? 'Show files (F)' : 'Hide files (F)'} onClick={() => setListHidden(!listHidden)}>
            <PaneIcon />
          </IconButton>
        )}
        {!listHidden && <Segmented
          label="View"
          value={(split || dialog) && view === 'stack' ? 'tree' : view}
          onChange={setView}
          options={(
            [
              { value: 'tree', label: <><Icon name="tree" size={14} /> Tree</>, title: 'Folders (T)' },
              { value: 'list', label: <><Icon name="list" size={14} /> Path</>, title: 'Flat list with full paths (T)' },
              { value: 'stack', label: <><Icon name="stack" size={14} /> All diffs</>, title: 'Every file diff stacked (classic view)' },
            ] as { value: View; label: ReactNode; title: string }[]
          ).filter((o) => !(split || dialog) || o.value !== 'stack')}
        />}
        <div className="fx-chips">
          {(Object.keys(STATUS) as Status[])
            .filter((s) => counts.get(s))
            .map((s) => (
              <button key={s} aria-pressed={only.has(s)} className={`fx-chip ${s} ${only.has(s) ? 'on' : ''}`} onClick={() => toggleStatus(s)} title={`Show only ${STATUS[s].label.toLowerCase()} files`}>
                {STATUS[s].letter} {counts.get(s)}
              </button>
            ))}
          {only.size > 0 && (
            <button className="fx-chip clear" title="Show all files" aria-label="Show all files" onClick={() => setOnly(new Set())}>
              <Icon name="close" size={14} />
            </button>
          )}
        </div>
        <SearchField ref={searchRef} className="fx-search" value={search} onChange={setSearch} placeholder="Search files & changes" title={`Search file names and changed lines (${shortcut('Ctrl', 'F')})`} />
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
            <div className="fx-list" ref={listRef} tabIndex={0} {...(shown.length > 0 && { role: 'tree', 'aria-label': 'Changed files', 'aria-activedescendant': dialog ? undefined : activeRow })}>
              {shown.length === 0 && <EmptyState small>No files match.</EmptyState>}
              {asTree ? folderRows(tree, 0) : shown.map((f) => fileRow(f, 0, f.path))}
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
          {!dialog && showing && (
            <div className="fx-diff">
              <div className="fx-diff-head">
                <span className={`fx-st ${showing.status}`}>{STATUS[showing.status].letter}</span>
                <span className="mono ellipsis grow" title={showing.oldPath ? `${showing.oldPath} → ${showing.path}` : showing.path}>
                  {showing.path.includes('/') && <span className="muted">{showing.path.slice(0, showing.path.lastIndexOf('/') + 1)}</span>}
                  <strong>{showing.path.split('/').pop()}</strong>
                  {showing.oldPath && <span className="muted"> ← {showing.oldPath.split('/').pop()}</span>}
                </span>
                {!showing.binary && (
                  <span className="small mono nowrap">
                    <span className="text-ok">+{showing.additions}</span> <span className="text-danger">−{showing.deletions}</span>
                  </span>
                )}
                <span className="row small mono muted nowrap">
                  <IconButton label="Previous file (↑)" disabled={ordered.length < 2} onClick={() => step(-1)}>
                    <Icon name="up" />
                  </IconButton>
                  {ordered.indexOf(showing) + 1}/{ordered.length}
                  <IconButton label="Next file (↓)" disabled={ordered.length < 2} onClick={() => step(1)}>
                    <Icon name="down" />
                  </IconButton>
                </span>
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
                        <MenuItem key={m} icon={ico} checked={diffMode === m} hint={diffMode === m ? undefined : 'S'} onClick={() => pickDiffMode(m)}>
                          {label}
                        </MenuItem>
                      ))}
                      <MenuSep />
                      {canOpen(showing) && (
                        <MenuItem icon={<Icon name="eye" />} hint="O" onClick={() => openAt(showing)}>
                          View whole file
                        </MenuItem>
                      )}
                      <MenuItem icon={<Icon name="copy" />} hint="C" onClick={() => copy(showing.path, 'File path')}>
                        Copy path
                      </MenuItem>
                      <MenuItem icon={<Icon name="folder" />} onClick={() => call('graph:reveal', { repoId, path: showing.path }).catch(showError)}>
                        Show in folder
                      </MenuItem>
                    </Menu>
                  )}
                </div>
              </div>
              <div className="fx-diff-body" ref={diffRef} role="region" aria-label={`Changes in ${showing.path}`} tabIndex={0}>
                {byPath.get(showing.path) ? <DiffViewer diff={byPath.get(showing.path)!} highlight={term} hideHeader forceMode={diffMode} blame={atCommit ? { repoId, oldRev: baseRev ?? null, newRev: atCommit } : undefined} /> : <EmptyState small>No textual changes.</EmptyState>}
              </div>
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
          <pre className="file-view" ref={takeFocus} tabIndex={0} role="region" aria-label={viewing.path}>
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
