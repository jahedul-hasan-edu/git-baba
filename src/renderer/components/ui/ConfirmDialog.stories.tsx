import { expect, fn, waitFor, within } from 'storybook/test';
import { pending, withLoader } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import preview from '../../../../.storybook/preview';
import { ConfirmDialog } from './ConfirmDialog';

const meta = preview.meta({
  component: ConfirmDialog,
  tags: ['ai-generated'],
  decorators: [withLoader],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '400px' } } },
  args: { onConfirm: fn(), onCancel: fn() },
});

export const Default = meta.story({
  args: { title: 'Merge into main', explanation: 'Brings 4 commits from feature/login-form into main.', impact: 'Nothing is pushed until you press Push.', confirmLabel: 'Merge' },
  play: async ({ args, canvasElement, userEvent }) => {
    const dialog = within(canvasElement.ownerDocument.body);
    await waitFor(() => expect(dialog.getByRole('button', { name: 'Cancel' })).toHaveFocus());
    await userEvent.click(dialog.getByRole('button', { name: 'Merge' }));
    await expect(args.onConfirm).toHaveBeenCalledOnce();
  },
});

export const Danger = meta.story({
  args: { title: 'Discard changes', affected: ['src/login/Form.tsx', 'src/login/form.css', 'README.md'], impact: 'These edits are not in any commit and can’t be brought back.', confirmLabel: 'Discard 3 files', danger: true },
});

export const TypeToConfirm = meta.story({
  args: { title: 'Delete remote branch', impact: 'release/2.4 is removed from origin for everyone.', confirmLabel: 'Delete branch', danger: true, typeToConfirm: 'release/2.4' },
  play: async ({ canvasElement, userEvent }) => {
    const dialog = within(canvasElement.ownerDocument.body);
    const confirm = dialog.getByRole('button', { name: 'Delete branch' });
    await expect(confirm).toBeDisabled();
    await userEvent.type(dialog.getByRole('textbox'), 'release/2.4');
    await expect(confirm).toBeEnabled();
  },
});

/** It runs: the question steps aside for Baba. */
export const Working = meta.story({
  args: { title: 'Drop stash', impact: 'The stashed changes are deleted.', confirmLabel: 'Drop stash', working: 'Dropping the stash', danger: true, onConfirm: fn(pending) },
  play: async ({ canvasElement, userEvent }) => {
    const button = within(canvasElement.ownerDocument.body).getByRole('button', { name: 'Drop stash' });
    await expectBusyAfter(button, () => userEvent.click(button), 'Dropping the stash');
  },
});

export const Failed = meta.story({
  args: { title: 'Drop stash', impact: 'The stashed changes are deleted.', confirmLabel: 'Drop stash', danger: true, onConfirm: fn(async () => Promise.reject(new Error('fatal: could not lock refs/stash'))) },
  play: async ({ canvasElement, userEvent }) => {
    const body = canvasElement.ownerDocument.body;
    await userEvent.click(within(body).getByRole('button', { name: 'Drop stash' }));
    await waitFor(() => expect(body).toHaveTextContent('Something went wrong'));
  },
});
