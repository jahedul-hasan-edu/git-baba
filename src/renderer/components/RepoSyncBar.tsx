import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import type { BranchInfo, RepoStatus, StashEntry } from '../../shared/types';
import { setSettingsSection } from '../services/settingsNav';
import { SwitchBranchDialog } from '../dialogs/BranchDialogs';
import { DropStashDialog } from '../dialogs/DropStashDialog';
import { call } from '../services/api';
import { useApp } from '../state/AppState';
import { isPublished } from '../../shared/publish';
import { requestRailAction, type RailAction } from '../services/railActions';
import { BranchPickerPanel, toPickerItems } from './BranchPicker';
import { relTime } from './github/common';
import { requestNewBranch } from '../pages/changes/CleanSlate';
import { requestQuickMerge } from '../services/quickMerge';
import { requestAddWorktree, useNavMode } from '../services/navMode';
import type { WorktreeInfo } from '../../shared/types';
import { readBranches, readWorktrees } from '../services/repoLists';
import { prefGet, prefSet } from '../services/repoPrefs';
import { useMenuFrom } from './menuFit';
import { useTopLayer } from './ui/useTopLayer';
import { LoadError } from './ui/LoadError';
import { Loading } from './ui/Loading';
import { Menu, MenuAction, MenuActions, MenuItem } from './ui/Menu';
import { EmptyState } from './ui/EmptyState';
import { Icon } from './ui/Icon';

/** Opens the branch picker in the repository bar. */
export const OPEN_BRANCH_PICKER = 'gb:open-branch-picker';
export const requestBranchPicker = () => window.dispatchEvent(new Event(OPEN_BRANCH_PICKER));

function DownIcon() {
  return (
    <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <path d="M12 4v12M6.5 10.5 12 16l5.5-5.5M5 20h14" />
    </svg>
  );
}

function ShieldIcon() {
  return (
    <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <path d="M12 3 5 6v5c0 4.5 3 8.3 7 10 4-1.7 7-5.5 7-10V6l-7-3Z" />
    </svg>
  );
}

type PullMode = 'direct' | 'review';
const PULL_MODE_KEY = 'gb.pullMode';
const readPullMode = (): PullMode => {
  try {
    return prefGet(PULL_MODE_KEY) === 'review' ? 'review' : 'direct';
  } catch {
    return 'direct';
  }
};

const REMOTE_CHECK_MS = 3 * 60 * 1000;

interface Props {
  repoId: string;
  isGitHub: boolean;
  /** False for a repository without any remote (e.g. just created locally): there is nowhere to sync with. */
  hasRemote: boolean;
  status: RepoStatus | null;
  loading: boolean;
  inOperation: boolean;
  disabled: boolean;
  onRefresh: () => void;
  onFetch: () => void;
  /** Direct pull: fetch and update the branch in one step. */
  onPull: () => void;
  /** Pull with the review step (fetch, scan, review, then update). */
  onPullReview: () => void;
  onPush: () => void;
}

/**
 * Branch picker, ahead/behind indicator and the sync controls of a repository: one Fetch/Pull button that
 * turns into "Pull ↓N" when there is something to bring in (counted locally and, for GitHub repositories,
 * checked against the remote in the background), and a Push button that shows what is waiting to go out.
 */
