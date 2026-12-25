import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import type { SessionStatus } from '../../shared/github';
import type { AccountsState, AccountSummary, FriendlyError, RepoSummary } from '../../shared/types';
import { call, toFriendly } from '../services/api';

export type GlobalView = 'repo' | 'token' | 'history' | 'help' | 'welcome' | 'accounts';
export type RepoTab = 'changes' | 'code' | 'graph' | 'branches' | 'pr' | 'pulls' | 'actions' | 'conflicts' | 'settings';

export interface ToastAction {
  label: string;
  run: () => void;
}

export interface Toast {
  id: number;
  /** progress: Baba, until dismissed (dismissToast with the id toast() returned). */
  kind: 'success' | 'info' | 'warning' | 'progress';
  text: string;
  /** One follow-up (e.g. "Push", "Create pull request") shown as a button on the snackbar. */
  action?: ToastAction;
}

interface AppInfo {
  version: string;
  platform: string;
  gitVersion: string | null;
  encryptionAvailable: boolean;
}

interface AppStateValue {
  info: AppInfo | null;
  repos: RepoSummary[];
  activeRepo: RepoSummary | null;
  activeRepoId: string | null;
  selectRepo: (id: string | null) => void;
  /** The repository being opened, until its page has what it needs to show. */
  openingRepoId: string | null;
  /** RepoView calls this once the repository can be shown. */
  repoOpened: (id: string) => void;
  view: GlobalView;
  /** Switches the main screen. 'accounts' opens the account manager as a window over the current screen instead. */
  setView: (v: GlobalView) => void;
  accountsOpen: boolean;
  setAccountsOpen: (open: boolean) => void;
  /** The GitHub App token generator, shown as a window ('token' views open it). */
  tokenOpen: boolean;
  setTokenOpen: (open: boolean) => void;
  repoTab: RepoTab;
  setRepoTab: (t: RepoTab) => void;
  refreshRepos: () => Promise<void>;
  error: FriendlyError | null;
  showError: (err: unknown, onReviewAuth?: () => void) => void;
  reviewAuthHandler: (() => void) | null;
  clearError: () => void;
  toasts: Toast[];
  /** Returns the snackbar's id, for dismissToast (a progress snackbar stays until dismissed). */
  toast: (text: string, kind?: Toast['kind'], action?: ToastAction) => number;
  dismissToast: (id: number) => void;
  /** Incremented after any mutating operation so views reload. */
  revision: number;
  bump: () => void;
  /** Repository whose GitHub App setup dialog should be shown. */
  accounts: AccountsState | null;
  /** In-memory GitHub session of the active account (null when no account). */
  session: SessionStatus | null;
  refreshSession: () => Promise<void>;
  /** Changes whenever the active account or its session changes, so GitHub views reload. */
  ghKey: string;
  /** Deep link into the Pull Requests tab (e.g. after creating a PR or from a Dependabot alert). */
  openPr: number | null;
  setOpenPr: (n: number | null) => void;
  /** Deep link into "Open a pull request" with the branches prefilled (e.g. from the merge dialog). */
  prDraft: { base: string; head: string } | null;
  setPrDraft: (d: { base: string; head: string } | null) => void;
  activeAccount: AccountSummary | null;
  /** True for the moment the app moves to the opened repository's account. */
  switchingAccount: boolean;
  refreshAccounts: () => Promise<void>;
  setAccounts: (s: AccountsState) => void;
}

const Ctx = createContext<AppStateValue | null>(null);

