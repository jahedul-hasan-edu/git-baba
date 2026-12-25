import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, inApp, pending, repo } from '../../../.storybook/backend';
import { expectBusyAfter, expectLoader } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { MergeBranchesDialog } from './BranchMergeDialog';

const merge = {
  confirmationId: 'c1', source: 'feature/login-form', target: 'main', sourceOid: '4f2a91c07be1', targetOid: '81bd0e3c07be', currentBranch: 'main', state: 'fast-forward' as const, mergeBase: '81bd0e3c07be', sourceOnly: 1, targetOnly: 0,
  commits: [{ hash: '4f2a91c07be1', shortHash: '4f2a91c', author: 'Octo Dev', email: 'octo@example.com', date: hoursAgo(2), subject: 'Validate the email field' }],
  files: [{ path: 'src/login/Form.tsx', status: 'M' }], predictedConflicts: [], dirtyFiles: [], remote: null, sourceRemote: null, issues: [], suggestedBridge: 'merge/login-form', authOptions: [], savedSshKey: null, account: { id: 'a1', login: 'octo-dev' },
};

const meta = preview.meta({
  component: MergeBranchesDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '480px' } } },
  args: { repoId: repo.id, source: 'feature/login-form', target: 'main', onClose: fn(), onDone: fn() },
  beforeEach: () => backend({ 'git:mergePreview': merge, 'git:mergeExecute': pending, 'git:fetch': pending, 'git:fastForwardBranch': pending }),
});

export const Default = meta.story({
  play: async ({ canvasElement }) => {
    await expect(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Merge' })).toBeVisible();
  },
});

/** The target is behind its remote: it can be updated from here first. */
export const UpdatingTarget = meta.story({
  beforeEach: () =>
    backend({
      'git:mergePreview': {
        ...merge,
        remote: { name: 'origin', url: 'https://github.com/acme/harbor.git', remoteBranch: 'main', trackingExists: true, behindRemote: 3, canFastForward: true },
        issues: [{ id: 'behind', category: 'remote' as never, severity: 'warning', title: 'main is behind origin', explanation: '3 commits on origin/main are not here yet.', fix: 'fast-forward-target' }],
      },
      'git:fastForwardBranch': pending,
    }),
  play: async ({ canvasElement, userEvent }) => {
    const button = await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Fix: update main from remote' });
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button), 'Updating main');
  },
});

/** The dialog steps aside while it merges. */
export const Merging = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const button = await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Merge into main' });
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button), 'Merging feature/login-form into main');
  },
});

export const Checking = meta.story({
  beforeEach: () => backend({ 'git:mergePreview': pending }),
  play: async ({ canvasElement }) => {
    await expectLoader(canvasElement.ownerDocument.body, 'Checking both branches');
  },
});
