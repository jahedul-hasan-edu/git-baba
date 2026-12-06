import { useEffect, useRef, useState } from 'react';
import type { AuthContext, PullResult } from '../../shared/types';
import { AuthMethodPicker, type AuthSelection } from '../components/AuthMethodPicker';
import { call, toFriendly } from '../services/api';
import { ownerRepoFromUrl } from '../services/format';
import { useApp } from '../state/AppState';
import { PullDialog } from './PullDialog';

interface Props {
  repoId: string;
  onClose: () => void;
  onDone: (result: PullResult | null) => void;
}

/** How long the default sign-in may take to resolve before the dialog is opened to ask for it. */
const SIGN_IN_WAIT_MS = 2500;

/**
 * Pull without a window: signs in with the repository's default method, fetches, scans and integrates
 * (fast-forward when possible, otherwise a merge), then reports in a snackbar. The Pull dialog opens only
 * when something is needed from the user: a sign-in choice or passphrase, or a flagged security scan.
 */
export function DirectPull({ repoId, onClose, onDone }: Props) {
  const { repos, info, toast, showError } = useApp();
  const repo = repos.find((r) => r.id === repoId);
  const [options, setOptions] = useState<(AuthContext & { remoteUrl: string | null }) | null>(null);
  const [auth, setAuth] = useState<AuthSelection>({ input: null, summary: '' });
  const [needsUser, setNeedsUser] = useState(false);
  const started = useRef(false);

  const configured = !!repos.find((r) => r.id === repoId)?.settings.signIn;
  const [fallback, setFallback] = useState<string | null>(null);
  const fail = (err: unknown) => {
    // Saved sign-in failed: open the pull dialog to choose another way.
    if (configured && started.current) {
      setFallback(toFriendly(err).message);
      setNeedsUser(true);
      return;
    }
    showError(toFriendly(err));
    onClose();
  };

  useEffect(() => {
    call('repo:authOptions', { repoId, purpose: 'fetch' }).then(setOptions).catch(fail);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [repoId]);

  // No default credential to use on its own (encrypted key, missing App key, nothing preselected): ask.
  useEffect(() => {
    if (!options || auth.input) return;
    const t = window.setTimeout(() => {
      started.current = true;
      setNeedsUser(true);
    }, SIGN_IN_WAIT_MS);
    return () => window.clearTimeout(t);
  }, [options, auth.input]);

  useEffect(() => {
    const input = auth.input;
    if (!input || started.current) return;
    started.current = true;
    void (async () => {
      toast('Pulling…', 'info');
      try {
        const p = await call('pull:prepare', { repoId, auth: input });
        if (p.report.status !== 'NO_ISSUES_DETECTED') {
          // The dialog runs its own fetch and shows the findings for review.
          await call('pull:cancel', { repoId, reviewId: p.reviewId }).catch(() => undefined);
          toast('The security scan flagged incoming changes — review before pulling', 'warning');
          setNeedsUser(true);
          return;
        }
        const r = await call('pull:execute', { repoId, reviewId: p.reviewId, strategy: p.canFastForward ? 'ff-only' : 'merge', acknowledgedRisk: false });
        const n = p.commits.length;
        if (r.outcome === 'conflicts') toast('The pull stopped on conflicts', 'warning');
        else if (r.outcome === 'up-to-date') toast('Already up to date');
        else toast(`Pulled ${n} commit${n === 1 ? '' : 's'} from ${p.upstream} into ${p.branch}`);
        onDone(r);
      } catch (err) {
        fail(err);
      }
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [auth.input]);

  if (needsUser) return <PullDialog direct repoId={repoId} onClose={onClose} onDone={onDone} fallback={fallback} />;
  if (!options) return null;
  // Never shown: the picker is what resolves the repository's default sign-in.
  return (
    <div hidden>
      <AuthMethodPicker
        options={options.authOptions}
        githubApp={options.githubApp}
        savedSshKey={options.savedSshKey}
        repoId={repoId}
        purpose="fetch"
        remoteOwnerRepo={ownerRepoFromUrl(options.remoteUrl)}
        canSave={!!repo?.settings.allowSavedCredentials && !!info?.encryptionAvailable}
        onChange={setAuth}
      />
    </div>
  );
}
