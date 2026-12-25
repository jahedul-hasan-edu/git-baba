import { waitFor, expect } from 'storybook/test';
import { backend, hoursAgo, inApp, pending } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { PullRequestPage } from './PullRequestPage';

const commit = { hash: '4f2a91c07be1', shortHash: '4f2a91c', author: 'Octo Dev', email: 'octo@example.com', date: hoursAgo(2), subject: 'Validate the email field' };
const branches = [
  { name: 'feature/login-form', current: true, remote: false, oid: '4f2a91c', subject: commit.subject, date: commit.date },
  { name: 'origin/main', current: false, remote: true, oid: '81bd0e3', subject: 'Release 2.3', date: hoursAgo(30) },
];

const meta = preview.meta({
  component: PullRequestPage,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen' },
  beforeEach: () => backend({ 'git:branches': branches, 'pr:prepare': pending }),
});

export const Comparing = meta.story({
  play: async ({ canvas, userEvent }) => {
    const button = await canvas.findByRole('button', { name: 'Compare & Validate' });
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const Creating = meta.story({
  beforeEach: () =>
    backend({
      'git:branches': branches,
      'pr:prepare': { owner: 'acme', repo: 'harbor', source: 'feature/login-form', target: 'main', commits: [commit], files: [], additions: 0, deletions: 0, warnings: [], blockers: [], authOptions: [], savedSshKey: null, account: { id: 'a1', login: 'octo-dev' } } as never,
      'pr:create': pending,
    }),
  play: async ({ canvas, userEvent }) => {
    const compare = await canvas.findByRole('button', { name: 'Compare & Validate' });
    await waitFor(() => expect(compare).toBeEnabled());
    await userEvent.click(compare);
    const button = await canvas.findByRole('button', { name: 'Create Pull Request' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
