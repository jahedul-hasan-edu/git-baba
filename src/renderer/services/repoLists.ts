import type { BranchInfo, WorktreeInfo } from '../../shared/types';
import { call } from './api';

/**
 * The sidebar, the rail and the branch dropdown each need these lists and all read them again on every refresh.
 * Reads asked for at the same moment share one answer, so Git runs once. A later one always reads afresh: it never
 * joins a read that started before something changed.
 */
const asked = new Map<string, Promise<unknown>>();

function shared<T>(key: string, read: () => Promise<T>): Promise<T> {
  const running = asked.get(key) as Promise<T> | undefined;
  if (running) return running;
  const answer = read();
  asked.set(key, answer);
  queueMicrotask(() => asked.delete(key));
  return answer;
}

/** Every branch of the repository, local and remote. */
export const readBranches = (repoId: string) => shared<BranchInfo[]>(`branches ${repoId}`, () => call('git:branches', { repoId }));

/** Every worktree of the repository, its main folder included. */
export const readWorktrees = (repoId: string) => shared<WorktreeInfo[]>(`worktrees ${repoId}`, () => call('git:worktrees', { repoId }));
