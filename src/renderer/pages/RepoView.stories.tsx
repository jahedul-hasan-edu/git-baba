import { expect, fn, waitFor } from 'storybook/test';
import { backend, hoursAgo, inWindow, repo, signedInRepo, status } from '../../../.storybook/backend';
import { commit, commits } from '../../../.storybook/git';
import { ghContext } from '../../../.storybook/github';
import preview from '../../../.storybook/preview';
import { RepoView } from './RepoView';

const answers = {
  'git:status': status,
  'git:switchSession': null,
  'git:worktrees': [],
  'git:changeStats': { staged: {}, unstaged: {} },
  'graph:refs': { current: 'feature/login-form', branches: ['feature/login-form', 'main'], remotes: ['origin/main'], tags: ['v2.3.0'] },
  'graph:authors': [],
  'graph:tips': '4f2a91c',
  'graph:log': { commits, hasMore: false, mainRef: 'main' },
  'graph:decorate': {},
  'graph:commit': commit,
  'gh:context': ghContext,
  'gh:access': { login: 'octo-dev', via: 'token' as const, role: 'write' as const, visible: true, fineGrained: false, pulls: { ok: true }, actions: { ok: true }, checkedAt: hoursAgo(0) },
};

const meta = preview.meta({
  component: RepoView,
  tags: ['ai-generated'],
  decorators: [inWindow],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } },
  beforeEach: () => backend(answers),
});

export const Default = meta.story({
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByTitle('Pull requests')).toBeVisible());
  },
});

const chooseSignIn = fn();

/** Opening a repository sets its sign-in, one step after the other until nothing is left to try. */
export const SignsInByItself = meta.story({
  beforeEach: () => {
    chooseSignIn.mockReset().mockResolvedValueOnce({ changed: true, more: true }).mockResolvedValue({ changed: false, more: false });
    backend({ ...answers, 'repo:autoSignIn': chooseSignIn });
  },
  play: async () => {
    await waitFor(() => expect(chooseSignIn).toHaveBeenCalledTimes(2));
    await expect(chooseSignIn).toHaveBeenCalledWith({ repoId: repo.id });
  },
});

/** A sign-in the person chose is left alone. */
export const ChosenSignInStays = meta.story({
  beforeEach: () => {
    chooseSignIn.mockReset();
    backend({ ...answers, 'repo:list': [signedInRepo], 'repo:autoSignIn': chooseSignIn });
  },
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByTitle('Pull requests')).toBeVisible());
    await expect(chooseSignIn).not.toHaveBeenCalled();
  },
});

/** The account this repository uses was removed from the app. */
export const AccountMissing = meta.story({ beforeEach: () => backend({ ...answers, 'repo:list': [{ ...repo, account: null, missingAccount: 'sam-lee' }] as never }) });

export const FolderMissing = meta.story({ beforeEach: () => backend({ ...answers, 'repo:list': [{ ...repo, exists: false }] }) });
