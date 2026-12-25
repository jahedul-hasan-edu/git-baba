import { expect, waitFor, within } from 'storybook/test';
import { backend, inApp, pending } from '../../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../../.storybook/busy';
import preview from '../../../../../.storybook/preview';
import { CredentialsPage } from './CredentialsPage';

const meta = preview.meta({
  component: CredentialsPage,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen' },
  beforeEach: () =>
    backend({
      'gh:acctCredentials': { accounts: [{ login: 'octo-dev', remembered: true, signedIn: true, scopes: ['repo'], host: 'github.com' }], repoPats: [], repoAppKeys: [], repoSshKeys: [], apps: [], installationTokens: { active: 0, revoked: 0, total: 0 }, encryptionAvailable: true },
      'gh:acctSshKeys': { authentication: [], signing: [], signingError: null, access: { ok: true, tokenKind: 'classic', missing: [], webBase: 'https://github.com' } },
      'gh:acctGpgKeys': [] as never,
      'gh:appsList': [],
      'gh:appsAdd': pending,
    }),
});

export const Default = meta.story({
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByTitle('1 signed in · 1 remembered')).toBeVisible());
  },
});

export const RegisteringApp = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: /Register/ }));
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Register a GitHub App' }));
    await userEvent.type(dialog.getByPlaceholderText('123456'), '48213');
    await userEvent.click(dialog.getByRole('radio', { name: 'Paste key' }));
    await userEvent.type(dialog.getAllByRole('textbox')[1], 'sample PRIVATE KEY');
    const button = dialog.getByRole('button', { name: 'Verify & register' });
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
