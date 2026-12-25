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