export function RepoSyncBar({ repoId, isGitHub, hasRemote, status: st, loading, inOperation, disabled, onRefresh, onFetch, onPull, onPullReview, onPush }: Props) {
  const { revision, repoTab, setRepoTab, bump, refreshRepos, selectRepo, showError } = useApp();
  const [incoming, setIncoming] = useState<number | null>(null);
  const [lastCheck, setLastCheck] = useState<Date | null>(null);
  const [checkFailed, setCheckFailed] = useState(false);
  const [branchOpen, setBranchOpen] = useState(false);
  const [syncMenu, setSyncMenu] = useState(false);
  const [, setPullMode] = useState<PullMode>(readPullMode);
  const choosePull = (m: PullMode) => {
    setPullMode(m);
    try {
      prefSet(PULL_MODE_KEY, m);
    } catch {
      /* not remembered */
    }
  };
  /** All branches and worktrees, whatever the mode: the mode only picks from them, so changing it needs no new read and never shows the other mode's branches. */
  const [lists, setLists] = useState<{ branches: BranchInfo[]; worktrees: WorktreeInfo[] } | null>(null);
  const [listsError, setListsError] = useState<unknown>(null);
  const listsSeq = useRef(0);
  const loadLists = useCallback(async () => {
    const seq = ++listsSeq.current;
    setListsError(null);
    try {
      const [branches, worktrees] = await Promise.all([readBranches(repoId), readWorktrees(repoId).catch(() => [] as WorktreeInfo[])]);
      if (seq === listsSeq.current) setLists({ branches, worktrees });
    } catch (err) {
      if (seq === listsSeq.current) setListsError(err);
    }
  }, [repoId]);
  const navMode = useNavMode();
  const wtMode = navMode === 'worktree' || !!lists?.worktrees.some((w) => w.current && !w.main);
  /** Worktree mode: only branches a worktree holds (the main folder included); Branch mode: every other branch. Local and remote alike. */
  const items = useMemo(() => {
    if (!lists) return [];
    const held = new Set(lists.worktrees.map((w) => w.branch).filter((b): b is string => !!b));
    const short = (b: BranchInfo) => (b.remote ? b.name.split('/').slice(1).join('/') : b.name);
    return toPickerItems(lists.branches.filter((b) => held.has(short(b)) === wtMode));
  }, [lists, wtMode]);
  /** The dropdown shows branches, or the stash list behind the Stash button. */
  const [view, setView] = useState<'branches' | 'stashes'>('branches');
  const [stashes, setStashes] = useState<StashEntry[] | null>(null);
  const loadStashes = () =>
    call('git:stashList', { repoId })
      .then(setStashes)
      .catch(() => setStashes([]));
  const [dropping, setDropping] = useState<StashEntry | null>(null);
  const [switching, setSwitching] = useState<{ target: string; kind: 'local' | 'remote' } | null>(null);
  const branchRef = useRef<HTMLDivElement>(null);
  const branchPop = useRef<HTMLDivElement>(null);
  const syncRef = useRef<HTMLDivElement>(null);
  useTopLayer(branchOpen, useCallback(() => setBranchOpen(false), []), [branchRef, branchPop]);
  useTopLayer(syncMenu, useCallback(() => setSyncMenu(false), []), syncRef);

  // Background, read-only check for commits on the remote that have not been fetched yet.
  const checkRemote = useCallback(async () => {
    if (!isGitHub || disabled) return;
    try {
      const r = await call('gh:remoteAhead', { repoId });
      setIncoming(r.incoming);
      setLastCheck(new Date());
      setCheckFailed(false);
    } catch {
      setIncoming(null);
      setCheckFailed(true);
    }
  }, [repoId, isGitHub, disabled]);

  useEffect(() => {
    setIncoming(null);
  }, [repoId]);

  // Ctrl+B opens the branch picker (also on request: the empty Changes panel's "Switch branch");
  // Ctrl+Shift+N starts a new branch from here; Ctrl+Shift+O opens the repository in VS Code.
  useEffect(() => {
    const open = () => !disabled && setBranchOpen(true);
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
      const t = e.target as HTMLElement | null;
      if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable)) return;
      const k = e.key.toLowerCase();
      if (!e.shiftKey && k === 'b') {
        e.preventDefault();
        if (!disabled) setBranchOpen((o) => !o);
      } else if (e.shiftKey && k === 'n') {
        e.preventDefault();
        if (repoTab !== 'changes') setRepoTab('changes');
        requestNewBranch(st?.branch ?? undefined);
      } else if (e.shiftKey && k === 'o') {
        e.preventDefault();
        void call('repo:openInEditor', { repoId }).catch(showError);
      }
    };
    window.addEventListener(OPEN_BRANCH_PICKER, open);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener(OPEN_BRANCH_PICKER, open);
      window.removeEventListener('keydown', onKey);
    };
  }, [disabled, repoId, repoTab, setRepoTab, st?.branch, showError]);

  // Re-render now and then so "fetched 3 minutes ago" stays current.
  const [, setTick] = useState(0);
  useEffect(() => {
    const t = window.setInterval(() => setTick((n) => n + 1), 30_000);
    return () => window.clearInterval(t);
  }, []);

  useEffect(() => {
    void checkRemote();
    const t = window.setInterval(() => void checkRemote(), REMOTE_CHECK_MS);
    const onFocus = () => void checkRemote();
    window.addEventListener('focus', onFocus);
    return () => {
      window.clearInterval(t);
      window.removeEventListener('focus', onFocus);
    };
  }, [checkRemote, revision]);

  // Read before the dropdown is opened, and again after every change, so it opens with the current branches.
  useEffect(() => {
    if (!disabled) void loadLists();
  }, [disabled, loadLists, revision]);

  // Opening it reads them once more behind the list on show: a branch can also change outside the app.
  useEffect(() => {
    if (!branchOpen) return;
    setView('branches');
    void loadLists();
    void loadStashes();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [branchOpen, loadLists]);

  const branch = st?.branch ?? (st?.detached ? 'detached HEAD' : '—');
  const ahead = st?.ahead ?? 0;
  const behind = (st?.behind ?? 0) + (incoming ?? 0);
  const hasUpstream = isPublished(st);
  const canSync = !disabled && !inOperation;
  const canPush = canSync && !!st?.branch && !!st.headOid && (!hasUpstream || ahead > 0);

  const localNames = new Set(items.filter((b) => !b.remote).map((b) => b.name));

  const dirty = st ? st.staged.length + st.unstaged.length + st.untracked.length : 0;
  /** New Branch and Stash live in the branch rail of the Changes tab: open them there. */
  const rail = (a: RailAction) => {
    setBranchOpen(false);
    if (repoTab !== 'changes') setRepoTab('changes');
    requestRailAction(a);
  };

  const pickBranch = (target: string, kind: 'local' | 'remote') => {
    setBranchOpen(false);
    setSwitching({ target, kind });
  };

  const syncTitle = st?.upstreamGone
    ? `${st.upstream} does not exist on the remote (empty repository, or deleted there). Publish to create it.`
    : !hasUpstream && st?.upstream
    ? `${st.branch} tracks ${st.upstream}. Publish creates ${st.branch} on the remote (it never updates ${st.upstream}).`
    : !hasUpstream
    ? 'This branch is not published yet'
    : `${ahead} commit(s) to push · ${st?.behind ?? 0} fetched commit(s) to pull${incoming ? ` · ${incoming} new on the remote (not fetched yet)` : ''}${lastCheck ? `\nRemote checked ${lastCheck.toLocaleTimeString()}` : ''}${checkFailed ? '\nThe last check of the remote failed' : ''}`;

  const slash = branch.lastIndexOf('/');
  const branchPre = st?.branch && slash > 0 ? branch.slice(0, slash) : st?.detached ? 'detached' : 'branch';
  const branchLeaf = slash > 0 ? branch.slice(slash + 1) : branch;
  const fetchedText = !hasRemote ? 'no remote' : st?.lastFetchAt ? `fetched ${relTime(st.lastFetchAt)}` : 'never fetched';

  return (
    <>
      <span className="ab-sep" aria-hidden>
        /
      </span>

      <div className="ab-branch-wrap">
      {/* Branch capsule: icon tile · namespace over branch name · ahead/behind · chevron */}
      <div className="pop-anchor" ref={branchRef}>
        <button className={`ab-cap ab-branch ${branchOpen ? 'on' : ''}`} onClick={() => setBranchOpen((o) => !o)} disabled={disabled} title={`${branch}\n${syncTitle}\nSwitch branch`}>
          <span className="ab-tile branch" aria-hidden>
            <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
              <circle cx="6" cy="5" r="2.2" />
              <circle cx="6" cy="19" r="2.2" />
              <circle cx="18" cy="7" r="2.2" />
              <path d="M6 7.2v9.6M18 9.2c0 5-6 4-12 7.6" />
            </svg>
          </span>
          <span className="ab-text">
            <span className="ab-pre">{branchPre}</span>
            <span className="ab-name">{branchLeaf}</span>
          </span>
          {st?.branch && hasRemote && !hasUpstream && <span className="ab-count warn">not published</span>}
          {st?.branch && hasUpstream && ahead > 0 && <span className="ab-count out">↑{ahead}</span>}
          {st?.branch && hasUpstream && behind > 0 && <span className="ab-count in">↓{behind}</span>}
          <span className="ab-chev" aria-hidden>
            <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
              <path d="M2.5 3.8 5 6.3l2.5-2.5" />
            </svg>
          </span>
        </button>
        {branchOpen && (
        <BranchPop box={branchPop} from={branchRef}>
        {view === 'stashes' ? (
          <StashPanel
            repoId={repoId}
            stashes={stashes ?? []}
            dirty={dirty}
            onBack={() => setView('branches')}
            onStash={() => rail('stash')}
            onDrop={setDropping}
            onChanged={() => {
              bump();
              void loadStashes();
            }}
          />
        ) : (
          <BranchPickerPanel
            className="hb-pop pop-in"
            value={st?.branch ?? ''}
            items={items}
            problem={listsError ? <LoadError what="the branches" error={listsError} onRetry={() => void loadLists()} /> : !lists && <Loading size="sm" label="Reading the branches" />}
            recentKey="header-switch"
            hideSubject
            tree
            onRowContextMenu={(it, e) => {
              // The dropdown stays open behind the menu.
              if (repoTab !== 'changes') setRepoTab('changes');
              requestRailAction({ kind: 'branch-menu', name: it.name, x: e.clientX, y: e.clientY });
            }}
            onClose={() => setBranchOpen(false)}
            onPick={(it) => {
              if (it.current) return setBranchOpen(false);
              // A branch another worktree holds: open that worktree instead of checking it out here.
              const name = it.remote ? it.name.split('/').slice(1).join('/') : it.name;
              const wt = lists?.worktrees.find((w) => w.branch === name && !w.current);
              if (wt) {
                setBranchOpen(false);
                return void call('git:worktreeOpen', { repoId, path: wt.path })
                  .then(async (s) => (await refreshRepos(), selectRepo(s.id)))
                  .catch(showError);
              }
              if (!it.remote) return pickBranch(it.name, 'local');
              // A remote branch that already has a local copy: switch to the local one.
              const short = it.name.split('/').slice(1).join('/');
              if (localNames.has(short)) pickBranch(short, 'local');
              else pickBranch(it.name, 'remote');
            }}
            footer={
              <MenuActions>
                {wtMode ? (
                  <MenuAction
                    icon="plus"
                    onClick={() => {
                      setBranchOpen(false);
                      requestAddWorktree();
                    }}
                    title="Add a worktree"
                  >
                    Create worktree
                  </MenuAction>
                ) : (
                  <MenuAction icon="plus" onClick={() => rail('new-branch')} title="New branch from here">
                    Create branch
                  </MenuAction>
                )}
                <MenuAction
                  icon="merge"
                  onClick={() => {
                    setBranchOpen(false);
                    requestQuickMerge({ source: st?.branch ?? undefined });
                  }}
                  title="Merge this branch into another — or open a pull request"
                >
                  Merge
                </MenuAction>
                <MenuAction
                  icon="box"
                  disabled={dirty === 0 && !stashes?.length}
                  onClick={() => (stashes?.length ? setView('stashes') : rail('stash'))}
                  title={stashes?.length ? 'Your stashes' : dirty ? 'Shelve your uncommitted changes' : 'Nothing to stash'}
                >
                  Stash{stashes?.length ? <span className="hb-n">{stashes.length}</span> : null}
                </MenuAction>
              </MenuActions>
            }
          />
        )}
        </BranchPop>
        )}
      </div>

      </div>

      {/* Fetch · Pull · Push: floating round icon buttons, centred */}
      <div className="ab-orbs">
      <button className="ab-orb" onClick={onFetch} disabled={disabled || !hasRemote} title={!hasRemote ? 'No remote to fetch from yet' : `Fetch from the remote (your files are not changed)
${fetchedText}`}>
        <span className="ab-orb-c">
          <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
            <path d="M20 12a8 8 0 1 1-2.3-5.6M20 4v5h-5" />
          </svg>
        </span>
        <span className="ab-orb-l">Fetch</span>
      </button>

      {/* Pull: the circle runs the default; its caret picks Pull / Pull with review (the pick becomes the default) */}
      <div className="ab-orb-anchor" ref={syncRef}>
        <button
          className={`ab-orb ${syncMenu ? 'on' : ''} ${behind > 0 ? 'attention' : ''}`}
          onClick={() => setSyncMenu((o) => !o)}
          aria-haspopup="menu"
          aria-expanded={syncMenu}
          disabled={!canSync || !hasRemote}
          title={!hasRemote ? 'No remote to pull from yet' : `Pull or pull with review
${syncTitle}
${fetchedText}`}
        >
          <span className="ab-orb-c">
            <DownIcon />
            {behind > 0 && <span className="ab-orb-n">{behind}</span>}
            {incoming ? <span className="pulse-dot" title="New commits on the remote" /> : null}
          </span>
          <span className="ab-orb-l">Pull</span>
        </button>
        {syncMenu && (
          <Menu className="ab-pull-menu" label="Pull" onClick={() => setSyncMenu(false)}>
            {(
              [
                ['direct', 'Pull', 'Update your branch now', <DownIcon key="d" />, onPull],
                ['review', 'Pull with review', 'Review incoming changes first', <ShieldIcon key="r" />, onPullReview],
              ] as const
            ).map(([mode, t, sub, ico, run]) => (
              <MenuItem
                key={mode}
                icon={ico}
                note={sub}
                onClick={() => {
                  choosePull(mode);
                  run();
                }}
              >
                {t}
              </MenuItem>
            ))}
          </Menu>
        )}
      </div>

      {/* Push: violet with the count when there is something to push; quiet otherwise */}
      {!hasRemote ? (
        <button className="ab-orb" onClick={() => (setSettingsSection('general'), setRepoTab('settings'))} disabled={disabled} title="Add a remote in Settings, then publish this branch to it">
          <span className="ab-orb-c"><Icon name="plus" size={14} /></span>
          <span className="ab-orb-l">Remote</span>
        </button>
      ) : (
        <button
          className={`ab-orb ${canPush ? 'primary' : ''}`}
          onClick={onPush}
          disabled={!canPush}
          title={
            !st?.branch
              ? 'No branch checked out'
              : !st.headOid
              ? 'Make a first commit, then publish it'
              : !hasUpstream
              ? syncTitle
              : ahead
              ? `${ahead} commit(s) waiting to be pushed`
              : 'Nothing to push — everything is on the remote'
          }
        >
          <span className="ab-orb-c">
            <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
              <path d="M12 19V7M6.5 12.5 12 7l5.5 5.5M5 4h14" />
            </svg>
            {ahead > 0 && <span className="ab-orb-n">{ahead}</span>}
          </span>
          <span className="ab-orb-l">{hasUpstream ? 'Push' : 'Publish'}</span>
        </button>
      )}
      </div>

      {dropping && (
        <DropStashDialog
          repoId={repoId}
          stash={dropping}
          onClose={() => setDropping(null)}
          onDropped={() => {
            setDropping(null);
            bump();
            void loadStashes();
          }}
        />
      )}
      {switching && (
        <SwitchBranchDialog
          repoId={repoId}
          target={switching.target}
          kind={switching.kind}
          onClose={() => {
            setSwitching(null);
            bump();
          }}
          onDone={() => {
            setSwitching(null);
            bump();
            void refreshRepos();
          }}
        />
      )}
    </>
  );
}

