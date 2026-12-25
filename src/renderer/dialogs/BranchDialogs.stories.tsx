import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending, repo, status } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { DeleteBranchDialog, PublishBranchDialog, SwitchBranchDialog } from './BranchDialogs';

const account = { id: 'a1', login: 'octo-dev' };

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
      'git:switchPreview': { confirmationId: 'c2', current: 'feature/login-form', target: 'main', targetRef: 'refs/heads/main', targetOid: '81bd0e3', targetSubject: 'Release 2.3', createsLocalFrom: null, files: [{ path: 'src/login/Form.tsx', kind: 'modified', staged: false, state: 'safe' }], canCarry: true, canReapply: true, predictionAvailable: true, recommended: 'carry' },
      'git:switchExecute': pending,
      'git:status': status,
      'git:createBranch': pending,
      'git:publishPreview': { confirmationId: 'c3', name: 'feature/search', base: 'main', baseOid: '81bd0e3', baseSubject: 'Release 2.3', currentBranch: 'main', localExists: false, localOid: null, remote: { name: 'origin', url: 'https://github.com/acme/harbor.git' }, remoteTrackingExists: false, pendingFiles: ['src/login/Form.tsx'], canCommitPending: true, authOptions: [], savedSshKey: null, account },
    }),
});

export const Delete = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('alertdialog', { name: 'Delete Branch' }));
    await waitFor(() => expect(dialog.getByRole('button', { name: 'Cancel' })).toHaveFocus());
    const button = dialog.getByRole('button', { name: 'Authenticate & Delete' });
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
    await expect(body.getByRole('button', { name: 'Authenticate & Delete' })).toBeDisabled();
  },
});

export const Switch = meta.story({
  render: (args) => <SwitchBranchDialog {...args} target="main" />,
  play: async ({ canvasElement, userEvent }) => {
    const button = await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Switch to main' });
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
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
