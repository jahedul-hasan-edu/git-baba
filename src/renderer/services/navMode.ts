import { useSyncExternalStore } from 'react';
import { prefGet, prefSet, prefsRepo } from './repoPrefs';

/** Sidebar: Branch → History, or Worktree → History. Only one is selected; it decides the top branch list. */
export type NavMode = 'branch' | 'worktree';
const KEY = 'gb.nav.mode';
/** Each repository keeps its own mode. */
const modes = new Map<string, NavMode>();
const read = (): NavMode => {
  const id = prefsRepo() ?? '';
  let m = modes.get(id);
  if (!m) {
    try {
      m = prefGet(KEY) === 'worktree' ? 'worktree' : 'branch';
    } catch {
      m = 'branch';
    }
    modes.set(id, m);
  }
  return m;
};
const subs = new Set<() => void>();

export function setNavMode(m: NavMode) {
  if (m === read()) return;
  modes.set(prefsRepo() ?? '', m);
  try {
    prefSet(KEY, m);
  } catch {
    /* not remembered */
  }
  subs.forEach((f) => f());
}

export function useNavMode(): NavMode {
  return useSyncExternalStore((f) => (subs.add(f), () => void subs.delete(f)), read);
}

/** The branch dropdown's "＋ Worktree": the sidebar opens its Add worktree dialog. */
export const ADD_WORKTREE_EVENT = 'gb:add-worktree';
export const requestAddWorktree = () => window.dispatchEvent(new Event(ADD_WORKTREE_EVENT));
