import { useEffect, useRef } from 'react';
import type { PullResult } from '../../shared/types';
import { call, toFriendly } from '../services/api';
import { logError } from '../services/errorLog';
import { useApp } from '../state/AppState';

interface Props {
  repoId: string;
  onClose: () => void;
  onDone: (result: PullResult | null) => void;
}

/**
 * Pull without a window: signs in with the repository's configured sign-in, fetches, scans and integrates
 * (fast-forward when possible, otherwise a merge), then reports in a snackbar. Choosing plain Pull is the
 * go-ahead: it never stops for the security review (that is "Pull with review").
 */
export function DirectPull({ repoId, onClose, onDone }: Props) {
  const { toast } = useApp();
  const started = useRef(false);

  useEffect(() => {
    if (started.current) return;
    started.current = true;
    void (async () => {
      toast('Pulling…', 'info');
      try {
        const p = await call('pull:prepare', { repoId, auth: { method: 'configured' } });
        if (p.upToDate) {
          await call('pull:cancel', { repoId, reviewId: p.reviewId }).catch(() => undefined);
          toast('Already up to date');
          onClose();
          return;
        }
        const r = await call('pull:execute', { repoId, reviewId: p.reviewId, strategy: p.canFastForward ? 'ff-only' : 'merge', acknowledgedRisk: p.report.status !== 'NO_ISSUES_DETECTED' });
        const n = p.commits.length;
        if (r.outcome === 'conflicts') toast('The pull stopped on conflicts', 'warning');
        else if (r.outcome === 'up-to-date') toast('Already up to date');
        else toast(`Pulled ${n} commit${n === 1 ? '' : 's'} from ${p.upstream} into ${p.branch}`);
        onDone(r);
      } catch (err) {
        const friendly = toFriendly(err);
        logError('Pull', friendly);
        toast(`Pull didn't go through — ${friendly.title.replace(/\.$/, '')}. Check Security & Access.`, 'warning');
        onClose();
      }
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return null;
}
