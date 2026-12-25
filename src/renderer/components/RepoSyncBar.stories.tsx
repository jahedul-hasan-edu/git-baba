import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, inApp, repo, status } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { RepoSyncBar } from './RepoSyncBar';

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
