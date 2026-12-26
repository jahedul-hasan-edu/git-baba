import { SshKeysModal } from '../components/SshKeysModal';
import { requestPrCreate, setPrState, usePrState, type PrState } from '../services/prNav';
import { useEffect, useState, type ReactNode } from 'react';
import type { WorktreeInfo } from '../../shared/types';
import { useAsync } from '../hooks/useAsync';
import { call } from '../services/api';
import { requestCompare } from '../services/compareRequest';
import { CLOSE_DOCK_EVENT, FILE_DIFF_EVENT } from '../services/dock';
import { setSettingsSection, useSettingsSection, type SettingsSection } from '../services/settingsNav';
import { requestQuickMerge } from '../services/quickMerge';
import { FILTER_EVENT, requestClearFilter } from '../services/jump';
import { ADD_WORKTREE_EVENT, setNavMode, useNavMode } from '../services/navMode';
import { useApp, type RepoTab } from '../state/AppState';
import { requestNewBranch } from './changes/CleanSlate';
import { AddWorktreeDialog } from './workspace/WorktreePanel';
import { readWorktrees } from '../services/repoLists';
import { prefGet, prefSet } from '../services/repoPrefs';
import { Icon } from '../components/ui/Icon';

const COLLAPSE_KEY = 'gb.repoNav.collapsed';
const OPEN_KEY = 'gb.repoNav.open';

type Section = 'history' | 'worktrees' | 'settings' | 'pulls';

interface Props {
  tab: RepoTab;
  onPick: (t: RepoTab) => void;
  /** Labels of the provider-dependent pages (null when this repository has no such page). */
  pullsLabel: string | null;
  pipelinesLabel: string | null;
  conflictCount: number;
  showConflicts: boolean;
  /** Everything but the sidebar itself is off until the right account is in use. */
  locked: boolean;
  branch: string | null;
  /** "Limited access" note, shown at the bottom. */
  extra?: ReactNode;
}

const I = {
  history: <path d="M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5M12 7v5l3 2" />,
  worktree: <path d="M3 6.5A1.5 1.5 0 0 1 4.5 5h4.6l2 2h8.4A1.5 1.5 0 0 1 21 8.5v9A1.5 1.5 0 0 1 19.5 19h-15A1.5 1.5 0 0 1 3 17.5z" />,
  code: <path d="m8 7-5 5 5 5M16 7l5 5-5 5" />,
  pr: <path d="M6 3v12M6 21a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM6 7a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM18 21a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM18 17V9a3 3 0 0 0-3-3h-4m0 0 2-2m-2 2 2 2" />,
  actions: <path d="M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM10 8.5v7l5.5-3.5z" />,
  settings: <path d="M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" />,
  warn: <path d="M12 3 2 20h20zM12 10v4M12 17.5v.01" />,
  pane: <path d="M4 5h16v14H4zM9 5v14" />,
  plus: <path d="M12 5v14M5 12h14" />,
  trash: <path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13" />,
};

function Ico({ d, size = 15 }: { d: ReactNode; size?: number }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      {d}
    </svg>
  );
}

const read = <T,>(k: string, d: T, repo?: string): T => {
  try {
    const v = prefGet(k, repo);
    return v === null ? d : (JSON.parse(v) as T);
  } catch {
    return d;
  }
};
const write = (k: string, v: unknown, repo?: string) => {
  try {
    prefSet(k, JSON.stringify(v), repo);
  } catch {
    /* per-viewer convenience */
  }
};
const folderOf = (p: string) => p.replace(/[\\/]+$/, '').split(/[\\/]/).pop() ?? p;

/**
 * The repository's left sidebar (replaces the Changes / Code / … tab bar): Branches & History with its
 * actions, the worktrees, Code explorer, Pull requests, Actions and Settings. Collapses to an icon rail.
 */
