import { expect, fn, within } from 'storybook/test';
import { backend, inApp, repo } from '../../../../.storybook/backend';
import { commits } from '../../../../.storybook/git';
import preview from '../../../../.storybook/preview';
import { FilePeople } from './FilePeople';

const blamed = { lines: [commits[0].hash, commits[0].hash, commits[1].hash], commits: Object.fromEntries(commits.map((c) => [c.hash, { author: c.author, email: c.email, date: c.date, summary: c.subject }])) };

const meta = preview.meta({
  component: FilePeople,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '520px' } } },
  args: { repoId: repo.id, gitRef: 'main', path: 'src/login/LoginForm.tsx', onClose: fn() },
  beforeEach: () => backend({ 'code:fileHistory': commits, 'graph:blame': blamed }),
});

export const Default = meta.story({
  play: async ({ canvasElement }) => {
    await expect((await within(canvasElement.ownerDocument.body).findAllByText('Sam Lee'))[0]).toBeInTheDocument();
  },
});

export const NoCommits = meta.story({
  args: { path: 'src/login/rules.ts' },
  beforeEach: () => backend({ 'code:fileHistory': [], 'graph:blame': { lines: [], commits: {} } }),
  play: async ({ canvasElement }) => {
    await expect(await within(canvasElement.ownerDocument.body).findByText('No commits have touched this file yet.')).toBeInTheDocument();
  },
});
