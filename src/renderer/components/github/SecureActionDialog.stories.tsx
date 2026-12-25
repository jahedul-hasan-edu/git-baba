import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending, signedInRepo } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import preview from '../../../../.storybook/preview';
import { SecureActionDialog } from './SecureActionDialog';

const meta = preview.meta({
  component: SecureActionDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '420px' } } },
  args: { title: 'Add SSH key to GitHub', confirmLabel: 'Add to GitHub', repoId: signedInRepo.id, needs: 'the “Git SSH keys” permission', children: <p>Pushes and pulls over SSH from this computer.</p>, onClose: fn(), onConfirm: fn(async () => undefined) },
  beforeEach: () => backend({ 'repo:list': [signedInRepo] }),
});

export const Default = meta.story({
  play: async ({ args, canvasElement, userEvent }) => {
    const body = within(canvasElement.ownerDocument.body);
    await userEvent.click(await body.findByRole('button', { name: 'Add to GitHub' }));
    await expect(args.onConfirm).toHaveBeenCalledWith({ method: 'configured' });
  },
});

/** Deleting something: the name has to be typed first. */
export const DeleteSecret = meta.story({
  args: { title: 'Delete secret DEPLOY_KEY', danger: true, confirmLabel: 'Delete secret', typeToConfirm: 'DEPLOY_KEY', impact: 'Workflows that use it will fail: Release.', children: <p>Deletes DEPLOY_KEY from this repository. It cannot be recovered.</p>, onConfirm: fn(pending) },
  play: async ({ canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('alertdialog', { name: 'Delete secret DEPLOY_KEY' }));
    const button = dialog.getByRole('button', { name: 'Delete secret' });
    await expect(button).toBeDisabled();
    await waitFor(() => expect(dialog.getByRole('textbox')).toHaveFocus());
    await userEvent.keyboard('DEPLOY_KEY');
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

/** Without a saved sign-in there is nothing to run the change with. */
export const NoSignIn = meta.story({
  beforeEach: () => backend({}),
  play: async ({ canvasElement }) => {
    await expect(await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Add to GitHub' })).toBeDisabled();
  },
});
