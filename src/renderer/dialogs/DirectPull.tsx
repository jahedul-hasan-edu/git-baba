import { useEffect, useRef, useState } from 'react';
import type { PullResult } from '../../shared/types';
import { call, toFriendly } from '../services/api';
import { logError } from '../services/errorLog';
import { useApp } from '../state/AppState';
import { PullDialog } from './PullDialog';

interface Props {
  repoId: string;
  onClose: () => void;
  onDone: (result: PullResult | null) => void;
}

/**
 * Pull without a window: signs in with the repository's configured sign-in, fetches, scans and integrates
 * (fast-forward when possible, otherwise a merge), then reports in a snackbar. The Pull dialog opens only
 * when the security scan flags incoming changes.
 */
export function DirectPull({ repoId, onClose, onDone }: Props) {
  const { toast } = useApp();
  const [needsReview, setNeedsReview] = useState(false);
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
        if (p.report.status !== 'NO_ISSUES_DETECTED') {
          // The dialog runs its own fetch and shows the findings for review.
          await call('pull:cancel', { repoId, reviewId: p.reviewId }).catch(() => undefined);
          toast('The security scan flagged incoming changes — review before pulling', 'warning');
          setNeedsReview(true);
          return;
        }
        const r = await call('pull:execute', { repoId, reviewId: p.reviewId, strategy: p.canFastForward ? 'ff-only' : 'merge', acknowledgedRisk: false });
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

  if (needsReview) return <PullDialog direct repoId={repoId} onClose={onClose} onDone={onDone} />;
  return null;
}
