import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending, repo } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { CommitDialog } from './CommitDialog';

const review = {
  confirmationId: 'c1', repoName: 'harbor', branch: 'feature/login-form',
  files: [
    { path: 'src/login/LoginForm.tsx', kind: 'modified' as const, area: 'staged' as const },
    { path: 'src/login/login.css', kind: 'added' as const, area: 'staged' as const },
  ],
  identity: { name: 'Octo Dev', email: 'octo@example.com', signingKey: null, gpgFormat: null, commitGpgSign: false },
  signingOptions: [], defaultSigning: 'none' as const, hooksEnabled: true, operation: null, savedSshKey: null, accountAuthor: null,
};

const meta = preview.meta({
  component: CommitDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '460px' } } },
  args: { repoId: repo.id, mode: 'commit', onClose: fn(), onDone: fn() },
  beforeEach: () => backend({ 'commit:prepare': review, 'commit:execute': pending }),
});

/** The files stay folded until asked for. While it commits, the dialog can't be closed. */
export const Commit = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Commit' }));
    await userEvent.click(await dialog.findByRole('button', { name: /^2 files/ }));
    await waitFor(() => expect(dialog.getByText('src/login/login.css')).toBeVisible());
    const commit = dialog.getByRole('button', { name: /^Commit/ });
    await expect(commit).toBeDisabled();
    await userEvent.type(dialog.getByRole('textbox', { name: 'Commit message' }), 'Validate the email field');
    await userEvent.click(commit);
    await waitFor(() => expect(dialog.getByRole('button', { name: 'Cancel' })).toBeDisabled());
  },
});

/** Git doesn't know who commits yet. */
export const NoIdentity = meta.story({
  beforeEach: () => backend({ 'commit:prepare': { ...review, hooksEnabled: false, identity: { ...review.identity, name: null, email: null } } }),
  play: async ({ canvasElement }) => {
    await expect(await within(canvasElement.ownerDocument.body).findByRole('textbox', { name: 'Email' })).toBeEnabled();
  },
});

/** All conflicts are solved: Git writes the message itself. */
export const ContinueMerge = meta.story({
  args: { mode: 'continue' },
  beforeEach: () => backend({ 'conflict:prepareContinue': { ...review, operation: 'merge' } }),
  play: async ({ canvasElement }) => {
    await waitFor(() => expect(within(canvasElement.ownerDocument.body).getByRole('button', { name: /^Continue merge/ })).toBeEnabled());
  },
});
