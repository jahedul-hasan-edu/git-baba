import { expect, waitFor } from 'storybook/test';
import { job, jobLogs, run } from '../../../../../.storybook/actions';
import { backend, inApp, repo } from '../../../../../.storybook/backend';
import preview from '../../../../../.storybook/preview';
import { StepLogs } from './StepLogs';

const meta = preview.meta({
  component: StepLogs,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { repoId: repo.id, runId: run.id, job, now: Date.now() },
  beforeEach: () => backend({ 'gh:jobLogs': jobLogs, 'gh:jobAnnotations': [] }),
});

export const Default = meta.story();

/** The number of matches sits in the search field, next to Clear. */
export const Searching = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(await canvas.findByRole('searchbox'), 'failed');
    await waitFor(() => expect(canvas.getByText('1/1')).toBeVisible());
    await userEvent.click(canvas.getByRole('button', { name: 'Clear' }));
    await expect(canvas.getByRole('searchbox')).toHaveValue('');
  },
});

/** GitHub gives the log only once the whole job has finished. */
export const Running = meta.story({
  args: { job: { ...job, status: 'in_progress', conclusion: null, completedAt: null, steps: [job.steps[0], { ...job.steps[1], status: 'in_progress', conclusion: null, completedAt: null }] } },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Expand all' }));
    await waitFor(() => expect(canvas.getByText(/log opens here once the job has finished/)).toBeVisible());
    await expect(canvas.getByLabelText('In progress').querySelector('.ui-baba-mini')).toBeInTheDocument();
  },
});
