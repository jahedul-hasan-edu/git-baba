import { expect, fn, waitFor, within } from 'storybook/test';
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

/** After a reset the way back stays in reach: the panel on the right does not cover the bar. */
export const UndoReset = meta.story({
  beforeEach: () =>
    backend({
      ...answers,
      'history:resetPreview': { branch: 'feature/login-form', detached: false, headOid: commits[0].hash, target: commits[1].hash, isAncestor: true, leaving: [commits[0]], arriving: [], unpushed: [], upstream: null, working: { staged: 0, unstaged: 1, untracked: 0, conflicted: 0 }, operation: null },
      'history:reset': { previousOid: commits[0].hash, newOid: commits[1].hash, mode: 'soft', backupRef: 'refs/gitbaba/backups/reset-20260504090000', wipRef: 'refs/gitbaba/wip/reset-20260504090000', untrackedKept: 0 },
    }),
  play: async ({ canvas, canvasElement, userEvent }) => {
    const body = within(canvasElement.ownerDocument.body);
    await userEvent.click(await canvas.findByRole('radio', { name: 'Linear' }));
    await userEvent.pointer({ keys: '[MouseRight]', target: (await canvas.findAllByText(commits[1].subject))[0] });
    await userEvent.click(await body.findByRole('menuitem', { name: /Reset feature\/login-form to this/ }));
    await userEvent.click(await body.findByRole('menuitem', { name: /Soft — keep/ }));
    await userEvent.click(await body.findByRole('button', { name: /^Soft reset/ }));
    const undo = await canvas.findByRole('button', { name: 'Undo reset' });
    await waitFor(() => {
      const { left, top, width, height } = undo.getBoundingClientRect();
      expect(undo).toContainElement(canvasElement.ownerDocument.elementFromPoint(left + width / 2, top + height / 2) as HTMLElement);
    });
  },
});

/** The account this repository uses was removed from the app. */
export const AccountMissing = meta.story({ beforeEach: () => backend({ ...answers, 'repo:list': [{ ...repo, account: null, missingAccount: 'sam-lee' }] as never }) });

export const FolderMissing = meta.story({ beforeEach: () => backend({ ...answers, 'repo:list': [{ ...repo, exists: false }] }) });
