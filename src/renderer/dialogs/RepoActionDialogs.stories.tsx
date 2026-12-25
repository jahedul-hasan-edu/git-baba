import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending, repo } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { DuplicateRepoDialog, RemoveRepoDialog } from './RepoActionDialogs';

const meta = preview.meta({
  component: RemoveRepoDialog,
  subcomponents: { DuplicateRepoDialog },
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '340px' } } },
  args: { repo, onClose: fn(), onRemoved: fn() },
  beforeEach: () => backend({ 'repo:authOptions': { authOptions: [], savedSshKey: null, account: { id: 'a1', login: 'octo-dev' }, remoteUrl: null }, 'repo:remove': pending, 'repo:duplicate': pending }),
});

export const Remove = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('alertdialog', { name: 'Remove Repository' }));
    const button = dialog.getByRole('button', { name: 'Remove' });
    await expect(button).toBeDisabled();
    await waitFor(() => expect(dialog.getByRole('textbox')).toHaveFocus());
    await userEvent.keyboard('harbor');
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

/** The folder goes to the Recycle Bin too. */
export const RemoveWithFolder = meta.story({ args: { deleteFolder: true } });

export const Duplicate = meta.story({
  render: (args) => <DuplicateRepoDialog repo={args.repo} onClose={args.onClose} onDone={fn()} />,
  play: async ({ canvasElement, userEvent }) => {
    const button = await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Duplicate' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
