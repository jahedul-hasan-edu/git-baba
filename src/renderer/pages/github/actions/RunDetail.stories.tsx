import { expect, fn, waitFor } from 'storybook/test';
import { job, jobLogs, run } from '../../../../../.storybook/actions';
import { backend, hoursAgo, inApp, repo } from '../../../../../.storybook/backend';
import preview from '../../../../../.storybook/preview';
import { RunDetail } from './RunDetail';

const meta = preview.meta({
  component: RunDetail,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '680px' } } },
  args: { repoId: repo.id, runId: run.id, canWrite: true, tags: [], onBack: fn(), onChanged: fn() },
  beforeEach: () => backend({ 'gh:runJobs': { run, jobs: [job] }, 'gh:jobLogs': jobLogs, 'gh:jobAnnotations': [] }),
});

export const Failed = meta.story({
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: /Re-run failed jobs/ })).toBeEnabled();
  },
});

export const Running = meta.story({
  beforeEach: () => backend({ 'gh:runJobs': { run: { ...run, status: 'in_progress', conclusion: null, startedAt: hoursAgo(0.05), durationMs: null }, jobs: [{ ...job, status: 'in_progress', conclusion: null, startedAt: hoursAgo(0.05), completedAt: null, steps: [] }] }, 'gh:jobAnnotations': [] }),
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByText('The log appears here when this job finishes.')).toBeVisible());
  },
});
