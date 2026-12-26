import { expect, waitFor } from 'storybook/test';
import { backend, inApp, pending, repo, signedInRepo } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import preview from '../../../../.storybook/preview';
import { SignInSettings } from './SignInSettings';

const meta = preview.meta({
  component: SignInSettings,
  tags: ['ai-generated'],
  decorators: [inApp],
  beforeEach: () => backend({ 'repo:updateSettings': pending, 'ssh:listKeys': { directory: 'C:\\Users\\octo\\.ssh', keys: [] } }),
});

export const NotSet = meta.story({
  play: async ({ canvas, userEvent }) => {
    const button = await canvas.findByRole('button', { name: 'Set' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const Saved = meta.story({
  beforeEach: () => backend({ 'repo:list': [signedInRepo], 'ssh:listKeys': { directory: 'C:\\Users\\octo\\.ssh', keys: [] } }),
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: 'Save' })).toBeDisabled();
    await expect(canvas.queryByText('Auto')).toBeNull();
  },
});

const foundKey = { ...repo, settings: { ...repo.settings, sshKeyPath: 'C:\\Users\\octo\\.ssh\\id_ed25519', signIn: { commit: 'account' as const, others: 'ssh' as const, auto: true as const } } };
const keys = {
  directory: 'C:\\Users\\octo\\.ssh',
  keys: [{ type: 'ssh-ed25519', fingerprint: 'SHA256:k3Yb0q', comment: 'octo@example.com', searched: 'C:\\Users\\octo\\.ssh', publicKey: 'ssh-ed25519 AAAA octo@example.com', pubPath: 'C:\\Users\\octo\\.ssh\\id_ed25519.pub', match: { handle: 'k1', path: 'C:\\Users\\octo\\.ssh\\id_ed25519', fileName: 'id_ed25519', encrypted: false, fingerprint: 'SHA256:k3Yb0q' } }],
};

/** Chosen by the app when the repository opened: its SSH key works here. */
export const Automatic = meta.story({
  beforeEach: () => backend({ 'repo:list': [foundKey], 'ssh:listKeys': keys }),
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByText('Auto')).toBeVisible());
    await expect(canvas.getByRole('radio', { name: /SSH/ })).toBeChecked();
    await expect(canvas.queryByRole('button', { name: 'Automatic' })).toBeNull();
    await waitFor(() => expect(canvas.getByText('id_ed25519')).toBeVisible());
  },
});

/** A person's own choice goes back to the app's. */
export const BackToAutomatic = meta.story({
  beforeEach: () => {
    let list = [signedInRepo];
    backend({
      'repo:list': () => list,
      'repo:updateSettings': ({ settings }) => {
        if (settings.signIn === null) list = [foundKey];
        return list[0];
      },
      'ssh:listKeys': keys,
    });
  },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Automatic' }));
    await waitFor(() => expect(canvas.getByText('Auto')).toBeVisible());
    await expect(canvas.getByRole('radio', { name: /SSH/ })).toBeChecked();
  },
});
