import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending, repo, status } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import type { BranchSwitchPreview, SwitchFileState } from '../../shared/types';
import { ApiError } from '../services/api';
import { DeleteBranchDialog, PublishBranchDialog, SwitchBranchDialog } from './BranchDialogs';

const account = { id: 'a1', login: 'octo-dev' };

const review: BranchSwitchPreview = { confirmationId: 'c2', current: 'feature/login-form', target: 'main', targetRef: 'refs/heads/main', targetOid: '81bd0e3', targetSubject: 'Release 2.3', createsLocalFrom: null, files: [{ path: 'src/login/Form.tsx', kind: 'modified', staged: false, state: 'safe' }], canCarry: true, canReapply: true, predictionAvailable: true, recommended: 'carry' };

const meta = preview.meta({
  component: DeleteBranchDialog,
  subcomponents: { SwitchBranchDialog, PublishBranchDialog },
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } },
  args: { repoId: repo.id, branch: 'fix/tray-icon', kind: 'local', onClose: fn(), onDone: fn() },
  beforeEach: () =>
    backend({
      'git:worktrees': [],
      'git:deletePreview': {
        confirmationId: 'c1', authOptions: [], savedSshKey: null, account,
        local: { name: 'fix/tray-icon', oid: 'c07be1481bd0', current: false, merged: true, upstream: 'origin/fix/tray-icon' },
        remote: { name: 'origin', url: 'https://github.com/acme/harbor.git', branch: 'fix/tray-icon', oid: 'c07be1481bd0', isDefault: false, uniqueCommits: 2, uniqueCommitsWithLocal: 2 },
      },
      'git:deleteExecute': pending,
      'git:switchPreview': review,
      'git:switchExecute': pending,
      'git:status': status,
      'git:createBranch': pending,
      'git:publishPreview': { confirmationId: 'c3', name: 'feature/search', base: 'main', baseOid: '81bd0e3', baseSubject: 'Release 2.3', currentBranch: 'main', localExists: false, localOid: null, remote: { name: 'origin', url: 'https://github.com/acme/harbor.git' }, remoteTrackingExists: false, pendingFiles: ['src/login/Form.tsx'], canCommitPending: true, authOptions: [], savedSshKey: null, account },
    }),
});

export const Delete = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('alertdialog', { name: 'Delete branch' }));
    await waitFor(() => expect(dialog.getByRole('button', { name: 'Cancel' })).toHaveFocus());
    const button = dialog.getByRole('button', { name: 'Authenticate & delete' });
    await userEvent.click(await dialog.findByRole('checkbox', { name: /^Delete local/ }));
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

/** Commits that exist nowhere else: the name has to be typed. */
export const DeleteUnmergedOnRemote = meta.story({
  args: { kind: 'remote' },
  play: async ({ canvasElement }) => {
    const body = within(canvasElement.ownerDocument.body);
    await expect(await body.findByText(/2 commit\(s\) exist only/)).toBeVisible();
    await expect(body.getByRole('button', { name: 'Authenticate & delete' })).toBeDisabled();
  },
});

const files = (...list: [path: string, state: SwitchFileState][]) => list.map(([path, state]) => ({ path, kind: 'modified' as const, staged: false, state }));
const openSwitch = async (canvasElement: HTMLElement) => within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Switch branch' }));

/** Nothing is in the way: the changes just come along. A click on a choice switches. */
export const Switch = meta.story({
  render: (args) => <SwitchBranchDialog {...args} target="main" />,
  play: async ({ canvasElement, userEvent }) => {
    const dialog = await openSwitch(canvasElement);
    await expect(dialog.getByText('1 uncommitted file')).toBeVisible();
    const button = dialog.getByRole('button', { name: /^Bring changes as-is Recommended/ });
    await expectBusyAfter(button, () => userEvent.click(button), 'Switching to main');
  },
});

/** A file differs on the other branch: it can't come along as it is. */
export const SwitchReapply = meta.story({
  render: (args) => <SwitchBranchDialog {...args} target="main" />,
  beforeEach: () => backend({ 'git:switchPreview': { ...review, files: files(['src/pages/RepoNav.tsx', 'merges'], ['src/pages/App.tsx', 'safe'], ['README.md', 'safe']), canCarry: false, recommended: 'stash-apply' }, 'git:switchExecute': pending }),
  play: async ({ canvasElement }) => {
    const dialog = await openSwitch(canvasElement);
    await expect(dialog.getByRole('button', { name: /^Bring changes as-is Blocked: RepoNav\.tsx differs on main/ })).toBeDisabled();
    await expect(dialog.getByRole('button', { name: /^Stash, switch & re-apply Recommended/ })).toBeEnabled();
    await expect(dialog.queryByRole('button', { name: 'Show' })).toBeNull();
  },
});

