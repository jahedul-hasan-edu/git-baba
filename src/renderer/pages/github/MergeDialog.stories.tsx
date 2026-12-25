import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending, signedInRepo } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import preview from '../../../../.storybook/preview';
import { MergeDialog } from './MergeDialog';

const report = {
  prNumber: 128, title: 'Add the login form', headOid: '4f2a91c07be1', baseRefName: 'main', headRefName: 'feature/login-form', state: 'OPEN' as const,
  requirements: [
    { id: 'checks', label: 'Checks', state: 'passed' as const, detail: '4 of 4 passed' },
    { id: 'reviews', label: 'Reviews', state: 'passed' as const, detail: '1 approval' },
  ],
  rules: [], rulesReadable: true, mergeMethods: { merge: true, squash: true, rebase: false }, defaultMethod: 'squash' as const, summary: 'passed' as const, authOptions: [], account: 'octo-dev', githubApp: null,
};

const meta = preview.meta({
  component: MergeDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '520px' } } },
  args: { repoId: signedInRepo.id, number: 128, onClose: fn(), onMerged: fn() },
  beforeEach: () => backend({ 'repo:list': [signedInRepo], 'gh:preMerge': report, 'gh:merge': pending }),
});

export const Ready = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const button = await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Merge' });
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

/** GitHub has the final say, so merging stays possible. */
export const RequirementNotMet = meta.story({
  beforeEach: () => backend({ 'repo:list': [signedInRepo], 'gh:preMerge': { ...report, summary: 'failed', requirements: [report.requirements[1], { id: 'checks', label: 'Checks', state: 'failed', detail: '1 of 4 failed' }] } }),
  play: async ({ canvasElement }) => {
    await expect(await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Merge anyway' })).toBeEnabled();
  },
});

export const Checking = meta.story({
  beforeEach: () => backend({ 'repo:list': [signedInRepo], 'gh:preMerge': pending }),
  play: async ({ canvasElement }) => {
    await waitFor(() => expect(within(canvasElement.ownerDocument.body).getByText('Checking the current GitHub state')).toBeVisible());
  },
});
