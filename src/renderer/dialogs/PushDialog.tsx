import { useEffect, useRef, useState } from 'react';
import type { AuthInput, FriendlyError, PushPreview } from '../../shared/types';
import { AuthMethodPicker, type AuthSelection } from '../components/AuthMethodPicker';
import { call, toFriendly } from '../services/api';
import { ownerRepoFromUrl } from '../services/format';
import { useApp } from '../state/AppState';
import { logError } from '../services/errorLog';

/** A one-line, human reason for the snackbar; the full story goes to Logs. */
function pushProblem(e: FriendlyError): string {
  const v = e.pushRules?.violations[0];
  if (v) return `GitHub didn't accept the push: ${v.title.replace(/\.$/, '').toLowerCase()}. See Logs for details.`;
  return `Push didn't go through — ${e.title.replace(/\.$/, '')}. See Logs for details.`;
}

interface Props {
  repoId: string;
  onClose: () => void;
  onDone: () => void;
  onRequestPull?: () => void;
}

/**
 * Push, with no window. The credential is the one this repository is set up with (saved "Sign in as", or the
 * method chosen in Settings → Security & Access); with nothing configured, the repository's account signs in.
 * Progress and the outcome show as snackbars; problems also go to Logs.
 */
export function PushDialog({ repoId, onClose, onDone }: Props) {
  const { repos, info, setPrDraft, setRepoTab, toast } = useApp();
  const repo = repos.find((r) => r.id === repoId);
  const [preview, setPreview] = useState<PushPreview | null>(null);
  const [auth, setAuth] = useState<AuthSelection>({ input: null, summary: '' });
  const configured = !!repo?.settings.signIn;
  const started = useRef(false);

  useEffect(() => {
    let live = true;
    call('push:prepare', { repoId })
      .then((p) => live && setPreview(p))
      .catch((err) => {
        if (!live) return;
        const friendly = toFriendly(err);
        logError('Push', friendly);
        toast(`Can't push right now — ${friendly.title.replace(/\.$/, '')}. See Logs for details.`, 'warning');
        onClose();
      });
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [repoId]);

  const run = async (p: PushPreview, input: AuthInput) => {
    started.current = true;
    if (!p.commits.length && !p.isNewRemoteBranch) {
      toast('Nothing to push', 'info');
      return onClose();
    }
    const n = p.commits.length;
    toast(p.isNewRemoteBranch ? `Publishing ${p.branch}…` : `Pushing ${n} commit${n === 1 ? '' : 's'}…`, 'info');
    try {
      const r = await call('push:execute', { repoId, confirmationId: p.confirmationId, auth: input });
      const where = `${p.remote}/${p.remoteBranch}`;
      const gh = repo?.github;
      const text = p.isNewRemoteBranch ? `Published ${p.branch} to ${where}` : `Pushed ${n} commit${n === 1 ? '' : 's'} to ${where}`;
      toast(
        r.tokenRevoked === false ? `${text}. The temporary token was not revoked; it expires within 1 hour` : text,
        r.tokenRevoked === false ? 'warning' : 'success',
        gh
          ? {
              label: 'Create pull request',
              run: () => {
                setPrDraft({ base: '', head: p.remoteBranch });
                setRepoTab('pulls');
              },
            }
          : undefined,
      );
      if (r.tokenRevoked === false)
        logError('Push', { code: 'token-not-revoked', title: 'Temporary token not revoked', message: `${text}, but the temporary token could not be revoked. It expires within 1 hour.`, reasons: [], actions: [] });
      onDone();
    } catch (err) {
      const friendly = toFriendly(err);
      logError('Push', friendly);
      toast(pushProblem(friendly), 'warning');
      onClose();
    }
  };

  // A saved "Sign in as": push with it right away.
  useEffect(() => {
    if (configured && preview && !started.current) void run(preview, { method: 'configured' } as AuthInput);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [configured, preview]);
  // Otherwise the picker (not shown) settles on the repository's method — the one set in Security & Access, or its account.
  useEffect(() => {
    if (!configured && preview && auth.input && !started.current) void run(preview, auth.input);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [configured, preview, auth.input]);
  // Nothing usable without asking (an SSH key passphrase, an App key file…): say where to set it up.
  useEffect(() => {
    if (configured || !preview) return;
    const timer = window.setTimeout(() => {
      if (started.current) return;
      started.current = true;
      logError('Push', {
        code: 'no-sign-in',
        title: 'No sign-in method for this repository',
        message: 'The push needs a way to sign in that works without asking (for example an SSH key with a passphrase or a GitHub App key file is required).',
        reasons: ['No sign-in method is configured for this repository, and its account could not be used on its own.'],
        actions: [],
      });
      toast("Can't push: choose how this repository signs in under Settings → Security & Access. See Logs for details.", 'warning');
      onClose();
    }, 6000);
    return () => window.clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [configured, preview]);

  if (configured || !preview) return null;
  return (
    <div style={{ display: 'none' }} aria-hidden>
      <AuthMethodPicker
        options={preview.authOptions}
        githubApp={preview.githubApp}
        savedSshKey={preview.savedSshKey}
        repoId={repoId}
        purpose="push"
        remoteOwnerRepo={ownerRepoFromUrl(preview.remoteUrl)}
        canSave={!!repo?.settings.allowSavedCredentials && !!info?.encryptionAvailable}
        onChange={setAuth}
      />
    </div>
  );
}
