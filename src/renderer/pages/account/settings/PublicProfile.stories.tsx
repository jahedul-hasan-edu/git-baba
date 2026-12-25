import { expect, waitFor } from 'storybook/test';
import { backend, hoursAgo, inApp, pending } from '../../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../../.storybook/busy';
import preview from '../../../../../.storybook/preview';
import { PublicProfile } from './PublicProfile';

const meta = preview.meta({
  component: PublicProfile,
  tags: ['ai-generated'],
  decorators: [inApp],
  beforeEach: () =>
    backend({
      'gh:acctProfile': { login: 'octo-dev', name: 'Octo Dev', avatarUrl: '', url: 'https://github.com/octo-dev', bio: 'Builds small tools.', company: '@acme', location: 'Lisbon', blog: null, twitter: null, email: null, hireable: false, createdAt: hoursAgo(30000), followers: 12, following: 8, ownedRepos: 21, starred: 40, organizations: [], contributions: { year: 2026, total: 0, commits: 0, pullRequests: 0, reviews: 0, issues: 0, reposContributed: 0, weeks: [], topRepos: [], currentStreak: 0, longestStreak: 0, busiestDay: null }, years: [2026] },
      'gh:acctUpdateProfile': pending,
    }),
});

export const Default = meta.story({
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: 'Save profile' })).toBeDisabled();
  },
});

export const Saving = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(await canvas.findByPlaceholderText('https://example.com'), 'octo.example.com');
    const button = canvas.getByRole('button', { name: 'Save profile' });
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
