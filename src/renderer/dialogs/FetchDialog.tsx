import { useEffect, useRef, useState } from 'react';
import type { AuthContext, AuthInput, FriendlyError } from '../../shared/types';
import { AuthMethodPicker, type AuthSelection } from '../components/AuthMethodPicker';
import { call, toFriendly } from '../services/api';
import { logError } from '../services/errorLog';
import { ownerRepoFromUrl } from '../services/format';
import { useApp } from '../state/AppState';

/**
 * Fetch, with no window. The credential is the one this repository is set up with (saved "Sign in as", or the
 * method chosen in Settings → Security & Access); with nothing configured, the repository's account signs in.
 * Progress and the outcome show as snackbars; problems also go to Logs.
 */
export function FetchDialog({ repoId, onClose, onDone }: { repoId: string; onClose: () => void; onDone: () => void }) {
  const { repos, info, toast } = useApp();
  const repo = repos.find((r) => r.id === repoId);
  const configured = !!repo?.settings.signIn;
  const [options, setOptions] = useState<(AuthContext & { remoteUrl: string | null }) | null>(null);
  const [auth, setAuth] = useState<AuthSelection>({ input: null, summary: '' });
  const started = useRef(false);

  const fail = (e: FriendlyError) => {
    logError('Fetch', e);
    toast(`Fetch didn't go through — ${e.title.replace(/\.$/, '')}. See Logs for details.`, 'warning');
    onClose();
  };

  const run = async (input: AuthInput) => {
    started.current = true;
    toast('Fetching…', 'info');
    try {
      const res = await call('git:fetch', { repoId, auth: input });
      toast(`Fetched from ${res.remote}. Your files were not changed.`, 'success');
      onDone();
    } catch (err) {
      fail(toFriendly(err));
    }
  };

  // A saved "Sign in as": fetch with it right away.
  useEffect(() => {
    if (configured && !started.current) void run({ method: 'configured' } as AuthInput);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Otherwise the picker (not shown) settles on the repository's method, or its account.
  useEffect(() => {
    if (configured) return;
    call('repo:authOptions', { repoId, purpose: 'fetch' })
      .then(setOptions)
      .catch((err) => fail(toFriendly(err)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [repoId, configured]);
  useEffect(() => {
    if (!configured && auth.input && !started.current) void run(auth.input);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [auth.input]);
  // Nothing usable without asking: say where to set it up.
  useEffect(() => {
    if (configured || !options) return;
    const timer = window.setTimeout(() => {
      if (started.current) return;
      started.current = true;
      fail({
        code: 'no-sign-in',
        title: 'No sign-in method for this repository',
        message: 'Fetch needs a way to sign in that works without asking (for example an SSH key passphrase or a GitHub App key file is required).',
        reasons: ['No sign-in method is configured for this repository, and its account could not be used on its own.'],
        actions: [],
      });
    }, 6000);
    return () => window.clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [configured, options]);

  if (configured || !options) return null;
  return (
    <div style={{ display: 'none' }} aria-hidden>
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
