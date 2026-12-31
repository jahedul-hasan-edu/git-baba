import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inWindow, repo, status } from '../../../.storybook/backend';
import { diffs } from '../../../.storybook/git';
import preview from '../../../.storybook/preview';
import type { RepoStatus } from '../../shared/types';
import { ChangesPage } from './ChangesPage';

const changed: RepoStatus = {
  ...status,
  staged: [{ path: 'src/login/login.css', kind: 'added', area: 'staged' }],
  unstaged: [{ path: 'src/login/LoginForm.tsx', kind: 'modified', area: 'unstaged' }],
  untracked: [{ path: 'src/login/rules.ts', kind: 'untracked', area: 'untracked' }],
};

const meta = preview.meta({
  component: ChangesPage,
  tags: ['ai-generated'],
  decorators: [inWindow],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } },
  args: { status: changed, error: null, reload: fn(async () => undefined) },
  beforeEach: () =>
    backend({
      'repo:list': [repo],
      'git:changeStats': { staged: { 'src/login/login.css': [2, 0] }, unstaged: { 'src/login/LoginForm.tsx': [3, 1] } },
      'git:diffFile': ({ path }) => diffs.find((d) => d.newPath === path) ?? null,
      'git:stage': undefined as never,
      'git:unstage': undefined as never,
    }),
});

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('radio', { name: /Staged/ }));
    await waitFor(() => expect(canvas.getByText('login.css')).toBeVisible());
  },
});

export const Filtering = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(await canvas.findByRole('searchbox', { name: 'Filter changed files' }), 'zzz');
    await waitFor(() => expect(canvas.getByText('No file matches “zzz”.')).toBeVisible());
    await userEvent.keyboard('{Escape}');
    await waitFor(() => expect(canvas.getByText('LoginForm.tsx')).toBeVisible());
  },
});

/** Right-click on a file: the destructive action is last, after a divider. */
export const ContextMenu = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.pointer({ keys: '[MouseRight]', target: await canvas.findByText('LoginForm.tsx') });
    const items = within(await within(canvasElement.ownerDocument.body).findByRole('menu')).getAllByRole('menuitem');
    await expect(items[0]).toHaveAccessibleName('Stage');
    await expect(items[items.length - 1]).toHaveAccessibleName('Discard changes…');
  },
});

const stage = fn();
const execute = fn();

/** Committing before the list shows the file that was just staged: only that file goes in, not everything. */
export const CommitRightAfterStaging = meta.story({
  args: { status: { ...changed, staged: [] } },
  beforeEach: () => {
    stage.mockReset();
    execute.mockReset().mockResolvedValue({ shortHash: '4f2a91c', subject: 'Add the login styles' });
    backend({
      'repo:list': [repo],
      'git:changeStats': { staged: {}, unstaged: {} },
      'git:status': changed,
      'git:stage': stage,
      'commit:prepare': { confirmationId: 'c1', accountAuthor: null, identity: { name: 'Octo Dev', email: 'octo@example.com' }, defaultSigning: 'none' } as never,
      'commit:execute': execute,
    });
  },
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(await canvas.findByPlaceholderText(/Summary/), 'Add the login styles');
    await userEvent.click(canvas.getByRole('button', { name: /commit \(/ }));
    await waitFor(() => expect(execute).toHaveBeenCalledOnce());
    await expect(stage).not.toHaveBeenCalled();
  },
});

export const Loading = meta.story({ args: { status: null } });
