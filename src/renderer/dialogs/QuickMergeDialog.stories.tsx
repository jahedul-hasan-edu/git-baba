import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, repo } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { QuickMergeDialog } from './QuickMergeDialog';

const meta = preview.meta({
  component: QuickMergeDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '520px' } } },
  args: { repoId: repo.id, initial: {}, onClose: fn() },
  beforeEach: () => backend({ 'graph:refs': { current: 'feature/login-form', branches: ['feature/login-form', 'main'], remotes: ['origin/main'], tags: [] } }),
});

/** Starts with the open branch into main. "Pull request only" leaves for the pull request page. */
export const Default = meta.story({
  play: async ({ args, canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Merge' }));
    await expect(await dialog.findByRole('radio', { name: /Merge into main/ })).toBeChecked();
    await userEvent.click(dialog.getByRole('radio', { name: /Pull request only/ }));
    await userEvent.click(dialog.getByRole('button', { name: /Continue/ }));
    await expect(args.onClose).toHaveBeenCalledOnce();
  },
});

/** Merging needs the target on this computer. */
export const RemoteTarget = meta.story({
  args: { initial: { source: 'feature/login-form', target: 'origin/main' } },
  play: async ({ canvasElement }) => {
    await waitFor(() => expect(within(canvasElement.ownerDocument.body).getByRole('radio', { name: /Merge into origin\/main/ })).toBeDisabled());
  },
});
