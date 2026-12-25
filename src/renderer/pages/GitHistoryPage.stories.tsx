import { expect, waitFor } from 'storybook/test';
import { backend, inWindow, status } from '../../../.storybook/backend';
import { commit, commits } from '../../../.storybook/git';
import preview from '../../../.storybook/preview';
import { GitHistoryPage } from './GitHistoryPage';

const answers = {
  'graph:refs': { current: 'feature/login-form', branches: ['feature/login-form', 'main'], remotes: ['origin/feature/login-form', 'origin/main'], tags: ['v2.3.0'] },
  'graph:authors': [{ name: 'Octo Dev', email: 'octo@example.com', commits: 2 }, { name: 'Sam Lee', email: 'sam@example.com', commits: 1 }],
  'git:status': status,
  'graph:tips': '4f2a91c',
  'graph:log': { commits, hasMore: false, mainRef: 'main' },
  'graph:decorate': {},
  'graph:commit': commit,
};

const meta = preview.meta({
  component: GitHistoryPage,
  tags: ['ai-generated'],
  decorators: [inWindow],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } },
  beforeEach: () => backend(answers),
});

/** The list view; the graph is what opens first. */
export const Linear = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('radio', { name: 'Linear' }));
    await userEvent.click((await canvas.findAllByText('Validate the email field'))[0]);
    await waitFor(() => expect(canvas.getAllByText('LoginForm.tsx')[0]).toBeVisible());
  },
});

export const Graph = meta.story();

export const NoCommits = meta.story({ beforeEach: () => backend({ ...answers, 'graph:log': { commits: [], hasMore: false, mainRef: null } }) });
