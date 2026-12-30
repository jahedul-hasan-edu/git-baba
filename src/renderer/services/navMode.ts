import { useSyncExternalStore } from 'react';
import { prefsRepo } from './repoPrefs';

/** Sidebar: Branch → History, or Worktree → History. Only one is selected; it decides the top branch list. */
export type NavMode = 'branch' | 'worktree';
export type NavSection = 'history' | 'worktrees' | 'settings' | 'pulls';
interface Nav {
  mode: NavMode;
  /** The unfolded sections. */
  open: Record<NavSection, boolean>;
}

/** A tab opened for the first time: only the section of what is checked out in that folder is unfolded. */
const IN_BRANCH: Nav = { mode: 'branch', open: { history: true, worktrees: false, settings: false, pulls: false } };
const IN_WORKTREE: Nav = { mode: 'worktree', open: { history: false, worktrees: true, settings: false, pulls: false } };

/** How each repository's sidebar was left, for as long as its tab is open. */
const navs = new Map<string, Nav>();
const subs = new Set<() => void>();
const read = (repo = prefsRepo()): Nav => navs.get(repo ?? '') ?? IN_BRANCH;

/** `repo`: a repository that is about to open. Without it, the one being shown. */
export function setNav(change: (n: Nav) => Nav, repo = prefsRepo()) {
  const n = read(repo);
  const next = change(n);
  if (next === n) return;
  navs.set(repo ?? '', next);
  subs.forEach((f) => f());
}
export const setNavMode = (mode: NavMode) => setNav((n) => (n.mode === mode ? n : { ...n, mode }));

/** Set before the repository's view renders, so a worktree opens as one. */
export function startNav(repo: { id: string; worktreeOf: string | null }) {
  if (repo.worktreeOf && !navs.has(repo.id)) navs.set(repo.id, IN_WORKTREE);
}
/** Its tab was closed: the next time it starts over. */
export const forgetNav = (repo: string) => void navs.delete(repo);

const useNav = () => useSyncExternalStore((f) => (subs.add(f), () => void subs.delete(f)), () => read());
export const useNavMode = (): NavMode => useNav().mode;
export const useNavOpen = () => useNav().open;

/** The branch dropdown's "＋ Worktree": the sidebar opens its Add worktree dialog. */
export const ADD_WORKTREE_EVENT = 'gb:add-worktree';
export const requestAddWorktree = () => window.dispatchEvent(new Event(ADD_WORKTREE_EVENT));
