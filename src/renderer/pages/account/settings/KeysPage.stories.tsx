import { expect, waitFor } from 'storybook/test';
import type { KeyListAccess } from '../../../../shared/github';
import type { SshLocalKey } from '../../../../shared/types';
import { backend, hoursAgo, inApp, pending } from '../../../../../.storybook/backend';
import preview from '../../../../../.storybook/preview';
import { KeysPage } from './KeysPage';

const directory = 'C:\\Users\\octo\\.ssh';
const publicKey = 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIExampleOnlyNotARealKeyExampleOnly octo@laptop';
const local: SshLocalKey = {
  type: 'ssh-ed25519', fingerprint: 'SHA256:ExampleOnlyNotARealFingerprint', comment: 'octo@laptop', searched: directory, publicKey, pubPath: `${directory}\\id_ed25519.pub`,
  match: { handle: 'k1', path: `${directory}\\id_ed25519`, fileName: 'id_ed25519', encrypted: true, fingerprint: null },
};
const access: KeyListAccess = { ok: true, tokenKind: 'classic', missing: [], webBase: 'https://github.com' };

const meta = preview.meta({
  component: KeysPage,
  tags: ['ai-generated'],
  decorators: [inApp],
  beforeEach: () =>
    backend({
      'ssh:signingConfig': { format: null, signingKey: null, gpgProgram: null, commitGpgSign: false },
      'ssh:listKeys': { directory, keys: [local] },
      'gh:acctSshKeys': { authentication: [{ id: 1, title: 'Laptop', key: publicKey, createdAt: hoursAgo(2000), kind: 'authentication' }], signing: [], signingError: null, access },
    }),
});

export const SshKeys = meta.story({
  play: async ({ canvas }) => {
    await expect(await canvas.findByText('id_ed25519')).toBeVisible();
  },
});

export const MenuByKeyboard = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByTitle('More ways to add a key'));
    await userEvent.tab();
    await expect(canvas.getByRole('menuitem', { name: /Generate on this computer/ })).toHaveFocus();
  },
});

export const Loading = meta.story({
  beforeEach: () => backend({ 'ssh:signingConfig': pending, 'ssh:listKeys': pending, 'gh:acctSshKeys': pending }),
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByRole('status')).toHaveTextContent('Reading your keys'));
  },
});
