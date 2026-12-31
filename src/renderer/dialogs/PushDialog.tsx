import { useEffect, useRef } from 'react';
import type { AuthInput, FriendlyError } from '../../shared/types';
import { call, toFriendly } from '../services/api';
import { useApp } from '../state/AppState';
import { logError } from '../services/errorLog';

/** A one-line, human reason for the snackbar; the full story goes to Logs. */
function pushProblem(e: FriendlyError): string {
  const v = e.pushRules?.violations[0];
  if (v) return `GitHub didn't accept the push: ${v.title.replace(/\.$/, '').toLowerCase()}. See Logs for details.`;
  if (e.code === 'push-rejected') return 'The remote has commits you don\'t have yet. Pull first, then push again.';
  return `Push didn't go through — ${e.title.replace(/\.$/, '')}. Check Security & access. See Logs for details.`;
}

interface Props {
  repoId: string;
  onClose: () => void;
  onDone: () => void;
  onRequestPull?: () => void;
}

/** Pushes with the repository's configured sign-in (Security & Access, or as set when added). No dialog: progress and outcome show as toasts. */
export function PushDialog({ repoId, onClose, onDone }: Props) {
  const { repos, activeAccount, setAccountsOpen, toast } = useApp();
  const started = useRef(false);
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    const push = async (auth: AuthInput) => {
      try {
        const preview = await call('push:prepare', { repoId });
        if (!preview.commits.length && !preview.isNewRemoteBranch) {
          toast('Nothing to push', 'info');
          return onClose();
        }
        toast(`Pushing ${preview.branch}…`, 'info');
        const r = await call('push:execute', { repoId, confirmationId: preview.confirmationId, auth });
        const n = preview.commits.length;
        toast(preview.isNewRemoteBranch ? `Published ${preview.branch}` : `Pushed ${n} commit${n === 1 ? '' : 's'} · ${r.authDescription}`, 'success');
        onDone();
      } catch (err) {
        const friendly = toFriendly(err);
        logError('Push', friendly);
        const others = repos.find((r) => r.id === repoId)?.settings.signIn?.others;
        if (friendly.code !== 'workflow-permission') toast(pushProblem(friendly), 'warning');
        // Refused only for a workflow file: say which sign-in cannot do that, and offer the one that can.
        else if (auth.method === 'configured' && others === 'app' && activeAccount) toast('App lacks workflow access', 'warning', { label: 'Push as account', run: () => void push({ method: 'pat', useAccount: true }) });
        else toast('No access to workflow files', 'warning', { label: 'Sign in again', run: () => setAccountsOpen(true) });
        onClose();
      }
    };
    void push({ method: 'configured' });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  return null;
}