export function RepoNav({ tab, onPick, pullsLabel, pipelinesLabel, conflictCount, showConflicts, locked, branch, extra }: Props) {
  const { activeRepo, revision, selectRepo, refreshRepos, bump, toast, showError, setTokenOpen } = useApp();
  const [sshOpen, setSshOpen] = useState(false);
  const repoId = activeRepo!.id;
  const [collapsed, setCollapsed] = useState<boolean>(() => read(COLLAPSE_KEY, false));
  // Each repository keeps its own expanded sections.
  const openKey = `${OPEN_KEY}.${repoId}`;
  const readOpen = (k: string, repo?: string): Record<Section, boolean> => ({ history: true, worktrees: false, settings: false, pulls: false, ...read<Partial<Record<Section, boolean>>>(k, {}, repo) });
  const [openState, setOpenState] = useState(() => ({ key: openKey, v: readOpen(openKey) }));
  const open = openState.key === openKey ? openState.v : readOpen(openKey);
  const setOpen = (f: (o: Record<Section, boolean>) => Record<Section, boolean>) =>
    setOpenState((st) => {
      const v = f(st.key === openKey ? st.v : readOpen(openKey));
      write(openKey, v);
      return { key: openKey, v };
    });
  useEffect(() => write(COLLAPSE_KEY, collapsed), [collapsed]);
  // Settings pages: Secrets is offered only to a repository admin on GitHub.
  const settingsSection = useSettingsSection();
  const { ghKey } = useApp();
  const gh = useAsync(() => (activeRepo!.github ? call('gh:context', { repoId }).catch(() => null) : Promise.resolve(null)), [repoId, ghKey, activeRepo!.github]);
  const showSecrets = !!activeRepo!.github && !!gh.data?.permissions.canAdmin;
  const pickSetting = (s: SettingsSection) => {
    if (locked) return;
    setSettingsSection(s);
    onPick('settings');
  };
  // Landing on Settings from anywhere shows where you are.
  useEffect(() => {
    if (tab === 'settings') setOpen((o) => (o.settings ? o : { ...o, settings: true }));
  }, [tab]);
  const prState = usePrState();
  const pickPrs = (st: PrState) => {
    if (locked) return;
    setPrState(st);
    onPick('pulls');
  };
  // Branch and Worktree open one at a time: expanding one folds the other.
  const toggle = (s: Section) =>
    setOpen((o) => {
      const next = { ...o, [s]: !o[s] };
      if (next[s] && s === 'history') next.worktrees = false;
      if (next[s] && s === 'worktrees') next.history = false;
      return next;
    });

  const worktrees = useAsync(() => readWorktrees(repoId), [repoId, revision]);
  const [adding, setAdding] = useState(false);
  useEffect(() => {
    const on = () => (setCollapsed(false), setAdding(true));
    window.addEventListener(ADD_WORKTREE_EVENT, on);
    return () => window.removeEventListener(ADD_WORKTREE_EVENT, on);
  }, []);
  const branches = useAsync(() => (adding ? call('git:branches', { repoId }) : Promise.resolve(null)), [repoId, adding]);
  const wts = [...(worktrees.data ?? [])].sort((a, b) => Number(b.current) - Number(a.current) || Number(b.main) - Number(a.main));

  /** Branch → History or Worktree → History: never both. A linked worktree open here is always Worktree. */
  const navMode = useNavMode();
  const linkedOpen = wts.some((w) => w.current && !w.main);
  const inWt = navMode === 'worktree' || linkedOpen;
  useEffect(() => {
    if (!linkedOpen) return;
    setNavMode('worktree');
    // In a linked worktree: Worktree open, Branch collapsed.
    setOpen((o) => ({ ...o, worktrees: true, history: false }));
  }, [linkedOpen, repoId]);
  const histOn = tab === 'changes';

  // A changed file open over the history: History is not the selected item then; clicking it closes the file.
  const [fileOpen, setFileOpen] = useState(false);
  useEffect(() => {
    const on = (e: Event) => setFileOpen(!!(e as CustomEvent<boolean>).detail);
    window.addEventListener(FILE_DIFF_EVENT, on);
    return () => window.removeEventListener(FILE_DIFF_EVENT, on);
  }, []);
  const [filtered, setFiltered] = useState(false);
  useEffect(() => {
    const on = (e: Event) => setFiltered(!!(e as CustomEvent<boolean>).detail);
    window.addEventListener(FILTER_EVENT, on);
    return () => window.removeEventListener(FILTER_EVENT, on);
  }, []);

  // Ctrl+1…9 still jump to the pages, in sidebar order.
  const pages: RepoTab[] = ['changes', 'code', ...(pullsLabel ? (['pulls'] as RepoTab[]) : []), ...(pipelinesLabel ? (['actions'] as RepoTab[]) : []), 'settings'];
  useEffect(() => {
    const on = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return;
      const n = Number(e.key);
      if (n >= 1 && n <= 9 && pages[n - 1]) {
        e.preventDefault();
        if (!locked) onPick(pages[n - 1]);
      }
    };
    window.addEventListener('keydown', on);
    return () => window.removeEventListener('keydown', on);
  });

  const go = (t: RepoTab) => !locked && onPick(t);
  const onHistory = (fn: () => void) => () => {
    if (locked) return;
    if (tab !== 'changes') onPick('changes');
    fn();
  };

  /** `inBranch`: it opens in Branch mode with Branch unfolded, however it was left. */
  const openWorktree = async (w: WorktreeInfo, inBranch = false) => {
    if (w.current || w.prunable) return;
    try {
      const s = await call('git:worktreeOpen', { repoId, path: w.path });
      await refreshRepos();
      if (inBranch) {
        const key = `${OPEN_KEY}.${s.id}`;
        setNavMode('branch', s.id);
        write(key, { ...readOpen(key, s.id), history: true, worktrees: false }, s.id);
      }
      selectRepo(s.id);
      bump();
    } catch (err) {
      showError(err);
    }
  };

  /** Branch → History: the main folder's history (leaves a linked worktree for the main folder). */
  const branchHistory = () => {
    const main = wts.find((w) => w.main && !w.current);
    if (main) void openWorktree(main, true);
    else setNavMode('branch');
    go('changes');
    window.dispatchEvent(new Event(CLOSE_DOCK_EVENT));
  };
  /** Worktree → History: the worktrees' history, separate from Branch → History. */
  const worktreeHistory = () => {
    setNavMode('worktree');
    go('changes');
    window.dispatchEvent(new Event(CLOSE_DOCK_EVENT));
  };

  const navItem = (id: RepoTab, label: string, icon: ReactNode, opts: { count?: number; chevron?: boolean; tone?: 'danger' } = {}) => (
    <button key={id} className={`rn-item ${tab === id ? 'on' : ''} ${opts.tone ?? ''}`} disabled={locked} onClick={() => go(id)} title={locked ? `Switch account to use ${label}` : label}>
      <span className="rn-ico">
        <Ico d={icon} />
      </span>
      <span className="rn-label">{label}</span>
      {!!opts.count && <span className={`rn-n ${opts.tone ?? ''}`}>{opts.count}</span>}
      {opts.chevron && <span className="rn-chev">›</span>}
    </button>
  );

  if (collapsed) {
    const rail = (id: RepoTab | 'worktrees', label: string, icon: ReactNode, onClick: () => void, on: boolean) => (
      <button key={id} className={`rn-rail-btn ${on ? 'on' : ''}`} disabled={locked && id !== 'worktrees'} onClick={onClick} title={label} aria-label={label}>
        <Ico d={icon} size={16} />
      </button>
    );
    return (
      <nav className="rn rn-rail" aria-label="Repository">
        <button className="rn-rail-btn" onClick={() => setCollapsed(false)} title="Expand sidebar" aria-label="Expand sidebar">
          <Ico d={I.pane} size={16} />
        </button>
        <span className="rn-rail-sep" />
        {showConflicts && (
          <span className={`rn-rail-btn rn-static danger ${tab === 'conflicts' ? 'on' : ''}`} role="status" title={`${conflictCount} conflict${conflictCount === 1 ? '' : 's'} · pick a file in Changes`} aria-label="Conflicts">
            <Ico d={I.warn} size={16} />
          </span>
        )}
        {rail('changes', 'Branch', I.history, () => (setOpen((o) => ({ ...o, history: true, worktrees: false })), branchHistory()), tab === 'changes' && !inWt)}
        {rail('worktrees', 'Worktree', I.worktree, () => (setOpen((o) => ({ ...o, worktrees: true, history: false })), worktreeHistory()), tab === 'changes' && inWt)}
        {rail('code', 'Code explorer', I.code, () => go('code'), tab === 'code')}
        {pullsLabel && rail('pulls', pullsLabel, I.pr, () => go('pulls'), tab === 'pulls')}
        {pipelinesLabel && rail('actions', pipelinesLabel, I.actions, () => go('actions'), tab === 'actions')}
        <span className="grow" />
        {rail('settings', 'Settings', I.settings, () => go('settings'), tab === 'settings')}
      </nav>
    );
  }

  return (
    <nav className="rn" aria-label="Repository">
      <div className="rn-head">
        <span className="rn-title" title={activeRepo!.name}>
          {activeRepo!.name}
        </span>
        <button className="rn-icon" onClick={() => setCollapsed(true)} title="Collapse sidebar" aria-label="Collapse sidebar">
          <Ico d={I.pane} />
        </button>
      </div>

      <div className="rn-body">
        {/* Merge conflicts: only while some exist (or an operation waits to be finished). */}
        {/* Read-only: shows there are conflicts, and is selected while one is open in the resolver (picked in Changes). */}
        {showConflicts && (
          <div className={`rn-item rn-static danger ${tab === 'conflicts' ? 'on' : ''}`} role="status" aria-current={tab === 'conflicts' ? 'page' : undefined} title="Pick a conflicted file in Changes to resolve it">
            <span className="rn-ico">
              <Ico d={I.warn} />
            </span>
            <span className="rn-label">Conflicts</span>
            {!!conflictCount && <span className="rn-n danger">{conflictCount}</span>}
          </div>
        )}

        {/* Branches & History */}
        <button className={`rn-item rn-group ${tab === 'changes' && !inWt ? 'here' : ''}`} onClick={() => (open.history ? toggle('history') : (toggle('history'), !locked && branchHistory()))} aria-expanded={open.history}>
          <span className="rn-ico">
            <Ico d={I.history} />
          </span>
          <span className="rn-label">Branch</span>
          <span className={`rn-caret ${open.history ? 'open' : ''}`}>›</span>
        </button>
        {open.history && (
          <div className="rn-sub">
            <button
              className={`rn-subitem ${histOn && !fileOpen && !inWt ? 'on' : ''}`}
              disabled={locked}
              onClick={branchHistory}
            >
              History
              {filtered && tab === 'changes' && !inWt && (
                <span
                  className="rn-clear"
                  role="button"
                  title="Show all commits again"
                  onClick={(e) => {
                    e.stopPropagation();
                    requestClearFilter();
                  }}
                >
                  <Icon name="close" size={14} /> filter
                </span>
              )}
            </button>
            <button className="rn-subitem" disabled={locked} onClick={onHistory(() => requestNewBranch(branch ?? undefined))}>
              Create branch
            </button>
            <button className="rn-subitem" disabled={locked} onClick={onHistory(() => requestQuickMerge({ source: branch ?? undefined }))}>
              Merge branch
            </button>
            <button className="rn-subitem" disabled={locked} onClick={onHistory(() => requestCompare())}>
              Compare
            </button>
          </div>
        )}

        {/* Worktrees */}
        <button className={`rn-item rn-group ${inWt && tab === 'changes' ? 'here' : ''}`} onClick={() => (open.worktrees ? toggle('worktrees') : (toggle('worktrees'), !locked && worktreeHistory()))} aria-expanded={open.worktrees}>
          <span className="rn-ico">
            <Ico d={I.worktree} />
          </span>
          <span className="rn-label">Worktree</span>
          {wts.length > 0 && <span className="rn-n">{wts.length}</span>}
          <span className={`rn-caret ${open.worktrees ? 'open' : ''}`}>›</span>
        </button>
        {open.worktrees && (
          <div className="rn-sub">
            {(
              <button
                className={`rn-subitem ${inWt && histOn && !fileOpen ? 'on' : ''}`}
                disabled={locked}
                onClick={worktreeHistory}
              >
                History
                {filtered && tab === 'changes' && inWt && (
                  <span className="rn-clear" role="button" title="Show all commits again" onClick={(e) => (e.stopPropagation(), requestClearFilter())}>
                    <Icon name="close" size={14} /> filter
                  </span>
                )}
              </button>
            )}
            <button className="rn-subitem" disabled={locked} onClick={() => setAdding(true)}>
              Create worktree
            </button>
          </div>
        )}

        {navItem('code', 'Code explorer', I.code)}
        {/* Pull requests: All / Open / Merged / Closed */}
        {pullsLabel && (
          <button className={`rn-item rn-group ${tab === 'pulls' ? 'here' : ''}`} disabled={locked} onClick={() => {
            // Opening the group lands on Open with Needs review; closing just folds it.
            if (!open.pulls) pickPrs('open');
            toggle('pulls');
          }} aria-expanded={open.pulls} title={locked ? `Switch account to use ${pullsLabel}` : pullsLabel}>
            <span className="rn-ico">
              <Ico d={I.pr} />
            </span>
            <span className="rn-label">{pullsLabel}</span>
            <span className={`rn-caret ${open.pulls ? 'open' : ''}`}>›</span>
          </button>
        )}
        {pullsLabel && open.pulls && (
          <div className="rn-sub">
            <button className="rn-subitem rn-add" disabled={locked} onClick={() => {
              if (locked) return;
              requestPrCreate();
              onPick('pulls');
            }}>
              <Ico d={I.plus} size={13} /> Create
            </button>
            {([
              ['open', 'Open'],
              ['merged', 'Merged'],
              ['closed', 'Closed'],
              ['all', 'All'],
            ] as [PrState, string][]).map(([id, label]) => (
              <button key={id} className={`rn-subitem ${tab === 'pulls' && prState === id ? 'on' : ''}`} disabled={locked} onClick={() => pickPrs(id)}>
                {label}
              </button>
            ))}
          </div>
        )}
        {pipelinesLabel && navItem('actions', pipelinesLabel, I.actions)}
        {/* Settings */}
        <button className={`rn-item rn-group ${tab === 'settings' ? 'here' : ''}`} onClick={() => toggle('settings')} aria-expanded={open.settings}>
          <span className="rn-ico">
            <Ico d={I.settings} />
          </span>
          <span className="rn-label">Settings</span>
          <span className={`rn-caret ${open.settings ? 'open' : ''}`}>›</span>
        </button>
        {open.settings && (
          <div className="rn-sub">
            {([
              ['general', 'General'],
              ['access', 'Security & access'],
              ...(showSecrets ? ([['secrets', 'Secrets']] as [SettingsSection, string][]) : []),
            ] as [SettingsSection, string][]).map(([id, label]) => (
              <button key={id} className={`rn-subitem ${tab === 'settings' && settingsSection === id ? 'on' : ''}`} disabled={locked} onClick={() => pickSetting(id)}>
                {label}
              </button>
            ))}
            <button className="rn-subitem" onClick={() => setTokenOpen(true)} title="Create a short-lived GitHub App token · manage saved App keys">
              GitHub App tokens
            </button>
            <button className="rn-subitem" onClick={() => setSshOpen(true)} title="SSH keys on this computer · create, copy, test, add to GitHub">
              SSH keys
            </button>
          </div>
        )}
      </div>

      {extra && <div className="rn-extra">{extra}</div>}
      {sshOpen && <SshKeysModal onClose={() => setSshOpen(false)} />}

      {adding && branches.data && (
        <AddWorktreeDialog
          repoId={repoId}
          repoPath={activeRepo!.path}
          repoName={activeRepo!.name}
          branches={branches.data}
          taken={new Set(wts.map((w) => w.branch).filter((b): b is string => !!b))}
          initial={{}}
          onClose={() => setAdding(false)}
          onDone={(w, openIt) => {
            setAdding(false);
            void worktrees.reload();
            toast(`Worktree ${folderOf(w.path)} ready`);
            if (openIt) void openWorktree({ ...w, current: false });
          }}
        />
      )}
    </nav>
  );
}
