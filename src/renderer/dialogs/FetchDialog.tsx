import { useEffect, useRef } from 'react';
import { call, toFriendly } from '../services/api';
import { logError } from '../services/errorLog';
import { useApp } from '../state/AppState';

/** Fetches with the repository's configured sign-in. No dialog: progress and outcome show as toasts. */
export function FetchDialog({ repoId, onClose, onDone }: { repoId: string; onClose: () => void; onDone: () => void }) {
  const { toast } = useApp();
  const started = useRef(false);
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    toast('Fetching…', 'info');
    call('git:fetch', { repoId, auth: { method: 'configured' } })
      .then((res) => {
        toast(`Fetched from ${res.remote}`, 'success');
        onDone();
      })
      .catch((err) => {
        const friendly = toFriendly(err);
        logError('Fetch', friendly);
        toast(`Fetch didn't go through — ${friendly.title.replace(/\.$/, '')}. Check Security & access.`, 'warning');
        onClose();
      });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  return null;
}
