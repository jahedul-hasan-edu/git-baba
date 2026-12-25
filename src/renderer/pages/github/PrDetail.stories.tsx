import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, inApp, pending, repo } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import { ghContext, metadata, pullRequest } from '../../../../.storybook/github';
import preview from '../../../../.storybook/preview';
import { PrDetail } from './PrDetail';

const check = { id: 'c1', kind: 'check-run' as const, name: 'unit tests', workflow: 'CI', status: 'failed' as const, rawStatus: 'completed', conclusion: 'failure', startedAt: hoursAgo(2), completedAt: hoursAgo(2), detailsUrl: null, jobId: 11, runId: 7, isRequired: true };
const checks = { ref: pullRequest.headRefOid, oid: pullRequest.headRefOid, headline: 'Validate the email field', date: hoursAgo(2), state: 'SUCCESS', checks: [] };

const meta = preview.meta({
  component: PrDetail,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen' },
  args: { repoId: repo.id, ctx: ghContext, metadata, number: pullRequest.number, onBack: fn(), onMetadataChanged: fn() },
  beforeEach: () => backend({ 'gh:prDetails': pullRequest, 'gh:refChecks': checks, 'gh:labelGates': [], 'gh:prSubmitReview': pending }),
});

export const ReadyToMerge = meta.story({
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: 'Squash and merge' })).toBeEnabled();
  },
});

export const ChecksFailing = meta.story({
  beforeEach: () => backend({ 'gh:prDetails': { ...pullRequest, checks: 'FAILURE', mergeStateStatus: 'BLOCKED', checksSummary: { total: 4, passed: 3, failed: 1, pending: 0 } }, 'gh:refChecks': { ...checks, state: 'FAILURE', checks: [check] }, 'gh:labelGates': [], 'gh:runAction': pending }),
  play: async ({ canvas, userEvent }) => {
    const [button] = await canvas.findAllByRole('button', { name: 'Re-run' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const Approving = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByTitle('Review changes'));
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Review' }));
    const button = dialog.getAllByRole('button', { name: 'Approve' }).at(-1)!;
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
