import { expect, waitFor } from 'storybook/test';
import { backend, hoursAgo, inApp, pending, repo } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { MissingWorktree } from './MissingWorktree';

const gone = { ...repo, id: 'r2', name: 'harbor-search', path: 'C:\\work\\harbor-search', exists: false, worktreeOf: repo.id, worktreeBranch: 'feature/search' };

const meta = preview.meta({
  component: MissingWorktree,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen' },
  args: { repo: gone },
  beforeEach: () =>
    backend({
      'repo:list': [repo, gone],
      'git:branches': [
        { name: 'main', current: true, remote: false, oid: '81bd0e3', subject: 'Release 2.3', date: hoursAgo(30) },
        { name: 'feature/search', current: false, remote: false, oid: 'c07be14', subject: 'Index the file names', date: hoursAgo(9) },
      ],
      'git:worktrees': [],
      'git:worktreeRestore': pending,
      'repo:remove': pending,
    }),
});

export const Recreating = meta.story({
  play: async ({ canvas, userEvent }) => {
    const button = await canvas.findByRole('button', { name: 'Recreate worktree' });
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const Removing = meta.story({
  play: async ({ canvas, userEvent }) => {
    const button = await canvas.findByRole('button', { name: 'Remove' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
