import { call } from '../../services/api';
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
  const before = drafts.size;
  if (view && view.content !== view.original) drafts.set(repoId, { ...view, start: undefined });
  else drafts.delete(repoId);
  if (!before !== !drafts.size) tellUnsaved();
}

export const unsavedFiles = () => [...drafts.values()].map((d) => d.path);
/** The app asks before it closes while there are unsaved edits. */
export function tellUnsaved() {
  call('app:unsaved', { unsaved: drafts.size > 0 }).catch(() => undefined);
}
