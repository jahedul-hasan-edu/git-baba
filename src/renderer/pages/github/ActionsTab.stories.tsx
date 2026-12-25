import { expect, waitFor } from 'storybook/test';
import { job, run } from '../../../../.storybook/actions';
import { backend, inApp } from '../../../../.storybook/backend';
import { ghContext, metadata } from '../../../../.storybook/github';
import preview from '../../../../.storybook/preview';
import { ActionsTab } from './ActionsTab';

const passed = { ...run, id: 6, runNumber: 211, conclusion: 'success', title: 'Add the login form' };
const answers = {
  'gh:context': ghContext,
  'gh:workflows': [{ id: 1, name: 'CI', path: '.github/workflows/ci.yml', state: 'active', url: '', lastRun: run, dispatchable: true }],
  'gh:repoTags': [{ name: 'v2.3.0', sha: '81bd0e3c07be' }],
  'gh:prMetadata': metadata,
  'gh:runs': ({ status }: { status?: string }) => ({ runs: [run, passed].filter((r) => !status || r.conclusion === status), total: 2, page: 1, hasMore: false }),
};

const meta = preview.meta({
  component: ActionsTab,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '520px' } } },
  beforeEach: () => backend(answers),
});

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    await canvas.findByText('Validate the email field');
    await userEvent.click(canvas.getByRole('button', { name: /Status/ }));
    await userEvent.click(await canvas.findByRole('menuitemradio', { name: /Failed/ }));
    await waitFor(() => expect(canvas.queryByText('Add the login form')).toBeNull());
  },
});

export const NoMatch = meta.story({
  play: async ({ canvas, userEvent }) => {
    await canvas.findByText('Validate the email field');
    await userEvent.type(canvas.getByRole('searchbox'), 'zzz');
    await waitFor(() => expect(canvas.getByText('No run matches these filters.')).toBeVisible());
  },
});

export const NoRuns = meta.story({ beforeEach: () => backend({ ...answers, 'gh:runs': { runs: [], total: 0, page: 1, hasMore: false } }) });

/** Baba on the run that works, a clock on the one that waits. */
export const Running = meta.story({
  beforeEach: () => {
    const running = { ...run, status: 'in_progress', conclusion: null, durationMs: null };
    const queued = { ...running, id: 6, runNumber: 211, status: 'queued', title: 'Add the login form' };
    backend({
      ...answers,
      'gh:runs': { runs: [running, queued], total: 2, page: 1, hasMore: false },
      'gh:runJobs': { run: running, jobs: [{ ...job, status: 'in_progress', conclusion: null, completedAt: null, steps: [job.steps[0], { ...job.steps[1], status: 'in_progress', conclusion: null, completedAt: null }] }] },
    });
  },
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getAllByLabelText('In progress')[0].querySelector('.ui-baba-mini')).toBeInTheDocument());
    await waitFor(() => expect(canvas.getByText(/Step 2 of 2/)).toBeVisible());
  },
});
