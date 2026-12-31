import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { providerInfo } from '../../../shared/providers';
import { FilePeople } from './FilePeople';
import { isViewablePath } from './BinaryView';
import { CodeTree } from './CodeTree';
import type { CodeEntry, CodeInfo, CodeLastCommit, CodeSearchHit, FileAtCommit, FriendlyError, RepoStatus } from '../../../shared/types';
import { ErrorPanel } from '../../components/ErrorPanel';
import { relative } from '../../components/FileDiffList';
import { Markdown } from '../../components/Markdown';
import { Modal, Spinner } from '../../components/ui/Modal';
import { SwitchBranchDialog } from '../../dialogs/BranchDialogs';
import { CommitDialog } from '../../dialogs/CommitDialog';
import { ConfirmDialog } from '../../components/ui/ConfirmDialog';
import { PushDialog } from '../../dialogs/PushDialog';
import { JUMP_EVENT, takeJump } from '../../services/jump';
import { call, toFriendly } from '../../services/api';
import { useApp } from '../../state/AppState';
import { AboutPanel } from './AboutPanel';
import { ChangeIcon, type ChangeMark } from './ChangeIcon';
import { CodeEditor } from './CodeEditor';
import { FileView, formatBytes, resolveMdImage } from './FileView';
import { draftOf, keepDraft, type EditView } from './drafts';
import type { EditStart } from './textSpots';
import { prefGet, prefSet } from '../../services/repoPrefs';
import { Button } from '../../components/ui/Button';
import { Segmented } from '../../components/ui/Segmented';
import { SearchField } from '../../components/ui/SearchField';
import { EmptyState } from '../../components/ui/EmptyState';
import { Avatar } from '../../components/ui/Avatar';
import { Breadcrumb, type Crumb } from '../../components/ui/Breadcrumb';
import { Icon } from '../../components/ui/Icon';
import { MiddleText } from '../../components/ui/MiddleText';
import { Loading } from '../../components/ui/Loading';

type View =
  | { kind: 'tree' }
  | { kind: 'file'; path: string; line: number | null }
  | EditView
  | { kind: 'search' };

const README_RE = /^readme(\.(md|markdown|txt|rst))?$/i;
const parentOf = (p: string) => (p.includes('/') ? p.slice(0, p.lastIndexOf('/')) : '');
const baseName = (p: string) => p.slice(p.lastIndexOf('/') + 1);

/** Resolves a link inside a Markdown file relative to that file's folder. */
function resolveLink(fromDir: string, href: string): string {
  const clean = href.split('#')[0].split('?')[0];
  const parts = (clean.startsWith('/') ? clean.slice(1) : fromDir ? `${fromDir}/${clean}` : clean).split('/');
  const out: string[] = [];
  for (const s of parts) {
    if (!s || s === '.') continue;
    if (s === '..') out.pop();
    else out.push(decodeURIComponent(s));
  }
  return out.join('/');
}

function entryIcon(e: Pick<CodeEntry, 'type' | 'name'>): ReactNode {
  if (e.type === 'dir') return <Icon name="folder" />;
  if (e.type === 'submodule') return <Icon name="box" />;
  if (e.type === 'symlink') return <Icon name="link" />;
  if (README_RE.test(e.name)) return <Icon name="book" />;
  return <Icon name="file" />;
}

