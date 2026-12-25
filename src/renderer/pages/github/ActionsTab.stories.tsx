import { expect, waitFor } from 'storybook/test';
import { run } from '../../../../.storybook/actions';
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
