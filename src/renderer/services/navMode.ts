import { useSyncExternalStore } from 'react';

/** Sidebar: Branch → History, or Worktree → History. Only one is selected; it decides the top branch list. */
export type NavMode = 'branch' | 'worktree';
const KEY = 'gb.nav.mode';
let mode: NavMode = (() => {
  try {
    return localStorage.getItem(KEY) === 'worktree' ? 'worktree' : 'branch';
  } catch {
    return 'branch';
  }
})();
const subs = new Set<() => void>();

export function setNavMode(m: NavMode) {
  if (m === mode) return;
  mode = m;
  try {
    localStorage.setItem(KEY, m);
  } catch {
    /* not remembered */
  }
  subs.forEach((f) => f());
}

export function useNavMode(): NavMode {
  return useSyncExternalStore(
    (f) => (subs.add(f), () => void subs.delete(f)),
    () => mode,
  );
}

/** The branch dropdown's "＋ Worktree": the sidebar opens its Add worktree dialog. */
export const ADD_WORKTREE_EVENT = 'gb:add-worktree';
export const requestAddWorktree = () => window.dispatchEvent(new Event(ADD_WORKTREE_EVENT));
