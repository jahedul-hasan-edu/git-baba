import { expect, fn, waitFor } from 'storybook/test';
import { backend, hoursAgo, inApp, repo } from '../../../../../.storybook/backend';
import { metadata, pullRequest } from '../../../../../.storybook/github';
import preview from '../../../../../.storybook/preview';
import type { PrCheck } from '../../../../shared/github';
import { ChecksSecurity } from './ChecksSecurity';

const check: PrCheck = { id: 'c1', kind: 'check-run', name: 'unit tests', workflow: 'CI', status: 'failed', rawStatus: 'completed', conclusion: 'failure', startedAt: hoursAgo(2.1), completedAt: hoursAgo(2), detailsUrl: null, jobId: 11, runId: 7, isRequired: true };
const checks = { ref: pullRequest.headRefOid, oid: pullRequest.headRefOid, headline: 'Validate the email field', date: hoursAgo(2), state: 'FAILURE', checks: [check, { ...check, id: 'c2', name: 'lint', status: 'passed' as const, conclusion: 'success' }] };

const meta = preview.meta({
  component: ChecksSecurity,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { docs: { story: { inline: false, height: '520px' } } },
  args: { repoId: repo.id, pr: pullRequest, metadata, canWrite: true, initialCommit: null, onChanged: fn() },
  beforeEach: () => backend({ 'gh:refChecks': checks, 'gh:labelGates': [], 'gh:prCommits': { commits: [], endCursor: null, hasNextPage: false, total: 0 } }),
});

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('radio', { name: 'Failed 1' }));
    await expect(canvas.queryByText('lint')).toBeNull();
    await userEvent.click(canvas.getByRole('radio', { name: 'Security 0' }));
    await waitFor(() => expect(canvas.getByText('Nothing matches this filter.')).toBeVisible());
  },
});

export const NoChecks = meta.story({ beforeEach: () => backend({ 'gh:refChecks': { ...checks, state: null, checks: [] }, 'gh:labelGates': [], 'gh:prCommits': { commits: [], endCursor: null, hasNextPage: false, total: 0 } }) });

export const Running = meta.story({
  beforeEach: () =>
    backend({
      'gh:refChecks': {
        ...checks,
        state: 'PENDING',
        checks: [
          { ...check, status: 'running' as const, rawStatus: 'in_progress', conclusion: null, completedAt: null },
          { ...check, id: 'c2', name: 'lint', status: 'pending' as const, rawStatus: 'queued', conclusion: null, startedAt: null, completedAt: null },
        ],
      },
      'gh:labelGates': [],
      'gh:prCommits': { commits: [], endCursor: null, hasNextPage: false, total: 0 },
    }),
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByText('Checks running')).toBeVisible());
  },
});
