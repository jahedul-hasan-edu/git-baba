import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, inApp, pending, repo } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import preview from '../../../../.storybook/preview';
import { AddWorktreeDialog } from './WorktreePanel';

const meta = preview.meta({
  component: AddWorktreeDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '480px' } } },
  args: {
    repoId: repo.id,
    repoPath: repo.path,
    repoName: repo.name,
    branches: [
      { name: 'feature/login-form', current: true, remote: false, oid: '4f2a91c', subject: 'Validate the email field', date: hoursAgo(2) },
      { name: 'main', current: false, remote: false, oid: '81bd0e3', subject: 'Release 2.3', date: hoursAgo(30) },
    ],
    taken: new Set(['feature/login-form']),
    initial: {},
    onClose: fn(),
    onDone: fn(),
  },
  beforeEach: () => backend({ 'git:worktreeAdd': pending }),
});

export const Creating = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const button = await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Create worktree' });
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const NewBranch = meta.story({
  args: { initial: { create: true } },
  play: async ({ canvasElement }) => {
    await expect(await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Create worktree' })).toBeDisabled();
  },
});
