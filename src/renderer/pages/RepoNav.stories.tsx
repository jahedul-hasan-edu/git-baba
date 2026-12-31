import { expect, fn, waitFor } from 'storybook/test';
import { backend, hoursAgo, inWindow, repo } from '../../../.storybook/backend';
import { ghContext } from '../../../.storybook/github';
import preview from '../../../.storybook/preview';
import { forgetNav } from '../services/navMode';
import { RepoNav } from './RepoNav';

const tree = { head: '4f2a91c07be1', bare: false, locked: false, prunable: false, changes: 0, date: hoursAgo(2) };

const unfolded = (nav: HTMLElement) => [...nav.querySelectorAll('.rn-group[aria-expanded="true"] .rn-label')].map((label) => label.textContent);
const selected = (nav: HTMLElement) => nav.querySelector('.rn-subitem.on')?.closest('.rn-sub')?.previousElementSibling?.querySelector('.rn-label')?.textContent;

const meta = preview.meta({
  component: RepoNav,
  tags: ['ai-generated'],
  decorators: [inWindow],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '560px' } } },
  args: { tab: 'changes', onPick: fn(), pullsLabel: 'Pull requests', pipelinesLabel: 'Actions', conflictCount: 0, showConflicts: false, locked: false, branch: 'feature/login-form' },
  beforeEach: () => {
    backend({
      'gh:context': ghContext,
      'git:worktrees': [
        { ...tree, path: repo.path, branch: 'feature/login-form', main: true, current: true },
        { ...tree, path: 'C:\\work\\harbor-search', branch: 'feature/search', main: false, current: false },
      ],
    });
    // Without the app around it, the sidebar has no repository of its own to remember.
    return () => forgetNav('');
  },
});

/** A repository opened for the first time: only Branch is unfolded, with its history selected. */
export const FirstTime = meta.story({
  play: async ({ canvas }) => {
    const nav = await canvas.findByRole('navigation', { name: 'Repository' });
    await waitFor(() => expect(nav.querySelector('.rn-n')).toHaveTextContent('2'));
    await expect(unfolded(nav)).toEqual(['Branch']);
    await expect(selected(nav)).toBe('Branch');
  },
});

/** The same in a worktree’s folder: Worktree is unfolded in place of Branch. */
export const InWorktree = meta.story({
  args: { branch: 'feature/search' },
  beforeEach: () =>
    backend({
      'gh:context': ghContext,
      'git:worktrees': [
        { ...tree, path: 'C:\\work\\harbor-main', branch: 'main', main: true, current: false },
        { ...tree, path: repo.path, branch: 'feature/search', main: false, current: true },
      ],
    }),
  play: async ({ canvas }) => {
    const nav = await canvas.findByRole('navigation', { name: 'Repository' });
    await waitFor(() => expect(unfolded(nav)).toEqual(['Worktree']));
    await expect(selected(nav)).toBe('Worktree');
  },
});

/** Opening Pull requests lands on the open ones. */
export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: /^Pull requests/ }));
    await expect(args.onPick).toHaveBeenCalledWith('pulls');
    await waitFor(() => expect(canvas.getByRole('button', { name: 'Merged' })).toBeVisible());
  },
});

/** A narrow window starts with the icons and can be opened; what was chosen for a wide one stays. */
export const NarrowWindow = meta.story({
  globals: { viewport: { value: 'tablet' } },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Expand sidebar' }));
    await userEvent.click(await canvas.findByRole('button', { name: 'Collapse sidebar' }));
    await expect(await canvas.findByRole('button', { name: 'Expand sidebar' })).toBeEnabled();
    await expect(localStorage.getItem('gb.repoNav.collapsed')).not.toBe('true');
  },
});

/** The same pages as icons, each with its name. */
export const Collapsed = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Collapse sidebar' }));
    await userEvent.click(await canvas.findByRole('button', { name: 'Explorer' }));
    await expect(args.onPick).toHaveBeenCalledWith('code');
    await expect(canvas.getByRole('button', { name: 'Expand sidebar' })).toBeEnabled();
  },
});

export const Conflicts = meta.story({ args: { tab: 'conflicts', showConflicts: true, conflictCount: 2 } });

/** Another account has to be used first. */
export const Locked = meta.story({
  args: { locked: true },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: 'Explorer' })).toBeDisabled();
  },
});
