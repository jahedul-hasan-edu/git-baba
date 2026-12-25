import { expect, fn, waitFor } from 'storybook/test';
import { backend, inApp, repo } from '../../../.storybook/backend';
import { commits } from '../../../.storybook/git';
import preview from '../../../.storybook/preview';
import { withToasts } from '../../../.storybook/toasts';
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

export const NothingToPush = meta.story({
  beforeEach: () => backend({ 'push:prepare': { ...review, commits: [] } }),
  play: async ({ args, canvas }) => {
    await waitFor(() => expect(canvas.getByText('Nothing to push')).toBeVisible());
    await expect(args.onClose).toHaveBeenCalledOnce();
  },
});
