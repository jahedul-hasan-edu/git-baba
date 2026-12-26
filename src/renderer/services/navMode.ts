import { useSyncExternalStore } from 'react';
import { prefGet, prefSet, prefsRepo } from './repoPrefs';

/** Sidebar: Branch → History, or Worktree → History. Only one is selected; it decides the top branch list. */
export type NavMode = 'branch' | 'worktree';
const KEY = 'gb.nav.mode';
/** Each repository keeps its own mode. */
const modes = new Map<string, NavMode>();
const read = (repo = prefsRepo()): NavMode => {
  const id = repo ?? '';
  let m = modes.get(id);
  if (!m) {
    try {
      m = prefGet(KEY, repo) === 'worktree' ? 'worktree' : 'branch';
    } catch {
      m = 'branch';
    }
    modes.set(id, m);
  }
  return m;
};
const subs = new Set<() => void>();

/** `repo`: a repository that is about to open, so it opens in this mode. Without it, the one being shown. */
export function setNavMode(m: NavMode, repo = prefsRepo()) {
  if (m === read(repo)) return;
  modes.set(repo ?? '', m);
  try {
    prefSet(KEY, m, repo);
  } catch {
    /* not remembered */
  }
  subs.forEach((f) => f());
}

export function useNavMode(): NavMode {
  return useSyncExternalStore((f) => (subs.add(f), () => void subs.delete(f)), () => read());
}

/** The branch dropdown's "＋ Worktree": the sidebar opens its Add worktree dialog. */
export const ADD_WORKTREE_EVENT = 'gb:add-worktree';
export const requestAddWorktree = () => window.dispatchEvent(new Event(ADD_WORKTREE_EVENT));
