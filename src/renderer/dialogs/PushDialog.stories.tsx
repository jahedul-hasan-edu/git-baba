import { expect, fn, waitFor } from 'storybook/test';
import { backend, inApp, repo, signedInRepo } from '../../../.storybook/backend';
import { commits } from '../../../.storybook/git';
import preview from '../../../.storybook/preview';
import { withToasts } from '../../../.storybook/toasts';
import { ApiError } from '../services/api';
import { PushDialog } from './PushDialog';

const review = {
  confirmationId: 'c1', repoName: 'harbor', branch: 'feature/login-form', remote: 'origin', remoteUrl: 'https://github.com/acme/harbor.git', remoteBranch: 'feature/login-form', headOid: commits[0].hash,
  commits: commits.slice(0, 2).map((c) => ({ hash: c.hash, shortHash: c.shortHash, author: 'Octo Dev', email: 'octo@example.com', date: '2026-05-04T09:00:00Z', subject: c.subject })),
  files: [], isNewRemoteBranch: false, hooksEnabled: false, uncommittedFiles: [], authOptions: [], savedSshKey: null, account: repo.account,
};

const meta = preview.meta({
  component: PushDialog,
  tags: ['ai-generated'],
  decorators: [withToasts, inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '240px' } } },
  args: { repoId: repo.id, onClose: fn(), onDone: fn() },
  beforeEach: () => backend({ 'push:prepare': review, 'push:execute': { summary: '', authDescription: 'octo-dev', tokenRevoked: null } }),
});

/** No window: the toasts tell how it goes. */
export const Pushed = meta.story({
  play: async ({ args, canvas }) => {
    await waitFor(() => expect(canvas.getByText('Pushed 2 commits · octo-dev')).toBeVisible());
    await expect(args.onDone).toHaveBeenCalledOnce();
  },
});

/** What Rust answers when GitHub refuses a push that changes a file in .github/workflows. */
const refused = new ApiError({ code: 'workflow-permission', title: 'Workflow Files Need More Access', message: 'GitHub refused the push.', reasons: [], actions: [] });

/** The repository's GitHub App may not change workflow files: the account can push instead. */
export const AppCannotChangeWorkflows = meta.story({
  beforeEach: () =>
    backend({
      'repo:list': [{ ...repo, settings: { ...repo.settings, signIn: { commit: 'account', others: 'app', appId: '1234', appKeyPath: 'C:\\keys\\harbor.pem' } } }],
      'push:prepare': review,
      'push:execute': ({ auth }) => {
        if (auth.method === 'configured') throw refused;
        return { summary: '', authDescription: 'GitHub account octo-dev', tokenRevoked: null };
      },
    }),
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Push as account' }));
    await waitFor(() => expect(canvas.getByText('Pushed 2 commits · GitHub account octo-dev')).toBeVisible());
    await expect(args.onDone).toHaveBeenCalledOnce();
  },
});

/** The account's own sign-in may not either: signing in again asks GitHub for it. */
export const AccountCannotChangeWorkflows = meta.story({
  beforeEach: () =>
    backend({
      'repo:list': [signedInRepo],
      'push:prepare': review,
      'push:execute': () => {
        throw refused;
      },
    }),
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByRole('button', { name: 'Sign in again' })).toBeVisible());
  },
});

/** Someone else pushed first: the way out is a pull, not another sign-in. */
export const RemoteIsAhead = meta.story({
  beforeEach: () =>
    backend({
      'push:prepare': review,
      'push:execute': () => {
        throw new ApiError({ code: 'push-rejected', title: 'Push Rejected — Remote Has New Commits', message: 'The remote branch contains commits you do not have locally.', reasons: [], actions: ['pull'] });
      },
    }),
  play: async ({ args, canvas }) => {
    await waitFor(() => expect(canvas.getByText(/Pull first, then push again/)).toBeVisible());
    await expect(args.onClose).toHaveBeenCalledOnce();
  },
});

export const NothingToPush = meta.story({
  beforeEach: () => backend({ 'push:prepare': { ...review, commits: [] } }),
  play: async ({ args, canvas }) => {
    await waitFor(() => expect(canvas.getByText('Nothing to push')).toBeVisible());
    await expect(args.onClose).toHaveBeenCalledOnce();
  },
});
