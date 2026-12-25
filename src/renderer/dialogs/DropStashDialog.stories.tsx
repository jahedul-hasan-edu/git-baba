import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending, repo } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { DropStashDialog } from './DropStashDialog';

const meta = preview.meta({
  component: DropStashDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '340px' } } },
  args: { repoId: repo.id, stash: { index: 0, ref: 'stash@{0}', message: 'On feature/login-form: half-done password field' }, onClose: fn(), onDropped: fn() },
  beforeEach: () => backend({ 'git:stashDrop': undefined }),
});

export const Default = meta.story({
  play: async ({ args, canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('alertdialog', { name: 'Drop stash' }));
    await waitFor(() => expect(dialog.getByRole('button', { name: 'Cancel' })).toHaveFocus());
    await userEvent.click(dialog.getByRole('button', { name: 'Drop stash' }));
    await waitFor(() => expect(args.onDropped).toHaveBeenCalledOnce());
  },
});

export const Dropping = meta.story({
  beforeEach: () => backend({ 'git:stashDrop': pending }),
  play: async ({ canvasElement, userEvent }) => {
    const button = await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Drop stash' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
