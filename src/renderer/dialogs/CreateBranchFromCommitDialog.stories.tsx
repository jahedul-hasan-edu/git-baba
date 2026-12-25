import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, repo } from '../../../.storybook/backend';
import { commits } from '../../../.storybook/git';
import preview from '../../../.storybook/preview';
import { CreateBranchFromCommitDialog } from './CreateBranchFromCommitDialog';

const meta = preview.meta({
  component: CreateBranchFromCommitDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '460px' } } },
  args: { repoId: repo.id, commit: commits[1], existing: ['main', 'feature/login-form'], onClose: fn(), onDone: fn() },
  beforeEach: () => backend({ 'git:createBranch': undefined }),
});

/** Mistakes in the name show while typing. */
export const Default = meta.story({
  play: async ({ args, canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Create branch from commit' }));
    const name = dialog.getByPlaceholderText('feature/my-change');
    const create = dialog.getByRole('button', { name: 'Create locally' });
    await userEvent.type(name, 'main');
    await waitFor(() => expect(dialog.getByText('A branch named main already exists.')).toBeVisible());
    await expect(create).toBeDisabled();
    await userEvent.clear(name);
    await userEvent.type(name, 'fix/email-check');
    await userEvent.click(create);
    await waitFor(() => expect(args.onDone).toHaveBeenCalledOnce());
  },
});
