import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, inApp, pending, repo } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import preview from '../../../../.storybook/preview';
import { SyncDialog } from './WorktreeSync';

const base = { name: 'main', ref: 'origin/main', behind: 4, ahead: 1, authors: [{ name: 'Sam Lee', count: 3 }, { name: 'Octo Dev', count: 1 }], latest: { subject: 'Release 2.3', date: hoursAgo(5), author: 'Sam Lee' } };
const worktree = { path: 'C:\\work\\harbor-search', branch: 'feature/search', head: 'c07be1481bd0', main: false, current: false, bare: false, locked: false, prunable: false, changes: 0, drift: { base, baseChosen: false } };

const meta = preview.meta({
  component: SyncDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '560px' } } },
  args: { repoId: repo.id, worktrees: [worktree], source: 'base', branches: [], onClose: fn(), onChanged: fn(), onOpen: fn() },
  beforeEach: () => backend({ 'git:worktreeSync': pending }),
});

export const Updating = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const button = await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Bring changes in' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const SeveralWorktrees = meta.story({
  args: { worktrees: [worktree, { ...worktree, path: 'C:\\work\\harbor-tray', branch: 'fix/tray-icon' }] },
  play: async ({ canvasElement }) => {
    await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Update 2 worktrees' });
  },
});

/** One after the other: Baba is at the one it works on. */
export const UpdatingSeveral = meta.story({
  args: SeveralWorktrees.composed.args,
  play: async ({ canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog'));
    await userEvent.click(await dialog.findByRole('button', { name: 'Update 2 worktrees' }));
    await waitFor(() => expect(dialog.getByText('updating')).toBeVisible());
    await expect(dialog.getByText('waiting')).toBeVisible();
  },
});
