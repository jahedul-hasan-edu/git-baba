import type { EditStart } from './textSpots';

export interface EditView {
  kind: 'edit';
  path: string;
  create: boolean;
  original: string;
  content: string;
  /** Typing in the opened file started it. */
  start?: EditStart;
}

/** Edits not saved yet, by repository: they are still there after a look at another page or repository. */
const drafts = new Map<string, EditView>();

export const draftOf = (repoId: string) => drafts.get(repoId);
export function keepDraft(repoId: string, view: EditView | null) {
  if (view && view.content !== view.original) drafts.set(repoId, { ...view, start: undefined });
  else drafts.delete(repoId);
}
