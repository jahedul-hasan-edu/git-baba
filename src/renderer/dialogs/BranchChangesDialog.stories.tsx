import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending, repo } from '../../../.storybook/backend';
import { branchChanges, commit } from '../../../.storybook/git';
import preview from '../../../.storybook/preview';
import { BranchChangesDialog } from './BranchChangesDialog';

const meta = preview.meta({
  component: BranchChangesDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } },
  args: { repoId: repo.id, branch: 'feature/login-form', candidates: ['main', 'develop'], onClose: fn() },
  beforeEach: () => backend({ 'graph:branchChanges': branchChanges, 'graph:commit': commit }),
});

export const Default = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByRole('tab', { name: /Commits/ }));
    await waitFor(() => expect(page.getByText('Add the login form')).toBeVisible());
  },
});

export const NothingNew = meta.story({ beforeEach: () => backend({ 'graph:branchChanges': { ...branchChanges, ahead: 0, behind: 3, commits: [], files: [], diffs: [], additions: 0, deletions: 0 } }) });

export const Loading = meta.story({ beforeEach: () => backend({ 'graph:branchChanges': pending }) });
