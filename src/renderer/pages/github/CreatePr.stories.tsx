import { expect, fn, waitFor } from 'storybook/test';
import { backend, hoursAgo, inApp, repo } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { CreatePr } from './CreatePr';

const meta = preview.meta({
  component: CreatePr,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen' },
  args: {
    repoId: repo.id,
    ctx: { owner: 'acme', name: 'harbor', account: 'octo-dev', defaultBranch: 'main', isPrivate: true, ownerType: 'Organization', permissions: { level: 'WRITE', canTriage: true, canWrite: true, canAdmin: false }, mergeMethods: { merge: true, squash: true, rebase: false }, accountMismatch: null },
    metadata: { labels: [], milestones: [], assignableUsers: [{ login: 'octo-dev' }, { login: 'sam-lee' }], branches: ['main', 'feature/login-form'] },
    onCancel: fn(),
    onCreated: fn(),
  },
  beforeEach: () =>
    backend({
      'git:branches': [],
      'gh:prCompare': {
        status: 'ahead', aheadBy: 2, behindBy: 0, totalCommits: 2, files: 1, existingPr: null, problem: null, local: { headExists: true, baseExists: true },
        commits: [
          { sha: '7de01b2c4a', message: 'Add the login form', author: 'sam-lee', date: hoursAgo(6) },
          { sha: '4f2a91c07b', message: 'Validate the email field', author: 'octo-dev', date: hoursAgo(2) },
        ],
      },
      'graph:branchChanges': ({ branch, base }) => ({ branch, base: base ?? 'main', mergeBase: '81bd0e3', ahead: 2, behind: 0, commits: [], files: [], additions: 24, deletions: 3, diffs: [] }),
    }),
});

export const ReadyToCreate = meta.story({
  play: async ({ canvas }) => {
    await expect(await canvas.findByText('✓ Can merge cleanly', undefined, { timeout: 3000 })).toBeVisible();
  },
});

/** "Use as title" shows on hover, and also when the keyboard reaches it. */
export const CommitActionByKeyboard = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'View commits' }));
    const [use] = await canvas.findAllByRole('button', { name: 'Use as title' }, { timeout: 3000 });
    use.focus();
    await waitFor(() => expect(getComputedStyle(use).opacity).toBe('1'));
    await userEvent.keyboard('{Enter}');
    await waitFor(() => expect(canvas.getByPlaceholderText('Name this pull request')).toHaveValue('Add the login form'));
  },
});