/** The changes and the other branch overlap. */
export const SwitchConflicts = meta.story({
  render: (args) => <SwitchBranchDialog {...args} target="main" />,
  beforeEach: () => backend({ 'git:switchPreview': { ...review, files: files(['src/login/Form.tsx', 'conflict'], ['src/login/api.ts', 'conflict'], ['README.md', 'merges']), canCarry: false, recommended: 'stash' }, 'git:switchExecute': pending }),
  play: async ({ canvasElement }) => {
    const dialog = await openSwitch(canvasElement);
    await expect(dialog.getByText('Blocked: Form.tsx and 2 more differ on main')).toBeVisible();
    await expect(dialog.getByRole('button', { name: /^Stash, switch & re-apply 2 conflicts/ })).toBeEnabled();
    await expect(dialog.getByRole('button', { name: /^Stash & switch clean Recommended/ })).toBeEnabled();
  },
});

/** A branch that is only on the remote, and a new file that exists there too. */
export const SwitchToRemote = meta.story({
  render: (args) => <SwitchBranchDialog {...args} target="origin/release/2.4" kind="remote" />,
  beforeEach: () => {
    backend({
      'git:switchPreview': { ...review, target: 'release/2.4', targetRef: 'refs/remotes/origin/release/2.4', createsLocalFrom: 'origin/release/2.4', files: [{ path: 'docs/notes.md', kind: 'untracked', staged: false, state: 'blocked' }], canCarry: false, canReapply: false, recommended: 'stash' },
      'git:switchExecute': pending,
    });
  },
  play: async ({ canvasElement }) => {
    const dialog = await openSwitch(canvasElement);
    await expect(dialog.getByTitle('Creates the local branch release/2.4 from origin/release/2.4')).toBeVisible();
    await expect(dialog.getByRole('button', { name: /^Stash, switch & re-apply Blocked: notes\.md is already on release\/2\.4/ })).toBeDisabled();
  },
});

/** Stay here: it opens the changes to commit and switches nothing. */
export const SwitchCommitFirst = meta.story({
  render: (args) => <SwitchBranchDialog {...args} target="main" />,
  play: async ({ args, canvasElement, userEvent }) => {
    const dialog = await openSwitch(canvasElement);
    await userEvent.click(dialog.getByRole('button', { name: /^Commit first Stay here and commit the file/ }));
    await expect(args.onClose).toHaveBeenCalledOnce();
    await expect(args.onDone).not.toHaveBeenCalled();
  },
});

const used: string[] = [];

/** Git refused: the reason shows, and the next click is checked anew. */
export const SwitchFailed = meta.story({
  render: (args) => <SwitchBranchDialog {...args} target="main" />,
  beforeEach: () => {
    used.length = 0;
    let reviews = 0;
    backend({
      'git:switchPreview': () => ({ ...review, confirmationId: `review-${++reviews}` }),
      'git:switchExecute': (req: { confirmationId: string }) => {
        used.push(req.confirmationId);
        return used.length === 1
          ? Promise.reject(new ApiError({ code: 'locked', title: 'Repository in Use', message: 'Another Git process is using this repository.', reasons: [], actions: [] }))
          : { outcome: 'stashed', branch: 'main', stashRef: 'stash@{0}', conflicted: [], message: 'Switched to main. Your changes are in a stash.' };
      },
    });
  },
  play: async ({ args, canvasElement, userEvent }) => {
    const dialog = await openSwitch(canvasElement);
    await userEvent.click(dialog.getByRole('button', { name: /^Bring changes as-is/ }));
    await waitFor(() => expect(dialog.getByText(/Another Git process/)).toBeVisible());
    await expect(args.onDone).not.toHaveBeenCalled();
    await userEvent.click(dialog.getByRole('button', { name: /^Stash & switch clean/ }));
    await waitFor(() => expect(args.onDone).toHaveBeenCalledOnce());
    await expect(used).toEqual(['review-1', 'review-2']);
  },
});

/** Uncommitted changes: publishing asks where they go first. */
export const Publish = meta.story({
  render: (args) => <PublishBranchDialog {...args} name="feature/search" base="main" />,
  play: async ({ canvasElement, userEvent }) => {
    const button = await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Create only' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
