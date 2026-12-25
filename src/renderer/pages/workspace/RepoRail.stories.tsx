import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, inApp, repo, status } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { requestRailAction } from '../../services/railActions';
import { RepoRail } from './RepoRail';

const main = { path: repo.path, branch: 'feature/login-form', head: '4f2a91c07be1', main: true, current: true, bare: false, locked: false, prunable: false, changes: 3, subject: 'Validate the email field', date: hoursAgo(2) };

const meta = preview.meta({
  component: RepoRail,
  tags: ['ai-generated'],
  decorators: [
    (Story) => (
      <div className="content flush">
        <Story />
      </div>
    ),
    inApp,
  ],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '420px' } } },
  args: { repoId: repo.id, status, onFocus: fn(), hidden: false, setHidden: fn() },
  beforeEach: () =>
    backend({
      'git:branches': [
        { name: 'feature/login-form', current: true, remote: false, oid: '4f2a91c', subject: 'Validate the email field', date: hoursAgo(2) },
        { name: 'main', current: false, remote: false, oid: '81bd0e3', subject: 'Release 2.3', date: hoursAgo(30) },
      ],
      'git:worktrees': [main, { ...main, path: 'C:\\work\\harbor-search', branch: 'feature/search', main: false, current: false, changes: 0 }],
    }),
});

export const Default = meta.story({
  play: async ({ canvas }) => {
    await expect(await canvas.findByText('Worktrees', { exact: false })).toBeVisible();
  },
});

/** The header menu opens this dialog, also while the rail is hidden. */
export const StashChanges = meta.story({
  args: { hidden: true, status: { ...status, untracked: [{ path: 'notes.md', kind: 'untracked', area: 'untracked' }] } },
  play: async ({ canvasElement }) => {
    requestRailAction('stash');
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Stash changes' }));
    await waitFor(() => expect(dialog.getByRole('textbox')).toHaveFocus());
    await expect(dialog.getByRole('button', { name: 'Stash 1 change' })).toBeEnabled();
  },
});
