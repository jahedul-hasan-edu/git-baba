import type { StashEntry } from '../../shared/types';
import { ConfirmDialog } from '../components/ui/ConfirmDialog';
import { call } from '../services/api';
import { useApp } from '../state/AppState';

/** Asks before a stash is dropped, wherever the stash list is shown. */
export function DropStashDialog({ repoId, stash, onClose, onDropped }: { repoId: string; stash: StashEntry; onClose: () => void; onDropped: () => void }) {
  const { toast } = useApp();
  return (
    <ConfirmDialog
      title="Drop stash"
      danger
      explanation={
        <>
          Permanently deletes <code>{stash.ref}</code> ({stash.message}).
        </>
      }
      impact="The stashed changes will be lost."
      confirmLabel="Drop stash"
      working="Dropping the stash"
      onCancel={onClose}
      onConfirm={async () => {
        await call('git:stashDrop', { repoId, index: stash.index, confirmed: true });
        toast('Stash dropped');
        onDropped();
      }}
    />
  );
}
