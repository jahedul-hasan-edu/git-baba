import { expect, fn, waitFor, within } from 'storybook/test';
import type { WorktreeInfo } from '../../../shared/types';
import { hoursAgo, inApp, repo } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { WorktreeRail } from './WorktreeRail';

const make = (branch: string, h: number, more: Partial<WorktreeInfo> = {}): WorktreeInfo => ({
  path: `C:\\work\\harbor-${branch.replace('/', '-')}`, branch, head: '4f2a91c07be1', main: false, current: false, bare: false, locked: false, prunable: false, changes: 0, date: hoursAgo(h), ...more,
});
const worktrees = [
  make('main', 30, { path: repo.path, main: true, current: true }),
  make('feature/login-form', 2, { changes: 3 }),
  make('feature/search', 8),
  make('fix/tray-icon', 26, { locked: true }),
  make('fix/wrong-badge', 50),
  make('release/2.4', 90),
  make('docs/readme', 200, { prunable: true, changes: null }),
];

const meta = preview.meta({
  component: WorktreeRail,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { repoId: repo.id, repoPath: repo.path, repoName: repo.name, worktrees, loading: false, branches: [], reload: fn(), addRequest: null, clearAddRequest: fn(), onHide: fn() },
});

/** The box around the field shows the focus. The filter appears from 7 worktrees on. */
export const Filtering = meta.story({
  play: async ({ canvas, userEvent }) => {
    const field = await canvas.findByPlaceholderText('Filter');
    const idle = getComputedStyle(field.parentElement!).boxShadow;
    await userEvent.type(field, 'fix/');
    await expect(getComputedStyle(field.parentElement!).boxShadow).not.toBe(idle);
    await expect(canvas.getAllByRole('option')).toHaveLength(2);
  },
});

/** The delete button shows on hover, and also when the keyboard reaches it. */
export const DeleteByKeyboard = meta.story({
  play: async ({ canvas, userEvent }) => {
    const row = await canvas.findByRole('option', { name: /search/ });
    row.focus();
    await userEvent.tab();
    const del = within(row).getByRole('button');
    await expect(del).toHaveFocus();
    await waitFor(() => expect(getComputedStyle(del).opacity).toBe('1'));
  },
});

export const OnlyTheMainFolder = meta.story({ args: { worktrees: worktrees.slice(0, 1) } });