/** "On main: half-done login" → branch "main", text "half-done login". */
function splitStash(message: string): { on: string | null; text: string } {
  const m = /^(?:WIP on|On) ([^:]+):\s*(.*)$/.exec(message);
  return m ? { on: m[1], text: m[2] || '(no message)' } : { on: null, text: message };
}

/** Hangs under the branch button, but lies over the panels: the one on the right would cut it off in a small window. */
function BranchPop({ box, from, children }: { box: RefObject<HTMLDivElement | null>; from: RefObject<HTMLElement | null>; children: ReactNode }) {
  useMenuFrom(box, from, 'left');
  return createPortal(
    <div ref={box} className="hb-float">
      {children}
    </div>,
    document.body,
  );
}

/** The stash list behind the dropdown's Stash button: apply, pop or drop each one. */
function StashPanel({ repoId, stashes, dirty, onBack, onStash, onDrop, onChanged }: { repoId: string; stashes: StashEntry[]; dirty: number; onBack: () => void; onStash: () => void; onDrop: (st: StashEntry) => void; onChanged: () => void }) {
  const { toast, showError } = useApp();
  const [busy, setBusy] = useState<string | null>(null);
  const act = async (key: string, fn: () => Promise<unknown>, ok: string) => {
    setBusy(key);
    try {
      await fn();
      toast(ok);
    } catch (err) {
      showError(err);
    } finally {
      setBusy(null);
      onChanged();
    }
  };
  return (
    <div className="bp-pop hb-pop hs pop-in">
      <div className="hs-head">
        <button className="hs-back" onClick={onBack} title="Back to branches">
          ←
        </button>
        <strong>Stashes</strong>
        <span className="hb-n">{stashes.length}</span>
        <span className="grow" />
        {dirty > 0 && (
          <button className="btn sm" onClick={onStash} title="Stash your uncommitted changes">
            <Icon name="plus" size={14} /> Stash {dirty}
          </button>
        )}
      </div>
      <div className="hs-list">
        {stashes.length === 0 && <EmptyState small>No stashes</EmptyState>}
        {stashes.map((st) => {
          const { on, text } = splitStash(st.message);
          const k = st.ref;
          return (
            <div key={k} className="hs-row" title={st.message}>
              <span className="hs-ico"><Icon name="box" size={14} /></span>
              <span className="hs-main">
                <span className="hs-text ellipsis">{text}</span>
                <span className="hs-on ellipsis">{on ? `on ${on}` : st.ref}</span>
              </span>
              <span className="hs-acts">
                <button disabled={!!busy} onClick={() => void act(k, () => call('git:stashApply', { repoId, index: st.index, pop: false }), 'Stash applied — it is kept')} title="Apply and keep the stash">
                  Apply
                </button>
                <button disabled={!!busy} onClick={() => void act(k, () => call('git:stashApply', { repoId, index: st.index, pop: true }), 'Stash applied and removed')} title="Apply and remove the stash">
                  Pop
                </button>
                <button className="hs-x" disabled={!!busy} onClick={() => onDrop(st)} title="Drop this stash">
                  <Icon name="close" size={14} />
                </button>
              </span>
            </div>
          );
        })}
      </div>
    </div>
  );
}
