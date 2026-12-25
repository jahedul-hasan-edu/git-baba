import { expect, fn, within } from 'storybook/test';
import { backend, inApp, pending } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { SshKeysModal } from './SshKeysModal';

const directory = 'C:\\Users\\octo\\.ssh';
const key = { publicKey: 'ssh-ed25519 AAAASAMPLEKEY octo-dev', pubPath: directory + '\\id_ed25519.pub', type: 'ssh-ed25519', fingerprint: 'SHA256:9mXk2fSampleFingerprint', comment: 'octo-dev', searched: directory, match: { handle: 'h1', path: directory + '\\id_ed25519', fileName: 'id_ed25519', encrypted: false, fingerprint: 'SHA256:9mXk2fSampleFingerprint' } };
const onGitHub = { authentication: [], signing: [], signingError: null, access: { ok: true, tokenKind: 'classic' as const, missing: [], webBase: 'https://github.com' } };

const meta = preview.meta({
  component: SshKeysModal,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '520px' } } },
  args: { onClose: fn() },
  beforeEach: () => backend({ 'ssh:listKeys': { directory, keys: [key] }, 'gh:acctSshKeys': onGitHub, 'ssh:testConnection': pending, 'ssh:generateKey': pending }),
});

export const TestingConnection = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const button = await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Test connection' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

/** A new key needs a passphrase first. */
export const NoKeys = meta.story({
  beforeEach: () => backend({ 'ssh:listKeys': { directory, keys: [] }, 'gh:acctSshKeys': onGitHub }),
  play: async ({ canvasElement }) => {
    await expect(await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Generate key' })).toBeDisabled();
  },
});
