import type { DefaultSource } from '../../../shared/authDefaults';
import type { AuthMethod, SigningMethod } from '../../../shared/types';
import { ErrorPanel } from '../../components/ErrorPanel';
import { Skeleton } from '../../components/github/common';
import { useAsync } from '../../hooks/useAsync';
import { SignInSettings } from './SignInSettings';
import { call } from '../../services/api';
import { useApp } from '../../state/AppState';

export const REMOTE_LABEL: Record<AuthMethod, string> = { ssh: 'SSH key', pat: 'Personal access token', system: 'Git identity (unsigned)', 'github-app': 'GitHub App', none: 'None' };
export const SIGN_LABEL: Record<SigningMethod, string> = { none: 'Unsigned (Git identity)', gpg: 'GPG signed', ssh: 'SSH signed', x509: 'X.509 signed' };
export const SOURCE_TEXT: Record<DefaultSource, string> = {
  'github-app': 'GitHub App linked — it takes priority',
  'repo-setting': 'chosen here',
  remembered: 'already set up for this repository',
  'git-config': 'from your git config',
  default: 'nothing configured — Git identity',
};

/** Security & Access: "Sign in as" (commit / everything else). */
export function RepoAccess() {
  const { activeRepo, revision } = useApp();
  const repo = activeRepo!;
  const overview = useAsync(() => call('repo:accessOverview', { repoId: repo.id }), [repo.id, revision]);
  if (overview.error) return <ErrorPanel error={overview.error} onAction={() => void overview.reload()} available={['retry']} />;
  const o = overview.data;
  if (!o) return <Skeleton kind="settings" rows={3} label="Reading your setup" />;

  return (
    <div className="access">
      <section className="access-section">
        <SignInSettings />
      </section>
    </div>
  );
}
