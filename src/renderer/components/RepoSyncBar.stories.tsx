import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, inApp, pending, repo, status } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { setNavMode } from '../services/navMode';
import { RepoSyncBar } from './RepoSyncBar';

const branch = { current: false, remote: false, oid: '81bd0e3', subject: 'Release 2.3', date: hoursAgo(30) };
const tree = { head: '4f2a91c07be1', bare: false, locked: false, prunable: false, changes: 0, date: hoursAgo(2) };

/** The main folder is on feature/login-form, a second worktree on feature/search. */
const withWorktrees = {
  'gh:remoteAhead': { upstream: 'origin/feature/login-form', incoming: 0 },
  'git:stashList': [],
  'git:branches': [
    { ...branch, name: 'feature/login-form', current: true },
    { ...branch, name: 'feature/search' },
    { ...branch, name: 'main' },
    { ...branch, name: 'tray-icon' },
  ],
  'git:worktrees': [
    { ...tree, path: repo.path, branch: 'feature/login-form', main: true, current: true },
    { ...tree, path: 'C:\\work\\harbor-search', branch: 'feature/search', main: false, current: false },
  ],
};

const meta = preview.meta({
  component: RepoSyncBar,
  tags: ['ai-generated'],
  decorators: [
    (Story) => (
      <div className="ah-deck">
        <Story />
      </div>
    ),
    inApp,
  ],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '420px' } } },
  args: { repoId: repo.id, isGitHub: true, hasRemote: true, status, loading: false, inOperation: false, disabled: false, onRefresh: fn(), onFetch: fn(), onPull: fn(), onPullReview: fn(), onPush: fn() },
  beforeEach: () =>
    backend({
      'gh:remoteAhead': { upstream: 'origin/feature/login-form', incoming: 0 },
      'git:worktrees': [],
      'git:branches': [
        { name: 'feature/login-form', current: true, remote: false, oid: '4f2a91c', subject: 'Validate the email field', date: hoursAgo(2) },
        { name: 'main', current: false, remote: false, oid: '81bd0e3', subject: 'Release 2.3', date: hoursAgo(30) },
        { name: 'fix/tray-icon', current: false, remote: false, oid: 'c07be14', subject: 'Redraw the tray icon', date: hoursAgo(75) },
      ],
      'git:stashList': [
        { index: 0, ref: 'stash@{0}', message: 'On feature/login-form: half-done password field' },
        { index: 1, ref: 'stash@{1}', message: 'WIP on main: 81bd0e3 Release 2.3' },
      ],
    }),
});

export const UpToDate = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Fetch' }));
    await expect(args.onFetch).toHaveBeenCalledOnce();
  },
});

export const ToPullAndPush = meta.story({ args: { status: { ...status, ahead: 2, behind: 4 } } });

export const NotPublished = meta.story({ args: { status: { ...status, upstream: null } } });

/** Dropping a stash asks first, as it does in the repository rail. */
export const DroppingStash = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: /login-form/ }));
    await userEvent.click(await canvas.findByRole('button', { name: /Stash/ }));
    const [drop] = await canvas.findAllByTitle('Drop this stash');
    drop.focus();
    await userEvent.keyboard('{Enter}');
    const dialog = await within(canvasElement.ownerDocument.body).findByRole('alertdialog', { name: 'Drop stash' });
    await waitFor(() => expect(within(dialog).getByRole('button', { name: 'Cancel' })).toHaveFocus());
    // The stash list stays open behind it and must not cover it.
    const { left, top, width } = dialog.getBoundingClientRect();
    await waitFor(() => expect(dialog.contains(document.elementFromPoint(left + width / 2, top + 8))).toBe(true));
  },
});

/** Apply, Pop and Drop show on hover, and also when the keyboard reaches them. */
export const StashActionsByKeyboard = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: /login-form/ }));
    await userEvent.click(await canvas.findByRole('button', { name: /Stash/ }));
    const [apply] = await canvas.findAllByRole('button', { name: 'Apply' });
    canvas.getByRole('button', { name: '←' }).focus();
    while (document.activeElement !== apply) await userEvent.tab();
    await waitFor(() => expect(getComputedStyle(apply.parentElement!).opacity).toBe('1'));
  },
});

/** Branch mode lists the branches without a worktree, Worktree mode the ones with. Changing it shows the right ones at once, before Git answers again. */
export const SwitchingMode = meta.story({
  beforeEach: () => {
    backend(withWorktrees);
    setNavMode('branch');
    return () => setNavMode('branch');
  },
  play: async ({ canvas, userEvent }) => {
    const trigger = await canvas.findByRole('button', { name: /login-form/ });
    const listed = () => canvas.queryAllByRole('option').map((row) => row.title);
    await userEvent.click(trigger);
    await waitFor(() => expect(listed()).toEqual(['main', 'tray-icon']));
    await userEvent.click(trigger);

    // From here on Git never answers: only what the dropdown already knows can show.
    backend({ ...withWorktrees, 'git:branches': pending, 'git:worktrees': pending });
    setNavMode('worktree');
    await userEvent.click(trigger);
    await expect(listed()).toEqual(['feature/login-form', 'feature/search']);
    await expect(canvas.getByRole('button', { name: 'Create worktree' })).toBeInTheDocument();
    await userEvent.click(trigger);

    setNavMode('branch');
    await userEvent.click(trigger);
    await expect(listed()).toEqual(['main', 'tray-icon']);
    await expect(canvas.getByRole('button', { name: 'Create branch' })).toBeInTheDocument();
  },
});

/** Opened before the first read is done: it says so, instead of "No branches". */
export const ReadingBranches = meta.story({
  beforeEach: () => backend({ ...withWorktrees, 'git:branches': pending }),
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: /login-form/ }));
    await expect(await canvas.findByText('Reading the branches')).toBeInTheDocument();
    await expect(canvas.queryByText('No branches')).toBeNull();
  },
});

export const BranchesNotRead = meta.story({
  beforeEach: () => backend({ ...withWorktrees, 'git:branches': () => Promise.reject(new Error('fatal: not a git repository')) }),
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: /login-form/ }));
    const retry = await canvas.findByRole('button', { name: 'Try again' });
    await expect(canvas.queryByText('No branches')).toBeNull();
    backend(withWorktrees);
    await userEvent.click(retry);
    const row = await canvas.findByRole('option', { name: /tray-icon/ });
    await waitFor(() => expect(row).toBeVisible());
    await expect(canvas.queryByRole('button', { name: 'Try again' })).toBeNull();
  },
});
