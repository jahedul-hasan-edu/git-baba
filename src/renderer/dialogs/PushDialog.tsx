import { useEffect, useRef } from 'react';
import type { FriendlyError } from '../../shared/types';
import { call, toFriendly } from '../services/api';
import { useApp } from '../state/AppState';
import { logError } from '../services/errorLog';

/** A one-line, human reason for the snackbar; the full story goes to Logs. */
function pushProblem(e: FriendlyError): string {
  const v = e.pushRules?.violations[0];
  if (v) return `GitHub didn't accept the push: ${v.title.replace(/\.$/, '').toLowerCase()}. See Logs for details.`;
  return `Push didn't go through — ${e.title.replace(/\.$/, '')}. Check Security & Access. See Logs for details.`;
}

interface Props {
  repoId: string;
  onClose: () => void;
  onDone: () => void;
  onRequestPull?: () => void;
}

/** Pushes with the repository's configured sign-in (Security & Access, or as set when added). No dialog: progress and outcome show as toasts. */
export function PushDialog({ repoId, onClose, onDone }: Props) {
  const { toast } = useApp();
  const started = useRef(false);
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    void (async () => {
      try {
        const preview = await call('push:prepare', { repoId });
        if (!preview.commits.length && !preview.isNewRemoteBranch) {
          toast('Nothing to push', 'info');
          return onClose();
        }
        toast(`Pushing ${preview.branch}…`, 'info');
        const r = await call('push:execute', { repoId, confirmationId: preview.confirmationId, auth: { method: 'configured' } });
        const n = preview.commits.length;
        toast(preview.isNewRemoteBranch ? `Published ${preview.branch}` : `Pushed ${n} commit${n === 1 ? '' : 's'} · ${r.authDescription}`, 'success');
        onDone();
      } catch (err) {
        const friendly = toFriendly(err);
        logError('Push', friendly);
        toast(pushProblem(friendly), 'warning');
        onClose();
      }
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  return null;
}
