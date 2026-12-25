import { expect, waitFor } from 'storybook/test';
import { backend, hoursAgo, inApp, repo } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { AboutPanel, LanguageBar } from './AboutPanel';

const languages = { TypeScript: 184_000, Rust: 96_000, CSS: 41_000 };

const meta = preview.meta({
  component: AboutPanel,
  subcomponents: { LanguageBar },
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { repoId: repo.id, isGitHub: true, info: { ref: 'main', current: 'main', defaultBranch: 'main', branches: ['main'], remoteBranches: [], tags: ['v2.3.0'], commitCount: 212, lastCommit: null, languages, readme: null } },
  beforeEach: () =>
    backend({
      'gh:repoOverview': { fullName: 'acme/harbor', description: 'A desktop client for Git', homepage: null, topics: ['git', 'desktop'], license: 'MIT', htmlUrl: 'https://github.com/acme/harbor', isPrivate: true, isFork: false, parent: null, defaultBranch: 'main', stars: 12, forks: 2, watchers: 4, openIssues: 3, viewerStarred: false, contributors: [{ login: 'octo-dev', avatarUrl: '', contributions: 140, url: '' }, { login: 'sam-lee', avatarUrl: '', contributions: 72, url: '' }], contributorsTotal: 2, languages, deployments: [], releases: [{ name: 'Release 2.3', tag: 'v2.3.0', publishedAt: hoursAgo(30), url: '', prerelease: false }] },
      'graph:authors': [{ name: 'Octo Dev', email: 'octo@example.com', commits: 140 }, { name: 'Sam Lee', email: 'sam@example.com', commits: 72 }],
    }),
});

export const Default = meta.story({
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByText('sam-lee')).toBeVisible());
  },
});

export const NotOnGitHub = meta.story({ args: { isGitHub: false } });
