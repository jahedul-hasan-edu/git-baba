import { expect } from 'storybook/test';
import type { AccountRepo } from '../../../shared/github';
import { backend, hoursAgo, inApp } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { AccountRepos } from './AccountRepos';

const make = (owner: string, name: string, more: Partial<AccountRepo>): AccountRepo => ({
  fullName: `${owner}/${name}`, owner, name, url: `https://github.com/${owner}/${name}`, description: null, isPrivate: false, isFork: false, isArchived: false, sizeKb: 840, stars: 0, forks: 0,
  language: 'TypeScript', languageColor: '#3178c6', pushedAt: hoursAgo(5), permission: 'ADMIN', defaultBranch: 'main', commits: 120, tags: 4, collaborators: 3, ...more,
});
const repos = [
  make('acme', 'harbor', { description: 'Desktop app for shipping schedules', isPrivate: true, sizeKb: 48_200, commits: 2140 }),
  make('acme', 'lighthouse', { description: 'Status page', stars: 312, pushedAt: hoursAgo(40) }),
  make('octo-dev', 'dotfiles', { language: 'Shell', languageColor: '#89e051', sizeKb: 96, pushedAt: hoursAgo(700) }),
  make('octo-dev', 'old-blog', { isArchived: true, language: null, languageColor: null, pushedAt: hoursAgo(9000) }),
];

const meta = preview.meta({
  component: AccountRepos,
  tags: ['ai-generated'],
  decorators: [inApp],
  beforeEach: () => backend({ 'gh:acctRepos': { repos, endCursor: null, hasNextPage: false, total: repos.length } }),
});

export const Default = meta.story({
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: /harbor/ })).toBeVisible();
  },
});

/** The box around the field shows the focus. */
export const Searching = meta.story({
  play: async ({ canvas, userEvent }) => {
    const field = await canvas.findByPlaceholderText('Find in 4 repositories…');
    const idle = getComputedStyle(field.parentElement!).boxShadow;
    await userEvent.type(field, 'light');
    await expect(getComputedStyle(field.parentElement!).boxShadow).not.toBe(idle);
    await expect(canvas.queryByRole('button', { name: /dotfiles/ })).toBeNull();
  },
});

export const CouldNotLoad = meta.story({
  beforeEach: () => backend({ 'gh:acctRepos': () => Promise.reject(new Error('timeout')) }),
});