export function AppStateProvider({ children }: { children: ReactNode }) {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [repos, setRepos] = useState<RepoSummary[]>([]);
  const [activeRepoId, setActiveRepoId] = useState<string | null>(null);
  const [view, setViewRaw] = useState<GlobalView>('welcome');
  const [accountsOpen, setAccountsOpen] = useState(false);
  const [tokenOpen, setTokenOpen] = useState(false);
  const setView = useCallback((v: GlobalView) => {
    if (v === 'accounts') setAccountsOpen(true);
    else if (v === 'token') setTokenOpen(true);
    else {
      setAccountsOpen(false);
      setViewRaw(v);
    }
  }, []);
  const [repoTab, setRepoTabRaw] = useState<RepoTab>('changes');
  // Changes, branches & stash and the history graph live together in the Changes workspace now;
  // older links to the separate tabs land there.
  const setRepoTab = useCallback((t: RepoTab) => setRepoTabRaw(t === 'graph' || t === 'branches' ? 'changes' : t), []);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [reviewAuthHandler, setReviewAuthHandler] = useState<(() => void) | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [revision, setRevision] = useState(0);
  const [accounts, setAccounts] = useState<AccountsState | null>(null);
  const [session, setSession] = useState<SessionStatus | null>(null);
  const [openPr, setOpenPr] = useState<number | null>(null);
  const [prDraft, setPrDraft] = useState<{ base: string; head: string } | null>(null);
  const toastId = useRef(0);

  const dismissToast = useCallback((id: number) => setToasts((t) => t.filter((x) => x.id !== id)), []);
  const toast = useCallback(
    (text: string, kind: Toast['kind'] = 'success', action?: ToastAction) => {
      const id = ++toastId.current;
      // The same message again replaces the one showing (and restarts its time) instead of stacking.
      // At most three at once: the oldest result makes room (progress stays until its work is done).
      setToasts((t) => {
        const next = [...t.filter((x) => !(x.text === text && x.kind === kind)), { id, kind, text, action }];
        while (next.length > 3) {
          const oldest = next.findIndex((x) => x.kind !== 'progress');
          if (oldest < 0) break;
          next.splice(oldest, 1);
        }
        return next;
      });
      return id;
    },
    [],
  );

  const showError = useCallback((err: unknown, onReviewAuth?: () => void) => {
    setError(toFriendly(err));
    setReviewAuthHandler(() => onReviewAuth ?? null);
  }, []);

  const refreshRepos = useCallback(async () => {
    try {
      setRepos(await call('repo:list'));
    } catch (err) {
      showError(err);
    }
  }, [showError]);

  const bump = useCallback(() => {
    setRevision((r) => r + 1);
    void refreshRepos();
  }, [refreshRepos]);

  const refreshSession = useCallback(async () => {
    try {
      setSession(await call('session:status', {}));
    } catch {
      setSession(null);
    }
  }, []);

  const refreshAccounts = useCallback(async () => {
    try {
      setAccounts(await call('accounts:list'));
    } catch (err) {
      showError(err);
    }
  }, [showError]);

  useEffect(() => {
    void call('app:info').then(setInfo).catch(showError);
    void refreshRepos();
    void refreshAccounts();
  }, [refreshRepos, refreshAccounts, showError]);

  // Refresh when the window regains focus (files may have changed in an editor).
  useEffect(() => {
    const onFocus = () => bump();
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [bump]);

  useEffect(() => {
    void refreshSession();
  }, [accounts?.activeAccountId, refreshSession]);

  /**
   * The account follows the repository: opening a repository of another added account makes that account the one in
   * use (sessions, GitHub pages and the main process's one-account-at-a-time checks all follow). There is no manual
   * switcher. Only a change of repository switches, so managing another account from the Accounts window is not undone.
   */
  const followedRepo = useRef<string | null>(null);
  const [switchingAccount, setSwitchingAccount] = useState(false);
  useEffect(() => {
    if (!accounts || !activeRepoId) return;
    const repo = repos.find((r) => r.id === activeRepoId);
    if (!repo) return;
    if (followedRepo.current === activeRepoId) return;
    followedRepo.current = activeRepoId;
    const want = repo.account?.id;
    if (!want || want === accounts.activeAccountId || !accounts.accounts.some((a) => a.id === want)) return;
    setSwitchingAccount(true);
    void call('accounts:setActive', { accountId: want })
      .then(async (next) => {
        setAccounts(next);
        await refreshSession().catch(() => undefined);
        setRevision((r) => r + 1);
      })
      .catch(() => undefined)
      .finally(() => setSwitchingAccount(false));
  }, [activeRepoId, repos, accounts, refreshSession]);

  const [openingRepoId, setOpeningRepoId] = useState<string | null>(null);
  const repoOpened = useCallback((id: string) => setOpeningRepoId((cur) => (cur === id ? null : cur)), []);
  const shown = useRef({ id: activeRepoId, view });
  shown.current = { id: activeRepoId, view };

  const selectRepo = useCallback((id: string | null) => {
    // Only when RepoView mounts again: picking the repository already on screen loads nothing.
    if (id !== shown.current.id || shown.current.view !== 'repo') setOpeningRepoId(id);
    setActiveRepoId(id);
    setViewRaw(id ? 'repo' : 'welcome');
    setRepoTab('changes');
  }, []);

  const value = useMemo<AppStateValue>(
    () => ({
      info,
      repos,
      activeRepoId,
      activeRepo: repos.find((r) => r.id === activeRepoId) ?? null,
      selectRepo,
      openingRepoId,
      repoOpened,
      view,
      setView,
      accountsOpen,
      setAccountsOpen,
      tokenOpen,
      setTokenOpen,
      repoTab,
      setRepoTab,
      refreshRepos,
      error,
      showError,
      reviewAuthHandler,
      clearError: () => {
        setError(null);
        setReviewAuthHandler(null);
      },
      toasts,
      toast,
      dismissToast,
      revision,
      bump,
      accounts,
      session,
      refreshSession,
      ghKey: `${accounts?.activeAccountId ?? 'none'}:${session?.active ? 'on' : 'off'}`,
      openPr,
      setOpenPr,
      prDraft,
      setPrDraft,
      activeAccount: accounts?.accounts.find((a) => a.active) ?? null,
      switchingAccount,
      refreshAccounts,
      setAccounts: (s: AccountsState) => {
        setAccounts(s);
        void refreshRepos(); // account associations shown in the sidebar may change
      },
    }),
    [info, repos, activeRepoId, selectRepo, openingRepoId, repoOpened, view, setView, accountsOpen, tokenOpen, repoTab, refreshRepos, error, showError, reviewAuthHandler, toasts, toast, revision, bump, accounts, refreshAccounts, session, refreshSession, openPr, prDraft, switchingAccount],
  );

  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useApp(): AppStateValue {
  const v = useContext(Ctx);
  if (!v) throw new Error('useApp outside provider');
  return v;
}
