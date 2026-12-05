import { useSyncExternalStore } from 'react';

/** Which pull requests the list shows, picked under Pull Requests in the repository sidebar. */
export type PrState = 'all' | 'open' | 'merged' | 'closed';

/** The list's search query for each choice ("Closed" means closed without merging). */
export const PR_STATE_QUERY: Record<PrState, string> = {
  all: 'is:pr',
  open: 'is:pr is:open',
  merged: 'is:pr is:merged',
  closed: 'is:pr is:closed is:unmerged',
};

let state: PrState = 'open';
const listeners = new Set<() => void>();

export function setPrState(next: PrState): void {
  state = next;
  listeners.forEach((l) => l());
  window.dispatchEvent(new Event(PR_LIST_EVENT));
}

export function getPrState(): PrState {
  return state;
}

export function usePrState(): PrState {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => {
        listeners.delete(l);
      };
    },
    () => state,
  );
}

/** Asks the Pull Requests page to open "Create pull request" (the sidebar's Create). */
export const PR_CREATE_EVENT = 'gb:pr-create';
let pendingCreate = false;
export const requestPrCreate = () => {
  pendingCreate = true;
  window.dispatchEvent(new Event(PR_CREATE_EVENT));
};
/** True once after Create was asked for (the page may mount later, while it loads). */
export const takePrCreate = () => {
  const p = pendingCreate;
  pendingCreate = false;
  return p;
};
/** Asks the Pull Requests page to show its list (a sidebar filter was picked, even the current one). */
export const PR_LIST_EVENT = 'gb:pr-list';