export function CodePage() {
  const { activeRepo, revision, bump, toast, showError, setRepoTab, refreshRepos } = useApp();
  const repoId = activeRepo!.id;
  const [ref, setRef] = useState<string | null>(null);
  const [info, setInfo] = useState<CodeInfo | null>(null);
  const [infoError, setInfoError] = useState<FriendlyError | null>(null);
  const [dir, setDir] = useState(() => parentOf(draftOf(repoId)?.path ?? ''));
  const [view, setView] = useState<View>(() => draftOf(repoId) ?? { kind: 'tree' });
  /** What to do once the user agrees to drop unsaved edits (null: not asking). */
  const [leaving, setLeaving] = useState<(() => void) | null>(null);
  const viewNow = useRef(view);
  viewNow.current = view;
  const leaveEdit = (go: () => void) => {
    const v = viewNow.current;
    if (v.kind === 'edit' && v.content !== v.original) setLeaving(() => go);
    else go();
  };
  useEffect(() => keepDraft(repoId, view.kind === 'edit' ? view : null), [repoId, view]);
  const [entries, setEntries] = useState<CodeEntry[] | null>(null);
  const [treeError, setTreeError] = useState<FriendlyError | null>(null);
  const [lastCommits, setLastCommits] = useState<Record<string, CodeLastCommit | null>>({});
  const [readme, setReadme] = useState<FileAtCommit | null>(null);
  const [file, setFile] = useState<FileAtCommit | null>(null);
  const [fileError, setFileError] = useState<FriendlyError | null>(null);
  const [status, setStatus] = useState<RepoStatus | null>(null);
  const [searchInput, setSearchInput] = useState('');
  const [search, setSearch] = useState<{ query: string; files: string[]; hits: CodeSearchHit[]; truncated: boolean } | null>(null);
  const [searching, setSearching] = useState(false);
  /** Repository details, in their own dialog. */
  const [aboutOpen, setAboutOpen] = useState(false);
  /** File whose people (who changed it) are shown. */
  const [people, setPeople] = useState<{ path: string; ref: string | null } | null>(null);
  const [dialog, setDialog] = useState<null | { kind: 'commit'; message: string } | { kind: 'push' } | { kind: 'switch'; target: string; remote: boolean } | { kind: 'delete'; path: string } | { kind: 'overwrite'; path: string; andCommit: boolean }>(null);
  const [saving, setSaving] = useState(false);
  // The explorer tree beside the content (shown unless hidden; remembered).
  const [treeOpen, setTreeOpen] = useState(() => {
    try {
      return prefGet('gb.code.tree') !== '0';
    } catch {
      return true;
    }
  });
  const showTree = (on: boolean) => {
    setTreeOpen(on);
    try {
      prefSet('gb.code.tree', on ? '1' : '0');
    } catch {
      // per-viewer convenience only
    }
  };
  const searchBox = useRef<HTMLInputElement>(null);
  // Remote: the files as committed on the chosen branch. Local: the working folder on disk, ignored files included.
  const [local, setLocalState] = useState(() => {
    try {
      return prefGet('gb.code.source') === 'local';
    } catch {
      return false;
    }
  });
  const setLocal = (on: boolean) => {
    if (on === local) return;
    leaveEdit(() => {
      setLocalState(on);
      setEntries(null);
      setReadme(null);
      setSearchInput('');
      if (view.kind === 'edit') setView({ kind: 'tree' });
      try {
        prefSet('gb.code.source', on ? 'local' : 'remote');
      } catch {
        // per-viewer convenience only
      }
    });
  };

  const viewRef = ref ?? info?.ref ?? null;
  const isCurrent = !!viewRef && viewRef === info?.current;
  /** The working copy is what is shown: the checked-out branch, or the folder on disk (Local). */
  const canWrite = isCurrent || local;
  const isGitHub = !!activeRepo?.github;
  const otherProvider = activeRepo?.provider && activeRepo.provider.id !== 'github' ? activeRepo.provider : null;

  // ---- data loading ----
  useEffect(() => {
    let cancelled = false;
    call('code:info', { repoId, ref: ref ?? undefined })
      .then((d) => {
        if (cancelled) return;
        setInfo(d);
        setInfoError(null);
      })
      .catch((err) => !cancelled && setInfoError(toFriendly(err)));
    return () => {
      cancelled = true;
    };
  }, [repoId, ref, revision]);

  useEffect(() => {
    call('git:status', { repoId })
      .then(setStatus)
      .catch(() => setStatus(null));
  }, [repoId, revision]);

  useEffect(() => {
    if (!viewRef || (!info?.lastCommit && !local)) {
      setEntries(info && !info.lastCommit && !local ? [] : null);
      return;
    }
    let cancelled = false;
    setTreeError(null);
    call('code:tree', { repoId, ref: viewRef, path: dir, local })
      .then((list) => {
        if (cancelled) return;
        setEntries(list);
        setLastCommits({});
        const paths = list.map((e) => e.path).slice(0, 200);
        // Local: last commits come from the checked-out branch (untracked and ignored files have none).
        const commitsRef = local ? (info?.current ?? viewRef) : viewRef;
        // Empty means still reading: a path without a commit, or a failed read, is null.
        const none = Object.fromEntries(paths.map((p) => [p, null]));
        if (paths.length && info?.lastCommit)
          void call('code:lastCommits', { repoId, ref: commitsRef, paths })
            .then((m) => !cancelled && setLastCommits({ ...none, ...m }))
            .catch(() => !cancelled && setLastCommits(none));
      })
      .catch((err) => {
        if (cancelled) return;
        setEntries([]);
        setTreeError(toFriendly(err));
      });
    return () => {
      cancelled = true;
    };
  }, [repoId, viewRef, dir, info?.lastCommit, revision, local]);

  /** Uncommitted state of the working copy (only meaningful when viewing the checked-out branch). */
  const changes = useMemo(() => {
    const m = new Map<string, ChangeMark>();
    if (!status || !canWrite) return m;
    for (const f of [...status.staged, ...status.unstaged, ...status.untracked]) {
      const kind: ChangeMark = f.kind === 'untracked' || f.kind === 'added' ? 'added' : f.kind === 'deleted' ? 'deleted' : f.kind === 'renamed' ? 'renamed' : 'modified';
      if (!m.has(f.path) || kind === 'deleted') m.set(f.path, kind);
    }
    return m;
  }, [status, canWrite]);

  const readingCommits = !!info?.lastCommit && !!entries?.length && Object.keys(lastCommits).length === 0;
  // New files in this folder that are not committed yet are listed too, marked "new".
  const shownEntries = useMemo(() => {
    if (!entries) return null;
    const list = [...entries];
    const prefix = dir ? `${dir}/` : '';
    const names = new Set(list.map((e) => e.name));
    for (const [p, k] of changes) {
      if (k !== 'added' || !p.startsWith(prefix)) continue;
      const rest = p.slice(prefix.length);
      const name = rest.split('/')[0];
      if (names.has(name)) continue;
      names.add(name);
      list.push({ name, path: prefix + name, type: rest.includes('/') ? 'dir' : 'file', size: null });
    }
    return list.sort((a, b) => Number(b.type === 'dir') - Number(a.type === 'dir') || a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }));
  }, [entries, changes, dir]);

  const markFor = (e: CodeEntry): ChangeMark | null => {
    if (e.type !== 'dir') return changes.get(e.path) ?? null;
    const prefix = `${e.path}/`;
    for (const p of changes.keys()) if (p.startsWith(prefix)) return 'modified';
    return null;
  };

  // README of the folder being shown.
  const readmeEntry = shownEntries?.find((e) => e.type === 'file' && README_RE.test(e.name)) ?? null;
  useEffect(() => {
    if (!readmeEntry || !viewRef) return setReadme(null);
    let cancelled = false;
    loadContent(readmeEntry.path)
      .then((f) => !cancelled && setReadme(f))
      .catch(() => !cancelled && setReadme(null));
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [readmeEntry?.path, viewRef, revision, local, changes.get(readmeEntry?.path ?? '')]);

  /** Committed content, or the working-copy version when the checked-out branch has uncommitted edits. */
  const loadContent = useCallback(
    async (path: string): Promise<FileAtCommit> => {
      if (local) {
        // Straight from disk ("WORKTREE": images and PDFs are read as bytes from the working copy too).
        if (isViewablePath(path)) return { path, hash: 'WORKTREE', content: '', binary: true, truncated: false };
        return { ...(await call('code:file', { repoId, ref: viewRef!, path, local: true })), hash: 'WORKTREE' };
      }
      const mark = changes.get(path);
      if (isCurrent && (mark === 'added' || mark === 'modified' || mark === 'renamed')) {
        // Images, PDFs and other binaries are read as bytes by the viewer, not as text.
        if (isViewablePath(path)) return { path, hash: 'WORKTREE', content: '', binary: true, truncated: false };
        const local = await call('gh:readLocalFile', { repoId, path });
        return { path, hash: 'WORKTREE', content: local.content, binary: false, truncated: local.truncated };
      }
      return call('code:file', { repoId, ref: viewRef!, path });
    },
    [changes, isCurrent, repoId, viewRef, local],
  );

  const filePath = view.kind === 'file' ? view.path : null;
  useEffect(() => {
    if (!filePath || !viewRef) return;
    let cancelled = false;
    setFileError(null);
    loadContent(filePath)
      .then((f) => !cancelled && setFile(f))
      .catch((err) => {
        if (cancelled) return;
        setFile(null);
        setFileError(toFriendly(err));
      });
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [filePath, viewRef, revision, local]);

  // ---- search ----
  useEffect(() => {
    const q = searchInput.trim();
    if (q.length < 2 || !viewRef) {
      setSearch(null);
      if (view.kind === 'search') setView({ kind: 'tree' });
      return;
    }
    const t = setTimeout(() => {
      setSearching(true);
      setView((v) => (v.kind === 'edit' ? v : { kind: 'search' }));
      call('code:search', { repoId, ref: viewRef, query: q, local })
        .then((r) => setSearch({ query: q, ...r }))
        .catch(showError)
        .finally(() => setSearching(false));
    }, 350);
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [searchInput, viewRef, repoId, local]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement).tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      if (e.key === 't' || e.key === '/') {
        e.preventDefault();
        searchBox.current?.focus();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  // ---- navigation ----
  const goDir = (d: string) =>
    leaveEdit(() => {
      setDir(d);
      setView({ kind: 'tree' });
    });
  const showFile = (path: string, line: number | null = null) => {
    setDir(parentOf(path));
    setFile((f) => (f?.path === path ? f : null));
    setView({ kind: 'file', path, line });
  };
  const openFile = (path: string, line: number | null = null) => leaveEdit(() => showFile(path, line));
  useEffect(() => {
    const take = () => {
      const j = takeJump('file', activeRepo!.id);
      if (!j) return;
      if (j.ref && j.ref !== 'HEAD') setRef(j.ref);
      openFile(j.path, j.line);
    };
    take();
    window.addEventListener(JUMP_EVENT, take);
    return () => window.removeEventListener(JUMP_EVENT, take);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeRepo?.id]);
  const changeRef = (r: string) => {
    leaveEdit(() => {
      setRef(r);
      setSearchInput('');
      setReadme(null);
      setEntries(null);
      if (view.kind !== 'file') setView({ kind: 'tree' });
    });
  };

  const onLink = (fromDir: string) => async (href: string) => {
    if (/^(https?:|mailto:)/i.test(href)) return void call('shell:openExternal', { url: href }).catch(showError);
    if (href.startsWith('#')) {
      document.getElementById(`md-${href.slice(1)}`)?.scrollIntoView({ behavior: 'smooth' });
      return;
    }
    const target = resolveLink(fromDir, href);
    if (!target) return goDir('');
    try {
      const list = await call('code:tree', { repoId, ref: viewRef!, path: parentOf(target), local });
      const hit = list.find((e) => e.path === target);
      if (hit?.type === 'dir') goDir(target);
      else if (hit) openFile(target);
      else toast(`${target} does not exist on ${viewRef}`);
    } catch {
      toast(`${target} does not exist on ${viewRef}`);
    }
  };

  // ---- editing ----
  /** An opened file that becomes the editor: until it is there, keys are collected here. */
  const opening = useRef<{ path: string; start: EditStart } | null>(null);
  useLayoutEffect(() => {
    if (view.kind === 'edit') opening.current = null;
  }, [view.kind]);
  const startEdit = async (path: string, start?: EditStart) => {
    if (start && opening.current?.path === path) return void opening.current.start.keys.push(...start.keys);
    const mine = (opening.current = start ? { path, start } : null);
    const done = () => {
      if (opening.current === mine) opening.current = null;
    };
    try {
      const local = await call('gh:readLocalFile', { repoId, path });
      const now = viewNow.current;
      if (start && !(now.kind === 'file' && now.path === path)) return done(); // another file was opened meanwhile
      if (local.truncated) {
        done();
        return toast('This file is larger than 1 MB — edit it in your editor instead.');
      }
      if (local.notUtf8) {
        done();
        return toast('This file is not UTF-8 text — edit it in your editor instead.', 'info');
      }
      const content = local.content.replace(/\r\n/g, '\n');
      setView({ kind: 'edit', path, create: false, original: content, content, start });
    } catch (err) {
      done();
      showError(err);
    }
  };
  const startCreate = () => leaveEdit(() => setView({ kind: 'edit', path: dir ? `${dir}/` : '', create: true, original: '', content: '' }));

  // Something else changed the file (a pull, another program) and nothing was typed here since: show the new text.
  const cleanPath = view.kind === 'edit' && !view.create && view.content === view.original ? view.path : null;
  useEffect(() => {
    if (!cleanPath) return;
    let cancelled = false;
    call('gh:readLocalFile', { repoId, path: cleanPath })
      .then(({ content, truncated }) => {
        if (cancelled || truncated) return;
        const now = content.replace(/\r\n/g, '\n');
        setView((v) => (v.kind === 'edit' && v.path === cleanPath && v.content === v.original && v.content !== now ? { ...v, original: now, content: now } : v));
      })
      // It is gone, such as after switching branches.
      .catch(() => !cancelled && showFile(cleanPath));
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [revision]);

  /**
   * Opens the commit dialog with the changes ready to go: the Code tab has no staging step, so files changed
   * outside it (or not yet staged) are staged first. A selection already staged elsewhere is kept as it is.
   */
  const startCommit = async (message: string, paths?: string[]) => {
    try {
      const st = await call('git:status', { repoId });
      const pending = [...st.unstaged, ...st.untracked].map((f) => f.path);
      const take = paths ? pending.filter((x) => paths.includes(x)) : st.staged.length ? [] : pending;
      const uniq = [...new Set(take)];
      if (uniq.length) {
        await call('git:stage', { repoId, paths: uniq });
        toast(`${uniq.length === 1 ? baseName(uniq[0]) : `${uniq.length} files`} ready to commit`);
      }
      if (!uniq.length && !st.staged.length) {
        toast(st.conflicted.length ? 'Resolve the conflicts first (Changes tab).' : 'Nothing to commit — the working copy is clean.');
        bump();
        return;
      }
      bump();
      setDialog({ kind: 'commit', message });
    } catch (err) {
      showError(err);
    }
  };

  /** `confirmed`: the file changed on disk meanwhile, and the user agreed to replace it. */
  const save = async (andCommit: boolean, confirmed?: true) => {
    if (view.kind !== 'edit') return;
    const path = view.path.trim().replace(/^\/+/, '');
    if (!path || path.endsWith('/')) return toast('Enter a file name.');
    setSaving(true);
    try {
      const replaced = await call('code:writeFile', { repoId, path, content: view.content, create: view.create, original: view.original, confirmed });
      if (replaced) toast(`Saved ${path}. Backup: ${replaced.backupDir}`, 'info');
      else toast(view.create ? `Created ${path}` : `Saved ${path}`);
      const message = `${view.create ? 'Create' : 'Update'} ${baseName(path)}`;
      // The editor stays open, with its undo history and anything typed while it was saving.
      const saved = view.content;
      setDir(parentOf(path));
      setView((v) => (v.kind === 'edit' ? { ...v, path, create: false, original: saved } : v));
      bump();
      if (andCommit) await startCommit(message, [path]);
    } catch (err) {
      if (toFriendly(err).code === 'file-changed') setDialog({ kind: 'overwrite', path, andCommit });
      else showError(err);
    } finally {
      setSaving(false);
    }
  };

  const cancelEdit = () => {
    leaveEdit(() => {
      if (view.kind === 'edit' && !view.create) showFile(view.path);
      else setView({ kind: 'tree' });
    });
  };


  // ---- rendering helpers ----
  const crumbs = (path: string, isFile: boolean) => {
    const parts = path.split('/');
    const mark = isFile && changes.get(path);
    const folders: Crumb[] = parts.map((label, i) => {
      const sub = parts.slice(0, i + 1).join('/');
      const last = i === parts.length - 1;
      return { label, title: sub, icon: last && mark ? <ChangeIcon mark={mark} /> : <Icon name={last && isFile ? 'file' : 'folder'} size={14} />, onClick: () => goDir(sub) };
    });
    return <Breadcrumb items={[{ label: activeRepo!.name, title: 'Repository root', icon: <Icon name="home" size={14} />, onClick: () => goDir('') }, ...folders]} />;
  };

  if (infoError && !info) {
    return (
      <div className="content">
        <ErrorPanel error={infoError} />
      </div>
    );
  }
  if (!info) {
    return (
      <div className="content">
        <Loading fill label="Reading the repository" />
      </div>
    );
  }

  const empty = !info.lastCommit;
  const isLocalBranch = !!viewRef && info.branches.includes(viewRef);
  const isRemoteBranch = !!viewRef && info.remoteBranches.includes(viewRef);

  return (
    <div className="content code-page">
      <div className={`code-main ${view.kind === 'file' || view.kind === 'edit' ? 'is-file' : ''}`}>
        {/* explorer toggle · search · Add file · ⓘ (repository details) — as wide as the file table below */}
        <div className="code-actions">
          {!treeOpen && viewRef && (
            <button className="ct-show" onClick={() => showTree(true)} title="Show the explorer">
              <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden>
                <rect x="1.75" y="2.25" width="12.5" height="11.5" rx="2.5" />
                <line x1="6" y1="2.5" x2="6" y2="13.5" />
              </svg>
            </button>
          )}
          <Segmented
            label="Files from"
            value={local}
            onChange={setLocal}
            options={[
              { value: false, label: 'Remote', title: `Files as committed on ${viewRef ?? 'this branch'}` },
              { value: true, label: 'Local', title: 'Your folder on disk: every file, ignored ones included' },
            ]}
          />
          <SearchField ref={searchBox} className="code-search" value={searchInput} onChange={setSearchInput} placeholder="Go to file or search code…">
            {!searchInput && <kbd title="Press t or / to search">t</kbd>}
          </SearchField>
          <button className="btn primary" disabled={!canWrite} onClick={startCreate} title={canWrite ? 'Create a new file in this folder' : `Switch to ${viewRef} to add files`}>
            <Icon name="plus" size={14} /> Add file
          </button>
          <button className="code-more" onClick={() => setAboutOpen(true)} title="About, releases, environments, people" aria-label="Repository details" aria-haspopup="dialog">
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden>
              <circle cx="8" cy="8" r="6.25" />
              <path d="M8 7.25v3.75M8 4.9v.1" />
            </svg>
          </button>
        </div>

        {/* Commit / push live in the Changes panel; here only the read-only browsing notice remains. */}
        {!canWrite && (
          <div className="branch-bar readonly slide-down">
            <span className="branch-bar-text">
              <Icon name="eye" size={14} /> Browsing <span className="branch-pill">{viewRef}</span> read-only. Your working copy is on <span className="branch-pill">{info.current ?? 'detached HEAD'}</span>.
            </span>
            <span className="spacer" />
            {(isLocalBranch || isRemoteBranch) && (
              <button className="btn sm" onClick={() => setDialog({ kind: 'switch', target: viewRef!, remote: !isLocalBranch })}>
                {isLocalBranch ? `Switch to ${viewRef}` : 'Check out locally'}
              </button>
            )}
            {info.current && (
              <button className="btn sm ghost" onClick={() => changeRef(info.current!)}>
                Back to {info.current}
              </button>
            )}
          </div>
        )}

        {/* body: scrolls on its own (a file's code scrolls inside the viewer) */}
        <div className={`code-explore ${treeOpen && viewRef ? 'with-tree' : ''}`}>
        {treeOpen && viewRef && (
          <CodeTree
            repoId={repoId}
            viewRef={viewRef}
            local={local}
            revision={revision}
            activePath={view.kind === 'file' || view.kind === 'edit' ? view.path : null}
            changes={changes}
            onOpen={(p) => openFile(p)}
            onDir={(d) => view.kind === 'tree' && goDir(d)}
            onHide={() => showTree(false)}
          />
        )}
        <div className="code-body">
        {view.kind === 'search' ? (
          <div className="card code-card fade-in">
            <div className="row mb">
              <h3 className="grow" style={{ margin: 0 }}>
                {searching ? 'Searching…' : search ? `Results for “${search.query}” on ${viewRef}` : 'Search'}
              </h3>
              {searching && <Spinner />}
            </div>
            {search && (
              <>
                {search.files.length > 0 && (
                  <>
                    <h4>Files ({search.files.length})</h4>
                    <div className="result-files">
                      {search.files.map((f) => (
                        <div key={f} className="result-file" onClick={() => openFile(f)}>
                          <Icon name="file" size={14} /> <span className="mono">{f}</span>
                        </div>
                      ))}
                    </div>
                  </>
                )}
                <h4 className="mt">
                  Code ({search.hits.length}
                  {search.truncated ? '+' : ''})
                </h4>
                {search.hits.length === 0 && <div className="small muted">No text matches.</div>}
                {Object.entries(
                  search.hits.reduce<Record<string, CodeSearchHit[]>>((acc, h) => {
                    (acc[h.path] ??= []).push(h);
                    return acc;
                  }, {}),
                ).map(([path, hits]) => (
                  <div key={path} className="hit-group">
                    <div className="hit-path" onClick={() => openFile(path)}>
                      <Icon name="file" size={14} /> <span className="mono">{path}</span> <span className="badge">{hits.length}</span>
                    </div>
                    {hits.slice(0, 8).map((h, i) => (
                      <div key={i} className="hit-line" onClick={() => openFile(path, h.line)}>
                        <span className="ln">{h.line}</span>
                        <span className="mono">{highlightTerm(h.text, search.query)}</span>
                      </div>
                    ))}
                    {hits.length > 8 && <div className="small muted hit-more">+ {hits.length - 8} more in this file</div>}
                  </div>
                ))}
                {search.truncated && <div className="small muted mt">Showing the first 500 matches — refine your search to see more.</div>}
              </>
            )}
          </div>
        ) : view.kind === 'edit' ? (
          <div className="fade-in code-file">
            <div className="row mb code-file-head">
              {view.create ? (
                <div className="row grow code-new-path">
                  <Breadcrumb items={[{ label: activeRepo!.name, title: 'Repository root', icon: <Icon name="home" size={14} /> }]} />
                  <input autoFocus value={view.path} onChange={(e) => setView({ ...view, path: e.target.value })} placeholder="folder/name-your-file.md" spellCheck={false} className="mono" />
                </div>
              ) : (
                crumbs(view.path, true)
              )}
            </div>
            <CodeEditor
              path={view.path || 'untitled'}
              value={view.content}
              dirty={view.content !== view.original}
              start={view.start}
              onChange={(content) => setView((v) => (v.kind === 'edit' ? { ...v, content } : v))}
              onSave={() => void save(false)}
              actions={
                <>
                  <button className="btn sm cancel" onClick={cancelEdit} disabled={saving}>
                    {view.create || view.content !== view.original ? 'Cancel' : 'Done'}
                  </button>
                  <button className="btn sm" onClick={() => void save(false)} disabled={saving || (!view.create && view.content === view.original)} title={entries?.find((e) => e.path === view.path)?.ignored ? 'Save to disk (ignored by .gitignore: never staged) (Ctrl+S)' : 'Save to your working copy and stage it (Ctrl+S)'}>
                    Save
                  </button>
                  {!entries?.find((e) => e.path === view.path)?.ignored && (
                    <Button variant="main" size="sm" busy={saving} onClick={() => void save(true)} disabled={!view.create && view.content === view.original}>
                      Save & commit…
                    </Button>
                  )}
                </>
              }
            />
          </div>
        ) : view.kind === 'file' ? (
          <div className="fade-in code-file">
            <div className="row mb code-file-head">
              {crumbs(view.path, true)}
            </div>
            {fileError && <ErrorPanel error={fileError} />}
            {!file && !fileError && <Loading />}
            {file && file.path === view.path && (
              <>
                <FileView
                  file={file}
                  blame={file.hash === 'WORKTREE' ? undefined : { repoId, rev: viewRef! }}
                  source={{ repoId, ref: file.hash === 'WORKTREE' ? null : viewRef! }}
                  line={view.line}
                  term={search?.query ?? ''}
                  onLink={onLink(parentOf(file.path))}
                  onEdit={canWrite && !file.binary && !file.truncated && !isViewablePath(file.path) && changes.get(file.path) !== 'deleted' ? (start) => void startEdit(file.path, start) : undefined}
                  toolbar={
                    <button className="btn sm" disabled={!canWrite || file.binary || isViewablePath(file.path) || changes.get(file.path) === 'deleted'} title={isCurrent ? 'Edit this file' : `Switch to ${viewRef} to edit`} onClick={() => void startEdit(file.path)}>
                      <Icon name="edit" size={14} /> Edit
                    </button>
                  }
                  menu={[
                    { icon: <Icon name="users" />, label: 'People who changed it', run: () => setPeople({ path: file.path, ref: file.hash === 'WORKTREE' ? null : viewRef! }) },
                    !file.binary && !isViewablePath(file.path) && {
                      icon: <Icon name="copy" />,
                      label: 'Copy contents',
                      run: () => void navigator.clipboard.writeText(file.content).then(() => toast('File contents copied'), showError),
                    },
                    { icon: <Icon name="copy" />, label: 'Copy path', run: () => void call('app:copyText', { text: file.path }).then(() => toast('Path copied'), showError) },
                    {
                      icon: <Icon name="trash" />,
                      label: 'Delete file',
                      danger: true,
                      disabled: !canWrite || changes.get(file.path) === 'deleted',
                      title: isCurrent ? undefined : `Switch to ${viewRef} to delete files`,
                      run: () => setDialog({ kind: 'delete', path: file.path }),
                    },
                  ]}
                />
              </>
            )}
          </div>
        ) : (
          <div className="fade-in">
            {dir && <div className="mb code-file-head">{crumbs(dir, false)}</div>}
            <div className="card code-card flush-card">
              {info.lastCommit && (
                <div className="last-commit">
                  <Avatar name={info.lastCommit.author} size={28} />
                  <strong className="ellipsis" title={info.lastCommit.author}>{info.lastCommit.author}</strong>
                  <span className="grow ellipsis muted" title={info.lastCommit.subject}>
                    {info.lastCommit.subject}
                  </span>
                  <span className="mono small muted">{info.lastCommit.hash.slice(0, 7)}</span>
                  <span className="small muted nowrap">· {relative(info.lastCommit.date)}</span>
                  <button className="btn sm ghost" onClick={() => setRepoTab('graph')} title="Open Git history">
                    <Icon name="history" size={14} /> <strong>{info.commitCount.toLocaleString()}</strong> commits
                  </button>
                </div>
              )}
              {treeError && (
                <div style={{ padding: 12 }}>
                  <ErrorPanel error={treeError} />
                </div>
              )}
              {empty ? (
                <EmptyState
                  icon={<Icon name="file" />}
                  action={
                    <Button variant="main" disabled={!canWrite} onClick={() => setView({ kind: 'edit', path: 'README.md', create: true, original: '', content: `# ${activeRepo!.name}\n\n` })}>
                      <Icon name="plus" size={14} /> Add a README
                    </Button>
                  }
                >
                  This repository is empty.
                </EmptyState>
              ) : !shownEntries ? (
                <Loading />
              ) : (
                <div className="file-table">
                  {dir && (
                    <div className="file-tr" onClick={() => goDir(parentOf(dir))}>
                      <span className="fi"><Icon name="folder" size={14} /></span>
                      <a className="fname">..</a>
                    </div>
                  )}
                  {shownEntries.map((e, idx) => {
                    const lc = lastCommits[e.path];
                    const mark = markFor(e);
                    return (
                      <div
                        key={e.path}
                        className={`file-tr ${mark === 'deleted' ? 'is-deleted' : ''} ${e.ignored ? 'is-ignored' : ''}`}
                        style={{ animationDelay: `${Math.min(idx, 20) * 12}ms` }}
                        onClick={() => (e.type === 'dir' ? goDir(e.path) : e.type === 'file' || e.type === 'symlink' ? openFile(e.path) : undefined)}
                      >
                        <span className="fi">
                          {mark && !e.ignored && e.type !== 'dir' ? <ChangeIcon mark={mark} /> : entryIcon(e)}
                          {mark && !e.ignored && e.type === 'dir' && <span className="ct-dot" role="img" aria-label="Contains changes" title="Contains changes" />}
                        </span>
                        <span className="fname">
                          <a title={e.ignored ? `${e.name}: ignored by .gitignore, never committed` : e.name}>
                            <MiddleText text={e.name} />
                          </a>
                          {e.ignored && <span className="sr-only">ignored</span>}
                        </span>
                        <span className="fmsg ellipsis muted" title={lc?.subject}>
                          {idx === 0 && readingCommits ? <Spinner /> : lc?.subject}
                        </span>
                        <span className="fsize small muted">{e.type === 'file' ? formatBytes(e.size) : ''}</span>
                        <span className="fdate small muted">{lc ? relative(lc.date) : ''}</span>
                      </div>
                    );
                  })}
                  {shownEntries.length === 0 && !treeError && <EmptyState small>This folder is empty.</EmptyState>}
                </div>
              )}
            </div>

            {readme && readmeEntry && readme.path === readmeEntry.path && (
              <div className="card code-card readme-card fade-in">
                <div className="readme-head">
                  <span><Icon name="book" size={14} /></span>
                  <strong className="grow">{readme.path}</strong>
                  {canWrite && (
                    <button className="btn sm ghost" onClick={() => void startEdit(readme.path)} title="Edit README">
                      <Icon name="edit" size={14} />
                    </button>
                  )}
                </div>
                <div className="readme-body">
                  {/\.(md|markdown)$/i.test(readme.path) ? <Markdown source={readme.content} onLink={onLink(parentOf(readme.path))} image={(src) => resolveMdImage(src, readme.path, { repoId, ref: readme.hash === 'WORKTREE' ? null : viewRef })} /> : <pre>{readme.content}</pre>}
                </div>
              </div>
            )}
          </div>
        )}
        </div>
        </div>
      </div>

      {aboutOpen && (
        <Modal title="Repository details" size="sm" onClose={() => setAboutOpen(false)}>
          <AboutPanel repoId={repoId} info={info} isGitHub={isGitHub} providerName={otherProvider ? providerInfo(otherProvider.id).name : null} />
        </Modal>
      )}

      {dialog?.kind === 'commit' && (
        <CommitDialog
          repoId={repoId}
          mode="commit"
          initialMessage={dialog.message}
          onClose={() => setDialog(null)}
          onDone={(c) => {
            setDialog(null);
            bump();
            if (c) toast(`Committed ${c.shortHash ?? ''} — push it when you are ready`);
          }}
        />
      )}
      {dialog?.kind === 'push' && (
        <PushDialog
          repoId={repoId}
          onClose={() => setDialog(null)}
          onDone={() => {
            setDialog(null);
            bump();
          }}
          onRequestPull={() => setDialog(null)}
        />
      )}
      {dialog?.kind === 'switch' && (
        <SwitchBranchDialog
          repoId={repoId}
          target={dialog.target}
          kind={dialog.remote ? 'remote' : 'local'}
          onClose={() => setDialog(null)}
          onDone={() => {
            setDialog(null);
            setRef(null);
            bump();
            void refreshRepos();
          }}
        />
      )}
      {people && <FilePeople repoId={repoId} gitRef={people.ref} path={people.path} onClose={() => setPeople(null)} />}
      {leaving && (
        <ConfirmDialog
          title="Discard edits"
          danger
          impact="Your unsaved edits to this file are lost."
          confirmLabel="Discard edits"
          onCancel={() => setLeaving(null)}
          onConfirm={() => {
            setLeaving(null);
            leaving();
          }}
        />
      )}
      {dialog?.kind === 'overwrite' && (
        <ConfirmDialog
          title="Overwrite File"
          danger
          explanation={
            <>
              <code>{dialog.path}</code> changed on disk while you edited it.
            </>
          }
          impact="That change is replaced. A backup copy is saved in the app's data folder first."
          confirmLabel="Overwrite"
          onCancel={() => setDialog(null)}
          onConfirm={() => {
            setDialog(null);
            void save(dialog.andCommit, true);
          }}
        />
      )}
      {dialog?.kind === 'delete' && (
        <ConfirmDialog
          title="Delete File"
          danger
          explanation={
            <>
              Deletes <code>{dialog.path}</code> from your working copy on <strong>{info.current}</strong> and stages the deletion.
            </>
          }
          impact="A backup copy is saved in the app's data folder first."
          confirmLabel="Delete file"
          working={`Deleting ${baseName(dialog.path)}`}
          onCancel={() => setDialog(null)}
          onConfirm={async () => {
            const path = dialog.path;
            try {
              const { backupDir } = await call('code:deleteFile', { repoId, path, confirmed: true });
              toast(`Deleted ${path}. Backup: ${backupDir}`, 'info');
              setDialog(null);
              goDir(parentOf(path));
              // A file that was never committed leaves nothing to commit.
              const { staged } = await call('git:status', { repoId });
              if (staged.some((f) => f.path === path)) await startCommit(`Delete ${baseName(path)}`, [path]);
              bump();
            } catch (err) {
              setDialog(null);
              showError(err);
            }
          }}
        />
      )}
    </div>
  );
}

function highlightTerm(text: string, term: string) {
  const i = text.toLowerCase().indexOf(term.toLowerCase());
  if (i === -1) return text;
  return (
    <>
      {text.slice(0, i)}
      <mark>{text.slice(i, i + term.length)}</mark>
      {text.slice(i + term.length)}
    </>
  );
}
