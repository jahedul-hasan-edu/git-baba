import { expect, fn, waitFor } from 'storybook/test';
import { backend, hoursAgo, inWindow, repo } from '../../../.storybook/backend';
import { ghContext } from '../../../.storybook/github';
import preview from '../../../.storybook/preview';
import { RepoNav } from './RepoNav';

const tree = { head: '4f2a91c07be1', bare: false, locked: false, prunable: false, changes: 0, date: hoursAgo(2) };

const meta = preview.meta({
  component: RepoNav,
  tags: ['ai-generated'],
  decorators: [inWindow],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '560px' } } },
  args: { tab: 'changes', onPick: fn(), pullsLabel: 'Pull requests', pipelinesLabel: 'Actions', conflictCount: 0, showConflicts: false, locked: false, branch: 'feature/login-form' },
  beforeEach: () =>
    backend({
      'gh:context': ghContext,
      'git:worktrees': [
        { ...tree, path: repo.path, branch: 'feature/login-form', main: true, current: true },
        { ...tree, path: 'C:\\work\\harbor-search', branch: 'feature/search', main: false, current: false },
      ],
    }),
});

/** Opening Pull requests lands on the open ones. */
export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: /^Pull requests/ }));
    await expect(args.onPick).toHaveBeenCalledWith('pulls');
    await waitFor(() => expect(canvas.getByRole('button', { name: 'Merged' })).toBeVisible());
  },
});

/** Narrow windows: the same pages as icons, each with its name. */
export const Collapsed = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Collapse sidebar' }));
    await userEvent.click(await canvas.findByRole('button', { name: 'Code explorer' }));
    await expect(args.onPick).toHaveBeenCalledWith('code');
    await expect(canvas.getByRole('button', { name: 'Expand sidebar' })).toBeEnabled();
  },
});

export const Conflicts = meta.story({ args: { tab: 'conflicts', showConflicts: true, conflictCount: 2 } });

/** Another account has to be used first. */
export const Locked = meta.story({
  args: { locked: true },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: 'Code explorer' })).toBeDisabled();
  },
});
